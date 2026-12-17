use super::*;
use crate::scan;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        Self(crate::tests::fixture("duplicates"))
    }

    fn write(&self, name: &str, data: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn tree(&self) -> Arc<Tree> {
        Arc::new(scan::scan_with(&self.0, Arc::default(), 1).unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
}

fn collect(tree: &Arc<Tree>) -> Report {
    let mut scan = Scan::start(tree);
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(result) = scan.poll() {
            let (done, total) = scan.progress();
            assert_eq!(done, total);
            assert!(scan.poll().is_none());
            return result;
        }
        assert!(Instant::now() < until, "duplicate worker did not report");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn nested_groups_are_ranked_by_extra_copies_and_never_mutate_the_tree() {
    let f = Fixture::new();
    for name in ["one", "nested/two", "nested/deeper/three"] {
        f.write(name, &[42; 12]);
    }
    f.write("same-byte-count", &[7; 12]);
    f.write("video", &[33; 17]);
    f.write("nested/another-name", &[33; 17]);
    f.write("zero", &[]);
    f.write("empty", &[]);
    f.write("unique", b"one");
    let tree = f.tree();
    // A vanished unique-size file should never be opened by the finder.
    fs::rename(f.0.join("unique"), f.0.join("elsewhere")).unwrap();
    let result = collect(&tree);
    assert_eq!(result.skipped, 0);
    assert_eq!(result.groups.len(), 2);
    let first = &result.groups[0];
    assert_eq!((first.bytes, first.ids.len(), first.redundant_bytes()), (12, 3, 24));
    assert_eq!(result.groups[1].redundant_bytes(), 17);
    for &id in &first.ids {
        assert_eq!(fs::read(tree.path(id)).unwrap(), vec![42; 12]);
    }
    assert_eq!(tree.at(0).files, 9);
}

#[test]
fn equal_size_and_prefix_are_insufficient_even_during_exact_verification() {
    let f = Fixture::new();
    let mut data = vec![2; 2 * CHUNK + 1];
    f.write("file", &data);
    *data.last_mut().unwrap() = 3;
    f.write("different-tail", &data);
    let tree = f.tree();
    let result = collect(&tree);
    assert!(result.groups.is_empty());
    assert_eq!(result.skipped, 0);
    let mut a = Checked::open(&tree, 1).unwrap();
    let mut b = Checked::open(&tree, 2).unwrap();
    assert!(!equal(&mut a, &mut b, &tree, &Progress::default(), &mut vec![0; 2 * CHUNK]));
}

#[test]
fn missing_renamed_and_resized_candidates_do_not_hide_remaining_matches() {
    let f = Fixture::new();
    for name in ["a", "b", "moved", "changed", "gone"] { f.write(name, b"copy"); }
    let tree = f.tree();
    fs::rename(f.0.join("moved"), f.0.join("renamed")).unwrap();
    f.write("changed", b"new contents");
    fs::remove_file(f.0.join("gone")).unwrap();
    let result = collect(&tree);
    assert_eq!(result.skipped, 3);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].ids.len(), 2);
    assert_eq!(result.groups[0].redundant_bytes(), 4);
    assert_eq!(fs::read(f.0.join("renamed")).unwrap(), b"copy");
}

#[test]
fn aliases_cannot_inflate_duplicate_bytes() {
    let f = Fixture::new();
    f.write("a", b"same");
    f.write("separate", b"same");
    if let Err(e) = fs::hard_link(f.0.join("a"), f.0.join("alias")) {
        if matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Unsupported) {
            return;
        }
        panic!("creating test hard link failed: {e}");
    }
    let result = collect(&f.tree());
    assert_eq!(result.skipped, 1);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].redundant_bytes(), 4);
    fs::remove_file(f.0.join("separate")).unwrap();
    let result = collect(&f.tree());
    assert!(result.groups.is_empty());
    assert_eq!(result.skipped, 1);
}

#[cfg(windows)]
#[test]
fn exclusively_open_file_is_skipped_without_losing_other_groups() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    for name in ["a", "b", "locked"] { f.write(name, b"copy"); }
    let tree = f.tree();
    let _locked = fs::OpenOptions::new().read(true).share_mode(0).open(f.0.join("locked")).unwrap();
    let result = collect(&tree);
    assert_eq!(result.skipped, 1);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].ids.len(), 2);
}

#[cfg(unix)]
#[test]
fn a_symlink_in_place_of_a_file_is_excluded() {
    let f = Fixture::new();
    for name in ["a", "b", "changed"] { f.write(name, b"copy"); }
    let tree = f.tree();
    fs::remove_file(f.0.join("changed")).unwrap();
    std::os::unix::fs::symlink("a", f.0.join("changed")).unwrap();
    let result = collect(&tree);
    assert_eq!(result.skipped, 1);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].ids.len(), 2);
}

#[test]
fn a_link_substituted_for_a_scanned_parent_is_not_followed() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_dir;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as link_dir;
    let f = Fixture::new();
    f.write("folder/copy", b"original");
    f.write("file", b"original");
    let tree = f.tree();
    fs::rename(f.0.join("folder"), f.0.join("moved")).unwrap();
    if let Err(e) = link_dir(f.0.join("moved"), f.0.join("folder")) {
        // Creating symbolic links on Windows may require Developer Mode.
        #[cfg(windows)]
        if e.raw_os_error() == Some(1314) || e.kind() == std::io::ErrorKind::PermissionDenied {
            return;
        }
        panic!("creating test link failed: {e}");
    }
    let result = collect(&tree);
    assert!(result.groups.is_empty());
    assert_eq!(result.skipped, 1);
    assert_eq!(fs::read(f.0.join("moved/copy")).unwrap(), b"original");
}

#[test]
fn a_full_index_preserves_late_matches_and_counts_each_candidate_once() {
    let f = Fixture::new();
    for i in 0..15 {
        f.write(&format!("f{i}"), &[i % 5; 8]);
    }
    let tree = f.tree();
    let ids = tree.at(0).children().collect::<Vec<_>>();
    let progress = Progress::default();
    let mut report = Report::default();
    let mut buf = vec![0; 2 * CHUNK];
    Bucket::default().process(&tree, &ids, &progress, &mut report, &mut buf, 1).unwrap();
    assert_eq!(progress.done.load(Relaxed), 15);
    assert_eq!(report.groups.len(), 5);
    assert!(report.groups.iter().all(|g| g.ids.len() == 3 && g.bytes == 8));
    assert_eq!(report.skipped, 0);
}

#[test]
fn a_removed_representative_is_replaced_by_an_existing_verified_copy() {
    let f = Fixture::new();
    for name in ["a", "b", "c"] { f.write(name, b"copy"); }
    let tree = f.tree();
    let mut bucket = Bucket::default();
    let progress = Progress::default();
    let mut report = Report::default();
    let mut buf = vec![0; 2 * CHUNK];
    for id in [1, 2] {
        bucket.add(&tree, id, &progress, &mut report, &mut buf, MAX_INDEX).unwrap();
    }
    fs::remove_file(tree.path(1)).unwrap();
    bucket.add(&tree, 3, &progress, &mut report, &mut buf, MAX_INDEX).unwrap();
    assert_eq!(report.skipped, 1);
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].ids, vec![2, 3]);
}

#[test]
fn cancellation_stops_content_reads_and_dropping_the_ui_signals_the_worker() {
    let f = Fixture::new();
    f.write("a", b"same");
    f.write("b", b"same");
    let tree = f.tree();
    let mut a = Checked::open(&tree, 1).unwrap();
    let mut b = Checked::open(&tree, 2).unwrap();
    let worker = Scan::start(&tree);
    let state = worker.progress.clone();
    drop(worker);
    assert!(state.cancel.load(Relaxed));
    let mut buf = vec![0; 2 * CHUNK];
    assert!(fingerprint(&mut a, &tree, &state, &mut buf).is_none());
    assert!(!equal(&mut a, &mut b, &tree, &state, &mut buf));
    assert!(find(&tree, &state).is_none());
    let until = Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&tree) != 1 {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn sample_and_historical_trees_are_never_opened() {
    let f = Fixture::new();
    f.write("a", b"same");
    f.write("b", b"same");
    let mut tree = Arc::try_unwrap(f.tree()).ok().unwrap();
    tree.historical = true;
    assert!(find(&tree, &Progress::default()).unwrap().groups.is_empty());
    tree.historical = false;
    tree.sample = true;
    assert!(find(&tree, &Progress::default()).unwrap().groups.is_empty());
}

#[test]
fn size_sort_handles_large_scans_with_high_bits_and_repeated_sizes() {
    let mut tree = scan::demo();
    let node = tree.at(1).clone();
    tree.nodes.resize(70_000, node);
    for (i, n) in tree.nodes.iter_mut().enumerate() {
        n.bytes = (i as u64 % 73) << 48 | (i as u64 % 11);
    }
    let mut ids = (1..tree.nodes.len() as Id).collect::<Vec<_>>();
    sort_sizes(&mut ids, &tree, &Progress::default()).unwrap();
    let rank = |id| (tree.at(id).bytes, id);
    assert!(ids.windows(2).all(|pair| rank(pair[0]) < rank(pair[1])));
}
