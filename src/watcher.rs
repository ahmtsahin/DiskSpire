//! A live view needs a recent snapshot, never a queue of old directory trees.
//! The worker owns both the notification subscription and any full scan. Only
//! the observed folder's immediate children cross over to the render thread.
#[cfg(windows)]
pub(crate) mod identity;
#[cfg(unix)]
#[path="watcher/unix_identity.rs"]
pub(crate) mod identity;
#[cfg(target_os="linux")]
mod inotify;
#[cfg(target_os="linux")]
use inotify::Changes;
#[cfg(target_os="macos")]
mod kqueue;
#[cfg(target_os="macos")]
use kqueue::Changes;

use crate::scan::{self, Id, Progress, Tree};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW,
        FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    },
    System::Threading::WaitForSingleObject,
};

const TICK: Duration = Duration::from_millis(300);
const MAX_PROBES: usize = 64;
type Update = (Instant, Result<Tree, String>);

/// Keep the recording baseline even when the window takes a long time to
/// paint its first frame. Subsequent samples share one replaceable slot.
#[derive(Default)]
struct Pending {
    started: bool,
    first: Option<Update>,
    latest: Option<Update>,
}

impl Pending {
    fn take(&mut self) -> Option<Update> {
        self.first.take().or_else(|| self.latest.take())
    }
}

pub struct Watcher {
    pending: Arc<Mutex<Pending>>,
    progress: Arc<Progress>,
    worker: Option<thread::JoinHandle<()>>,
}

pub fn start(root: PathBuf, workers: usize) -> Watcher {
    let pending = Arc::<Mutex<Pending>>::default();
    let progress = Arc::<Progress>::default();
    let (out, stop) = (pending.clone(), progress.clone());
    let language = crate::lang::current();
    let worker = thread::Builder::new().name("live-city".into()).spawn(move || {
        crate::lang::set(language);
        run(&root, workers, &stop, &out);
    });
    if worker.is_err() {
        publish(&pending, Err(tr!(Failed).into()));
    }
    Watcher { pending, progress, worker: worker.ok() }
}

impl Watcher {
    pub fn poll(&self) -> Option<Update> {
        self.pending.try_lock().ok()?.take()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
        // Never join on the UI thread, even if a disk read is still pending.
    }
}

fn publish(out: &Mutex<Pending>, value: Result<Tree, String>) {
    let update = (Instant::now(), value);
    let mut pending = out.lock().unwrap();
    if pending.started {
        let old = pending.latest.replace(update);
        drop(pending);
        drop(old); // Release any superseded tree outside the critical section.
    } else {
        pending.started = true;
        pending.first = Some(update);
    }
}

/// A one-shot dirty bit. Reopen *before* each scan so notifications arriving
/// during the walk are folded into the next sample, including rename storms.
#[cfg(windows)]
struct Changes(HANDLE);
#[cfg(windows)]
impl Changes {
    fn open(root: &Path) -> Option<Self> {
        if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !scan::is_link(&m)) {
            return None;
        }
        let path = crate::shell::wide(root.as_os_str());
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        let handle = unsafe { FindFirstChangeNotificationW(path.as_ptr(), 1, filter) };
        (handle != INVALID_HANDLE_VALUE).then(|| Self(handle))
    }

    fn dirty(&self) -> bool {
        // A failed wait also forces a fresh walk and a new subscription.
        unsafe { WaitForSingleObject(self.0, 0) != WAIT_TIMEOUT }
    }
}
#[cfg(windows)]
impl Drop for Changes {
    fn drop(&mut self) {
        unsafe { FindCloseChangeNotification(self.0); }
    }
}

#[cfg(windows)]
fn observe(root:&Path,progress:&Arc<Progress>,workers:usize)->(Option<Changes>,Result<Tree,String>) {
    let changes=Changes::open(root);
    (changes,scan::scan_with(root,progress.clone(),workers))
}

#[cfg(unix)]
fn observe(root:&Path,progress:&Arc<Progress>,workers:usize)->(Option<Changes>,Result<Tree,String>) {
    let changes=Changes::open(root);
    let state=scan::scan_observed(root,progress.clone(),workers,|dir| {
        if let Some(sub)=&changes {sub.watch(dir)}
    });
    #[cfg(target_os="macos")]
    if let (Some(sub),Ok(tree))=(&changes,&state) {
        sub.watch_files(tree);
    }
    (changes,state)
}

#[cfg(windows)]
use crate::scan::storage::live_size as open_size;

#[cfg(unix)]
fn open_size(path:&Path)->Option<u64> {
    let m=fs::symlink_metadata(path).ok()?;
    m.is_file().then_some(m.len())
}

struct Probe {
    path: PathBuf,
    bytes: u64,
    active: bool,
}

fn probe_downloads(tree: &mut Tree, progress: &Progress) -> Vec<Probe> {
    // Bound the extra metadata work even in directories with millions of files.
    // Prefer partial downloads, fresh empty entries, then direct files by recency.
    let mut candidates = BinaryHeap::<Reverse<(u8, u64, Id)>>::new();
    let recent = scan::now().saturating_sub(60);
    for (i, n) in tree.nodes.iter().enumerate().skip(1) {
        if progress.cancel.load(Ordering::Relaxed) { return vec![]; }
        // A stale NTFS listing protects an active writer from cleanup, but
        // it must remain observable. Windows probes independently verify
        // that the handle belongs to a local, regular, single-link file.
        if n.dir() || n.alias() || (n.guarded && !cfg!(windows)) { continue; }
        let suffix = n.name.as_encoded_bytes().rsplit(|&b| b == b'.').next().unwrap();
        let partial = [b"crdownload".as_slice(), b"part", b"download", b"partial"]
            .iter().any(|ext| suffix.eq_ignore_ascii_case(ext));
        let rank = if n.modified >= recent && (partial || n.bytes == 0) { 3 }
            else if partial || (n.parent == 0 && n.modified >= recent) { 2 }
            else if n.parent == 0 { 1 }
            else { continue };
        let key = (rank, n.modified, i as Id);
        if candidates.len() == MAX_PROBES {
            if candidates.peek().unwrap().0 >= key { continue; }
            candidates.pop();
        }
        candidates.push(Reverse(key));
    }
    let mut probes = Vec::with_capacity(candidates.len());
    for Reverse((rank, _, id)) in candidates.into_sorted_vec() {
        if progress.cancel.load(Ordering::Relaxed) { break; }
        let path = tree.path(id);
        let before = tree.at(id).bytes;
        let Some(actual) = open_size(&path) else {continue};
        if before != actual {
            let mut k = id;
            loop {
                let n = &mut tree.nodes[k as usize];
                n.bytes = n.bytes.saturating_sub(before).saturating_add(actual);
                if k == 0 { break; }
                k = n.parent;
            }
        }
        // A newly opened writer may not have written anything yet. Also
        // revisit recent ordinary files, including those without a suffix.
        // Older static files only get checked during actual directory walks.
        if actual != before || rank > 1 {
            probes.push(Probe { path, bytes: actual, active: actual != before });
        }
    }
    probes
}

fn compact(tree: &mut Tree, progress: &Progress) -> u64 {
    // scan_with appends the root's children first, before any descendants.
    let end = tree.at(0).end as usize;
    tree.nodes.truncate(end);
    tree.nodes.shrink_to_fit();
    // This shallow record can never authorize cleanup, even if a caller were
    // to accidentally pass it to the regular file-management code.
    tree.historical = true;
    identity::attach(&tree.root, &mut tree.nodes[1..], progress);
    let mut stamp = scan::digest(&(tree.at(0).bytes, tree.at(0).files, tree.at(0).skipped));
    for n in &mut tree.nodes[1..] {
        n.start = 0;
        n.end = 0;
        stamp = stamp.wrapping_add(scan::digest(&(&n.name, n.sig, n.bytes, n.files, n.attr, n.skipped)));
    }
    stamp
}

/// One final reconciliation for timed (offscreen) capture. A write can arrive
/// after the last notification but before the timer expires.
pub fn final_sample(root: &Path, workers: usize) -> Result<Tree, String> {
    let progress = Arc::<Progress>::default();
    let mut tree = scan::scan_with(root, progress.clone(), workers)?;
    probe_downloads(&mut tree, &progress);
    compact(&mut tree, &progress);
    Ok(tree)
}

fn run(root: &Path, workers: usize, progress: &Arc<Progress>, out: &Mutex<Pending>) {
    let cancelled = || progress.cancel.load(Ordering::Relaxed);
    let mut previous = None;
    let mut failures = 0;
    while !cancelled() {
        let started = Instant::now();
        let (changes,measurement) = observe(root,progress,workers);
        let mut tree = match measurement {
            Ok(tree) => {
                failures = 0;
                tree
            }
            // npm and similar tools may replace directories during a walk.
            Err(_) if !cancelled() && failures < 2 => {
                failures += 1;
                thread::park_timeout(TICK / 2);
                continue;
            }
            Err(error) => {
                publish(out, Err(error));
                return;
            }
        };
        let probes = probe_downloads(&mut tree, progress);
        if cancelled() { return; }
        let stamp = compact(&mut tree, progress);
        if cancelled() { return; }
        if previous != Some(stamp) {
            previous = Some(stamp);
            publish(out, Ok(tree));
        }
        // Cap scanner duty cycle on slow disks. Even a constantly dirty tree
        // yields to the build between samples. If a volume doesn't support
        // notifications, periodically refresh at a lower rate.
        let cost = started.elapsed();
        let cooldown = TICK.saturating_sub(cost).max(cost.min(Duration::from_secs(2)));
        #[cfg(windows)]
        let period = if changes.is_some() { Duration::from_secs(30) }
            else { Duration::from_secs(1) };
        #[cfg(unix)]
        let period = changes.as_ref().map_or(Duration::from_secs(1),Changes::reconcile);
        let reconcile = period.max(cost * 4);
        let finished = Instant::now();
        thread::park_timeout(cooldown);
        let mut tick = 0;
        while !cancelled() {
            // Poll confirmed open writers and the four likeliest new ones.
            // Stagger the rest instead of opening 64 idle files every 300 ms.
            if finished.elapsed() >= reconcile
                || changes.as_ref().is_some_and(Changes::dirty)
                || (tick % 4 == 0 && !fs::symlink_metadata(root)
                    .is_ok_and(|m| m.is_dir() && !scan::is_link(&m)))
                || probes.iter().enumerate().any(|(i, p)| {
                    (p.active || i < 4 || i % 16 == tick % 16)
                        && open_size(&p.path).is_some_and(|s| s != p.bytes)
                }) {
                break;
            }
            tick += 1;
            thread::park_timeout(TICK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            Self(crate::tests::fixture("watch"))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
    }
    fn until(watcher: &Watcher, condition: impl Fn(&Tree) -> bool) -> Tree {
        let start = Instant::now();
        loop {
            if let Some((_, result)) = watcher.poll() {
                let tree = result.unwrap();
                if condition(&tree) { return tree; }
            }
            assert!(start.elapsed() < Duration::from_secs(6), "watch timed out");
            thread::sleep(Duration::from_millis(15));
        }
    }
    fn stop(watch: Watcher) {
        let progress = watch.progress.clone();
        drop(watch);
        assert!(progress.cancel.load(Ordering::Relaxed));
        // Let the worker release the directory handle before fixture teardown.
        let deadline = Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(&progress) > 1 {
            assert!(Instant::now() < deadline, "worker did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn initial_sample_survives_coalescing() {
        let out = Mutex::new(Pending::default());
        for bytes in [0, 100, 200] {
            let mut tree = scan::demo();
            tree.nodes[0].bytes = bytes;
            publish(&out, Ok(tree));
        }
        let mut pending = out.lock().unwrap();
        assert_eq!(pending.take().unwrap().1.unwrap().at(0).bytes, 0);
        assert_eq!(pending.take().unwrap().1.unwrap().at(0).bytes, 200);
        assert!(pending.take().is_none());
    }

    #[test]
    fn watcher_ids_follow_renames_and_ignore_file_size() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        let partial = root.join("video.crdownload");
        let final_name = root.join("İzmir.webm");
        fs::write(&partial, b"aa").unwrap();
        fs::write(root.join("other"), b"aa").unwrap();
        fs::create_dir(root.join("old")).unwrap();
        let sig = |t: &Tree, name: &str| {
            t.nodes[1..].iter().find(|n| n.name == name).unwrap().sig
        };
        let before = final_sample(root, 1).unwrap();
        assert!(before.historical);
        let video = sig(&before, "video.crdownload");
        let folder = sig(&before, "old");
        assert_ne!(video, 0);
        assert_ne!(folder, 0);
        assert_ne!(video, sig(&before, "other"));

        fs::rename(&partial, &final_name).unwrap();
        fs::rename(root.join("old"), root.join("new")).unwrap();
        let renamed = final_sample(root, 1).unwrap();
        assert_eq!(sig(&renamed, "İzmir.webm"), video);
        assert_eq!(sig(&renamed, "new"), folder);
        fs::write(&final_name, b"more bytes").unwrap();
        fs::write(root.join("new/file.txt"), b"x").unwrap();
        let grown = final_sample(root, 1).unwrap();
        assert_eq!(sig(&grown, "İzmir.webm"), video);
        assert_eq!(sig(&grown, "new"), folder);
    }

    #[test]
    fn hard_links_and_missing_identity_do_not_reuse_cleanup_signatures() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        fs::write(root.join("a"), b"bytes").unwrap();
        // Sandboxed Windows accounts may lack permission to create links.
        // Duplicate-ID handling is also covered without filesystem privileges.
        let linked=match fs::hard_link(root.join("a"),root.join("b")) {
            Ok(())=>true,
            Err(e) if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported)=>false,
            Err(e)=>panic!("could not prepare hard-link test: {e}"),
        };
        let mut full = scan::scan_with(root,Arc::default(),1).unwrap();
        assert!(!full.historical);
        assert!(full.nodes[1..].iter().all(|n| n.sig != 0));
        let shallow = final_sample(root,1).unwrap();
        if linked { assert!(shallow.nodes[1..].iter().all(|n| n.sig == 0)); }
        assert!(crate::shell::plan(&shallow, &[1]).is_err());
        identity::attach(&root.join("missing"), &mut full.nodes[1..], &Progress::default());
        assert!(full.nodes[1..].iter().all(|n| n.sig == 0));
    }

    #[test]
    fn nested_writes_rename_and_removal() {
        let fixture = Fixture::new();
        let watch = start(fixture.0.clone(), 2);
        until(&watch, |t| t.nodes.len() == 1);
        let folder = fixture.0.join("node_modules");
        fs::create_dir(&folder).unwrap();
        until(&watch, |t| t.nodes.len() == 2);
        let file = folder.join("index.js");
        fs::write(&file, b"abc").unwrap();
        let t = until(&watch, |t| t.at(0).bytes == 3);
        assert!(t.historical && t.at(1).children().is_empty());
        assert_eq!((t.nodes.len(), t.at(1).files, t.at(1).bytes), (2, 1, 3));
        fs::write(&file, b"abcdef").unwrap();
        until(&watch, |t| t.at(0).bytes == 6);
        let renamed = fixture.0.join("renamed");
        fs::rename(folder, &renamed).unwrap();
        until(&watch, |t| t.at(1).name == "renamed");
        fs::remove_file(renamed.join("index.js")).unwrap();
        until(&watch, |t| t.at(0).files == 0 && t.at(1).bytes == 0);
        stop(watch);
    }

    #[test]
    #[cfg(unix)]
    fn growing_existing_nested_file_changes_parent_without_close() {
        let fixture=Fixture::new();
        let nested=fixture.0.join("node_modules").join("package");
        fs::create_dir_all(&nested).unwrap();
        let path=nested.join("one.js");
        fs::write(&path,b"x").unwrap();
        let watch=start(fixture.0.clone(),2);
        until(&watch,|t|t.at(0).bytes==1);
        let mut writer=fs::OpenOptions::new().append(true).open(path).unwrap();
        writer.write_all(b"1234").unwrap();
        let tree=until(&watch,|t|t.at(0).bytes==5);
        assert_eq!(tree.at(1).bytes,5);
        stop(watch);
    }

    #[test]
    fn final_sample_sees_last_write_with_download_handle_still_open() {
        let fixture=Fixture::new();
        let path=fixture.0.join("download.part");
        let mut writer=fs::File::create(path).unwrap();
        assert_eq!(final_sample(&fixture.0,1).unwrap().at(0).bytes,0);
        // Timed captures can end before the watcher's first 300ms tick.
        writer.write_all(&vec![1;1_000_000]).unwrap();
        let last=final_sample(&fixture.0,1).unwrap();
        assert_eq!(last.at(0).bytes,1_000_000);
        assert_eq!(last.at(1).bytes,1_000_000);
        assert!(last.historical);
        drop(writer);
    }

    #[cfg(windows)]
    #[test]
    fn a_guarded_download_stays_observable_without_counting_a_link_twice(){
        let fixture=Fixture::new();
        let path=fixture.0.join("test.part");
        let mut writer=fs::File::create(&path).unwrap();
        writer.write_all(&[1;1024]).unwrap();
        let mut tree=scan::scan_with(&fixture.0,Default::default(),1).unwrap();
        tree.nodes[1].guarded=true; // Also cover filesystems with eager directory updates.
        let probes=probe_downloads(&mut tree,&Progress::default());
        assert_eq!(probes.len(),1);
        assert!(!crate::shell::allowed(&tree,1));
        writer.write_all(&[1;1024]).unwrap();
        assert_eq!(open_size(&probes[0].path),Some(2048));
        drop(writer);
        if let Err(e)=fs::hard_link(&path,fixture.0.join("alias.part")){
            if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported){return}
            panic!("{e}");
        }
        assert_eq!(open_size(&path),None);
        let last=final_sample(&fixture.0,1).unwrap();
        assert_eq!((last.at(0).bytes,last.at(0).files),(2048,1));
    }

    #[test]
    fn open_download_changes_before_close() {
        let fixture = Fixture::new();
        let watch = start(fixture.0.clone(), 1);
        until(&watch, |t| t.at(0).files == 0);
        let mut writer = fs::File::create(fixture.0.join("growing.bin")).unwrap();
        until(&watch, |t| t.at(0).files == 1);
        for i in 1..=3 {
            writer.write_all(&[0x42; 32768]).unwrap();
            let tree = until(&watch, |t| t.at(0).bytes == 32768 * i);
            assert_eq!(tree.at(1).bytes, 32768 * i);
        }
        drop(writer);
        stop(watch);
    }
}
