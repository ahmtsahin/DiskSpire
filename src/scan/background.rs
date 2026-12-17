//! Single-threaded metadata traversal for scheduled snapshots. Leave one open
//! iterator per ancestor, two batches of ordinary direct children, and the
//! direct summaries affected by unresolved hard-link ownership.
use super::{below, digest, exact, is_link, next_entry, read_folder, skip, Id, Node, Tree};
use crate::history::MAX;
use std::{
    cmp::Ordering,
    fs,
    path::{Component, Path},
    time::{Duration, Instant},
};

struct Frame {
    node: Node,
    entries: fs::ReadDir,
}

fn rank(a: &Node, b: &Node) -> Ordering {
    b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name))
}

fn trim(nodes: &mut Vec<Node>) {
    if nodes.len() > MAX {
        nodes.select_nth_unstable_by(MAX, rank);
        nodes.truncate(MAX);
    }
}

/// Return a read-only shallow tree and the full count of included direct
/// entries, including those outside the history limit. Never publish a partial
/// result on cancellation. The caller decides when to write the snapshot.
pub fn measure(root: &Path, mut cancel: impl FnMut() -> bool) -> Result<(Tree, usize), String> {
    let start = Instant::now();
    if cancel() { return Err(tr!(ScanStopped).into()); }
    if root.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(tr!(SelectPath).into());
    }
    let open_root = || fs::symlink_metadata(exact(root)).map_err(|e| format!("{} {e}", tr!(Unreadable)));
    let meta = open_root()?;
    if !meta.is_dir() || is_link(&meta) { return Err(tr!(SelectLocal).into()); }
    #[cfg(unix)]
    let boundary=super::boundary::Boundary::new(root,&meta)?;
    let name = root.file_name().unwrap_or(root.as_os_str()).to_os_string();
    let mut path = root.to_path_buf();
    let mut stack = vec![Frame {
        node: Node::new(name, 0, &meta),
        entries: fs::read_dir(exact(root)).map_err(|_| tr!(NoneReadable))?,
    }];
    let mut top = Vec::with_capacity(MAX * 2);
    let mut direct = 0usize;
    let mut visited = 1usize;
    let mut last_check = start;
    let mut space=super::Space::default();
    let mut unreadable=Vec::new();
    let links=super::accounting::Links::default();
    let mut pending=std::collections::HashMap::new();
    let mut linked_branch=false;

    let mut first = loop {
        if last_check.elapsed() >= Duration::from_millis(100) {
            if cancel() { return Err(tr!(ScanStopped).into()); }
            last_check = Instant::now();
        }
        let current = stack.last_mut().unwrap();
        let child = match next_entry(&mut current.entries, &mut current.node.skipped, &mut space) {
            None => {
                let finished = stack.pop().unwrap().node;
                if stack.is_empty() { break finished; }
                path.pop();
                finished
            }
            Some(entry) => {
                let name = entry.file_name();
                let meta = match entry.metadata() {
                    Ok(meta) => meta,
                    Err(e) => {
                        #[cfg(unix)]
                        let e = boundary.own_error(&path, &name, e);
                        space.unread(&e);
                        unreadable.push(path.join(&name));
                        current.node.skipped = current.node.skipped.saturating_add(1);
                        continue;
                    }
                };
                if skip(&name, &meta) {
                    space.excluded(Some(&meta));
                    current.node.skipped = current.node.skipped.saturating_add(1);
                    continue;
                }
                #[cfg(unix)]
                if !boundary.includes(&path,&name,&meta) {
                    space.excluded(Some(&meta));
                    current.node.skipped=current.node.skipped.saturating_add(1);
                    continue;
                }
                visited += 1;
                if visited > 10_000_000 { return Err(tr!(ScanStopped).into()); }
                let mut n = Node::new(name, 0, &meta);
                if !n.dir(){
                    space.include(&links,&path,&mut n,&meta,0);
                    linked_branch|=n.alias();
                }
                if n.dir() {
                    path.push(&n.name);
                    // Recheck the child before descent in case its directory
                    // entry was replaced by a link after the listing.
                    #[cfg(windows)]
                    let descend=fs::symlink_metadata(exact(&path)).map(|m| m.is_dir() && !skip(&n.name, &m));
                    #[cfg(unix)]
                    let descend=boundary.check(&path);
                    let listing = descend.and_then(|ready| if ready { read_folder(&exact(&path)) }
                        else { Err(std::io::ErrorKind::NotADirectory.into()) });
                    match listing {
                        Ok(entries) => {
                            stack.push(Frame { node: n, entries });
                            continue;
                        }
                        Err(e) => space.unread(&e),
                    }
                    unreadable.push(path.clone());
                    path.pop();
                    n.skipped = 1;
                }
                n
            }
        };

        // Fold a completed subtree exactly as Tree::finish does. Only a
        // direct child's node survives the fold, without descendant indices.
        let parent = &mut stack.last_mut().unwrap().node;
        parent.bytes = parent.bytes.saturating_add(child.bytes);
        parent.files = parent.files.saturating_add(child.files);
        parent.skipped = parent.skipped.saturating_add(child.skipped);
        parent.modified = parent.modified.max(child.modified);
        parent.guarded |= child.guarded;
        parent.sig = parent.sig.wrapping_add(digest(&(child.sig, &child.name, child.bytes, child.files)));
        if stack.len() == 1 {
            direct += 1;
            if std::mem::take(&mut linked_branch) {
                // This child can still gain bytes and enter the largest 512.
                pending.insert(child.name.clone(),child);
            }else{
                top.push(child);
                if top.len() == MAX * 2 { trim(&mut top); }
            }
        }
    };

    if cancel() { return Err(tr!(ScanStopped).into()); }
    // A drive that disappeared leaves only part of its contents behind.
    open_root()?;
    if direct == 0 && first.skipped != 0 { return Err(tr!(NoneReadable).into()); }
    links.finish_summary(&path,&mut first,&mut pending)?;
    for child in pending.into_values(){
        top.push(child);
        if top.len()==MAX*2 {trim(&mut top);}
    }
    if cancel(){return Err(tr!(ScanStopped).into())}
    trim(&mut top);
    top.sort_unstable_by(rank);
    first.start = 1;
    first.end = 1 + top.len() as Id;
    top.insert(0, first);
    // History needs sample=false and historical=false when saving. Protect
    // every retained node independently so no shallow result permits cleanup.
    for n in &mut top { n.guarded = true; }
    (space.full_volume,space.reserved)=super::storage::scope(root);
    let unreadable = below(root, &unreadable);
    Ok((Tree { root: path, nodes: top, space, unreadable, elapsed: start.elapsed().as_secs_f32(), ..Tree::default() }, direct))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            Self(crate::tests::fixture("summary"))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
    }

    #[test]
    #[cfg(unix)]
    fn symlinks_special_files_and_alias_roots_are_not_traversed() {
        use std::{ffi::CString,os::unix::{ffi::OsStrExt,fs::symlink}};
        let f=Fixture::new();
        let root=f.0.join("content");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("data"),b"abc").unwrap();
        symlink(&root,root.join("cycle")).unwrap();
        symlink(f.0.join("missing"),root.join("broken")).unwrap();
        let pipe=CString::new(root.join("pipe").as_os_str().as_bytes()).unwrap();
        // SAFETY: this new FIFO is wholly within the private test fixture.
        assert_eq!(unsafe{libc::mkfifo(pipe.as_ptr(),0o600)},0);
        let full=super::super::scan_with(&root,Default::default(),2).unwrap();
        let (brief,count)=measure(&root,||false).unwrap();
        assert_eq!(count,1);
        for tree in [&brief,&full] {
            assert_eq!(tree.at(0).bytes,3);
            assert_eq!(tree.at(0).files,1);
            assert_eq!(tree.at(0).skipped,3);
        }
        let alias=root.join("cycle/");
        assert!(measure(&alias,||false).is_err());
        assert!(super::super::scan_with(&alias,Default::default(),1).is_err());
    }

    #[test]
    fn summary_matches_regular_scan_and_cannot_authorize_cleanup() {
        let dir = Fixture::new();
        let root = &dir.0;
        fs::create_dir_all(root.join("örnek/node_modules/package")).unwrap();
        fs::create_dir_all(root.join("örnek/$Recycle.Bin")).unwrap();
        fs::create_dir_all(root.join("System Volume Information")).unwrap();
        fs::create_dir(root.join("empty")).unwrap();
        fs::write(root.join("örnek/node_modules/package/data"), b"123456789").unwrap();
        fs::write(root.join("örnek/$Recycle.Bin/ignored"), b"ignored").unwrap();
        fs::write(root.join("z.bin"), b"abc").unwrap();
        let full = super::super::scan_with(root, Default::default(), 1).unwrap();
        let (tree, count) = measure(root, || false).unwrap();
        assert_eq!((tree.at(0).bytes, tree.at(0).files, tree.at(0).skipped), (12, 2, 2));
        assert_eq!(count, 3);
        assert_eq!(tree.root, *root);
        assert_eq!(tree.nodes.len(), count + 1);
        assert!(!tree.historical && !tree.sample);
        let mut ids = full.top(0);
        full.sort(&mut ids);
        for (i, id) in std::iter::once(0).chain(ids).enumerate() {
            let n = &tree.nodes[i];
            let expected = full.at(id);
            assert_eq!(n.name, expected.name);
            assert_eq!((n.bytes, n.files, n.skipped, n.modified, n.cache, n.sig),
                (expected.bytes, expected.files, expected.skipped, expected.modified, expected.cache, expected.sig));
            assert!(n.guarded);
            if i > 0 { assert!(n.children().is_empty()); }
            assert!(!crate::shell::allowed(&tree, i as Id));
        }
    }

    #[test]
    fn summary_retains_largest_512_and_counts_the_rest() {
        let dir = Fixture::new();
        let count = MAX * 2 + 5;
        for i in (0..count).rev() {
            fs::write(dir.0.join(format!("f{i:04}")), b"x").unwrap();
        }
        fs::create_dir(dir.0.join("zzz")).unwrap();
        fs::write(dir.0.join("zzz/big"), b"12345").unwrap();
        let (tree, seen) = measure(&dir.0, || false).unwrap();
        assert_eq!((seen, tree.nodes.len()), (count + 1, MAX + 1));
        assert_eq!(tree.at(0).children().len(), MAX);
        assert_eq!(tree.at(0).bytes, count as u64 + 5);
        assert_eq!(tree.at(0).files, count as u32 + 1);
        assert_eq!(tree.at(1).name, "zzz");
        assert_eq!(tree.at(2).name, "f0000");
        assert_eq!(tree.nodes.last().unwrap().title(), format!("f{:04}", MAX - 2));
    }

    #[test]
    fn cancellation_cannot_yield_an_empty_or_partial_snapshot() {
        let dir = Fixture::new();
        assert!(measure(&dir.0, || true).is_err());
        let mut checks = 0;
        assert!(measure(&dir.0, || { checks += 1; checks > 1 }).is_err());
        let (tree, seen) = measure(&dir.0, || false).unwrap();
        assert_eq!((seen, tree.at(0).bytes, tree.nodes.len()), (0, 0, 1));
    }
}
