//! Unprivileged NTFS scan. Use batched directory records for metadata and keep
//! file identities transient. An active writer can outpace its directory entry,
//! so consumers must still revalidate before opening or moving anything.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    io,
    mem::{offset_of, size_of},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::ERROR_NO_MORE_FILES,
    Storage::FileSystem::{
        FileCompressionInfo, FileIdExtdDirectoryInfo, FileIdInfo,
        GetFileInformationByHandleEx, GetVolumeInformationByHandleW, FILE_ATTRIBUTE_COMPRESSED,
        FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE,
        FILE_COMPRESSION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_EXTD_DIR_INFO, FILE_ID_INFO, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES,
    },
};

type FileId = [u8; 16];
type Index = Vec<(u64, Option<u64>)>;
const MAX_NODES: usize = 10_000_000;
const OFFLINE: u32 = FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
const EXCLUDED: u32 = OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE;
const FLAGS: u32 = FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT;
const NAME_OFFSET: usize = offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);

// Only 64-bit NTFS references (including the sequence number) can match
// layout records. Never truncate a wider identifier into an unrelated ID.
fn reference(key: FileId) -> u64 {
    let value = u128::from_le_bytes(key);
    if value >= u64::MAX as u128 { 0 } else { value as u64 }
}

fn missing_id(key: FileId) -> bool {
    matches!(u128::from_le_bytes(key), 0 | u128::MAX) || key == (u64::MAX as u128).to_le_bytes()
}

fn identity(file: &fs::File) -> io::Result<FILE_ID_INFO> {
    let mut info = std::mem::MaybeUninit::<FILE_ID_INFO>::uninit();
    // SAFETY: FileIdInfo writes FILE_ID_INFO on success; file remains open.
    unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(), FileIdInfo, info.as_mut_ptr().cast(), size_of::<FILE_ID_INFO>() as u32,
        ) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info.assume_init())
    }
}

fn ntfs(file: &fs::File) -> bool {
    let mut name = [0u16; 32];
    // SAFETY: the filesystem buffer is sized in UTF-16 units. All other
    // outputs are optional. Query the actual opened handle, not a path string.
    let result = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(), null_mut(), 0, null_mut(), null_mut(), null_mut(),
            name.as_mut_ptr(), name.len() as u32,
        )
    };
    result != 0 && name.starts_with(&[78, 84, 70, 83, 0]) // NTFS
}

fn open_dir(path: &Path) -> io::Result<(fs::File, fs::Metadata, FILE_ID_INFO)> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .custom_flags(FLAGS | FILE_FLAG_BACKUP_SEMANTICS)
        .open(exact(path))?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & EXCLUDED != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let id = identity(&file)?;
    Ok((file, meta, id))
}

// Directory AllocationSize is not enough for compressed and sparse files.
// Use attribute access only on these exceptions, and never trust a replacement.
fn compressed_bytes(path: &Path, volume: u64, expected: FileId) -> Option<u64> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES).custom_flags(FLAGS).open(exact(path)).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.file_attributes() & EXCLUDED != 0 {
        return None;
    }
    let id = identity(&file).ok()?;
    if id.VolumeSerialNumber != volume || id.FileId.Identifier != expected {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<FILE_COMPRESSION_INFO>::uninit();
    // SAFETY: the query and output types match; only read a successful query.
    unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(), FileCompressionInfo, info.as_mut_ptr().cast(),
            size_of::<FILE_COMPRESSION_INFO>() as u32,
        ) == 0 {
            return None;
        }
        u64::try_from(info.assume_init().CompressedFileSize).ok()
    }
}

struct Pending {
    id: Id,
    path: PathBuf,
    expected: FileId,
}

struct Row {
    node: Node,
    key: FileId,
    allocation: Option<u64>,
}

#[derive(Default)]
struct Listing {
    rows: Vec<Row>,
    skipped: u32,
    space: Space,
}

impl Listing {
    fn push(&mut self, parent: &Pending, volume: u64, item: &FILE_ID_EXTD_DIR_INFO, name: OsString) -> io::Result<()> {
        let attr = item.FileAttributes;
        let dir = attr & DIR != 0;
        let key = item.FileId.Identifier;
        let bytes = if dir { 0 } else { item.EndOfFile.max(0) as u64 };
        if attr & EXCLUDED != 0 || !addressable(&name)
            || (dir && (name.eq_ignore_ascii_case(OsStr::new("$Recycle.Bin"))
            || name.eq_ignore_ascii_case(OsStr::new("System Volume Information"))))
        {
            self.skipped += 1;
            self.space.known_skips += 1;
            if !dir && attr & OFFLINE != 0 {
                self.space.offline_files += 1;
                self.space.offline = self.space.offline.saturating_add(bytes);
            }
            return Ok(());
        }
        if (dir && missing_id(key)) || (!dir && item.EndOfFile < 0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let allocation = if dir || missing_id(key) {
            None
        } else if attr & (FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED) != 0 {
            compressed_bytes(&parent.path.join(&name), volume, key)
        } else {
            u64::try_from(item.AllocationSize).ok()
        };
        let node = Node::windows(name, parent.id, attr, bytes,
            item.CreationTime as u64, item.LastWriteTime as u64, item.LastAccessTime as u64);
        self.rows.push(Row { node, key, allocation });
        Ok(())
    }

    fn batch(&mut self, buf: &[u64], parent: &Pending, volume: u64) -> io::Result<()> {
        let mut offset = 0usize;
        let len = std::mem::size_of_val(buf);
        loop {
            let remaining = len - offset;
            if offset % 8 != 0 || remaining < size_of::<FILE_ID_EXTD_DIR_INFO>() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // SAFETY: the initialized u64 buffer has 8-byte alignment. Both
            // structure bounds and alignment are checked above. All fields are integers.
            let row = unsafe { &*buf.as_ptr().add(offset / 8).cast::<FILE_ID_EXTD_DIR_INFO>() };
            let next = row.NextEntryOffset as usize;
            let bytes = row.FileNameLength as usize;
            if !(2..=510).contains(&bytes) || bytes % 2 != 0 || NAME_OFFSET + bytes > remaining
                || (next != 0 && (next < NAME_OFFSET + bytes || next > remaining || next % 8 != 0))
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // SAFETY: bytes is even and the complete UTF-16 name fits in this
            // record. Derive the pointer from the buffer, not the one-element field.
            let name = unsafe {
                std::slice::from_raw_parts(buf.as_ptr().cast::<u8>().add(offset + NAME_OFFSET).cast::<u16>(), bytes / 2)
            };
            if name != [46] && name != [46, 46] {
                if name.contains(&0) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.push(parent, volume, row, OsString::from_wide(name))?;
            }
            if next == 0 {
                return Ok(());
            }
            offset += next;
        }
    }

    fn read(&mut self, task: &Pending, volume: u64, buf: &mut [u64], p: &Progress) -> io::Result<()> {
        let (file, _, id) = open_dir(&task.path)?;
        if id.VolumeSerialNumber != volume || id.FileId.Identifier != task.expected {
            // Something else took the name since the parent was listed.
            return Err(io::ErrorKind::NotFound.into());
        }
        while !p.stopped() {
            // SAFETY: one private writable buffer per worker. Repeated calls
            // advance the enumeration cursor on this freshly opened directory.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(), FileIdExtdDirectoryInfo, buf.as_mut_ptr().cast(),
                    std::mem::size_of_val(buf) as u32,
                )
            };
            if ok == 0 {
                let err = io::Error::last_os_error();
                return if err.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(()) } else { Err(err) };
            }
            self.batch(buf, task, volume)?;
            if self.rows.len() >= MAX_NODES {
                p.cancel.store(true, Relaxed);
            }
        }
        Ok(())
    }
}

// The NTFS directory class exposes identity, but not the number of hard links.
// Remember one compact owner per file, never one full path per file.
struct Owner {
    id: Id,
    linked: bool,
    allocation: Option<u64>,
}

struct State {
    tree: Tree,
    owners: HashMap<FileId, Owner>,
    unidentified: u64,
    index: Option<Index>,
    directories: HashSet<FileId>,
    pending: Vec<Pending>,
    active: usize,
    error: Option<String>,
}

impl State {
    fn add_file(&mut self, parent: &Path, id: Id, row: &mut Row) {
        use std::collections::hash_map::Entry;
        let node = &mut row.node;
        self.tree.space.paths = self.tree.space.paths.saturating_add(node.bytes);
        if missing_id(row.key) {
            self.unidentified += 1;
            self.tree.space.missing(node);
            return;
        }
        let mut owner = Owner { id, linked: false, allocation: row.allocation };
        let alias = match self.owners.entry(row.key) {
            Entry::Vacant(slot) => {
                slot.insert(owner);
                return;
            }
            Entry::Occupied(mut slot) => {
                let current = slot.get().id;
                slot.get_mut().linked = true;
                owner.linked = true;
                // The same lexical owner wins regardless of worker order.
                if parent.join(&node.name) < self.tree.path(current) {
                    slot.insert(owner);
                    &mut self.tree.nodes[current as usize]
                } else {
                    node
                }
            }
        };
        self.tree.space.aliases += 1;
        self.tree.space.repeated = self.tree.space.repeated.saturating_add(alias.bytes);
        alias.guarded = true;
        alias.bytes = 0;
        alias.files = 0;
    }

    fn publish(&mut self, task: Pending, list: Listing, p: &Progress) {
        if self.tree.nodes.len() + list.rows.len() > MAX_NODES {
            p.cancel.store(true, Relaxed);
            return;
        }
        let first = self.tree.nodes.len() as Id;
        let mut skipped = list.skipped;
        self.tree.space.merge(list.space);
        for mut row in list.rows {
            let id = self.tree.nodes.len() as Id;
            if row.node.dir() {
                if !self.directories.insert(row.key) {
                    skipped += 1;
                    continue;
                }
                self.pending.push(Pending { id, path: task.path.join(&row.node.name), expected: row.key });
            } else {
                self.add_file(&task.path, id, &mut row);
            }
            if let Some(index) = &mut self.index {
                index.push((reference(row.key), None));
            }
            self.tree.nodes.push(row.node);
        }
        let end = self.tree.nodes.len() as Id;
        let node = &mut self.tree.nodes[task.id as usize];
        node.start = first;
        node.end = end;
        node.skipped = skipped;
        p.dirs.fetch_add(1, Relaxed);
        p.skipped.fetch_add(skipped as u64, Relaxed);
        p.files.store(self.owners.len() as u64 + self.unidentified, Relaxed);
        p.bytes.store(self.tree.space.unique(), Relaxed);
    }

    fn finish(mut self, p: &Progress) -> Result<(Tree, Index), String> {
        if p.stopped() {
            return Err(tr!(ScanStopped).into());
        }
        if let Some(message) = self.error {
            return Err(message);
        }
        // The standard walker also computes subtree signatures with *every*
        // linked name uncharged. Credit the lexical owner only after folding.
        let mut credits = Vec::new();
        for Owner { id, allocation, linked } in self.owners.into_values() {
            let i = id as usize;
            let bytes = self.tree.nodes[i].bytes;
            if let Some(index) = &mut self.index {
                index[i].1 = allocation;
            }
            if let Some(actual) = allocation {
                self.tree.space.charge(bytes, actual);
            } else {
                self.tree.space.missing(&mut self.tree.nodes[i]);
            }
            if linked {
                credits.push((i,bytes));
                let node = &mut self.tree.nodes[i];
                node.guarded = true;
                node.files = 0;
                node.bytes = 0;
            }
        }
        self.tree.finish();
        for (i, bytes) in credits {
            accounting::Links::credit_tree(&mut self.tree.nodes, i, bytes);
        }
        let root = self.tree.at(0);
        if root.skipped != 0 && root.children().is_empty() {
            return Err(tr!(NoneReadable).into());
        }
        if p.stopped() {
            return Err(tr!(ScanStopped).into());
        }
        Ok((self.tree, self.index.unwrap_or_default()))
    }
}

fn walk(root: &Path, p: Arc<Progress>, threads: usize, indexed: bool) -> Result<(Tree, Index), String> {
    let start = Instant::now();
    if p.stopped() {
        return Err(tr!(ScanStopped).into());
    }
    let (handle, meta, info) = open_dir(root).map_err(|e| format!("{} {e}", tr!(Unreadable)))?;
    if !ntfs(&handle) {
        return Err(tr!(SelectLocal).into());
    }
    let volume = info.VolumeSerialNumber;
    let expected = info.FileId.Identifier;
    if missing_id(expected) {
        return Err(tr!(Unreadable).into());
    }
    let node = Node::new(root.file_name().unwrap_or(root.as_os_str()).to_owned(), 0, &meta);
    let mut tree = Tree {
        root: root.to_owned(), nodes: vec![node], method: Method::Automatic,
        ..Default::default()
    };
    (tree.space.full_volume, tree.space.reserved) = storage::scope(root);
    let state = Mutex::new(State {
        tree, owners: HashMap::new(), directories: HashSet::from([expected]),
        unidentified: 0, index: indexed.then(|| vec![(reference(expected), None)]),
        pending: vec![Pending { id: 0, path: root.to_owned(), expected }],
        active: 0, error: None,
    });
    let wake = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, 12) {
            scope.spawn(|| {
                let mut buf = vec![0u64; 8192];
                loop {
                    let task = {
                        let mut s = state.lock().unwrap();
                        loop {
                            if s.error.is_some() || p.stopped() {
                                wake.notify_all();
                                return;
                            }
                            if let Some(task) = s.pending.pop() {
                                s.active += 1;
                                break task;
                            }
                            if s.active == 0 {
                                return;
                            }
                            s = wake.wait(s).unwrap();
                        }
                    };
                    let mut list = Listing::default();
                    let mut result = list.read(&task, volume, &mut buf, &p);
                    if result.as_ref().is_err_and(super::drive_error) {
                        // A drive can recover from a failed read. Ask once more
                        // before a whole branch is missing from the total, and
                        // keep whichever attempt got further.
                        let mut again = Listing::default();
                        let second = again.read(&task, volume, &mut buf, &p);
                        if second.is_ok() || again.rows.len() > list.rows.len() {
                            (list, result) = (again, second);
                        }
                    }
                    let mut s = state.lock().unwrap();
                    s.active -= 1;
                    if let Err(e) = result {
                        // Malformed records mean that this reader does not suit the
                        // volume, so start over with the standard walk. Any other
                        // failure concerns one folder. Leave it out, as the standard
                        // walk does, and tell a failing drive from a folder that is
                        // only protected, replaced or already gone.
                        if task.id == 0 || e.kind() == io::ErrorKind::InvalidData {
                            s.error = Some(format!("{} {e}", tr!(Unreadable)));
                        } else {
                            // A listing that broke off half way is not a stable exclusion.
                            if list.rows.is_empty() && list.skipped == 0 {
                                list.space.unread(&e);
                                s.tree.unreadable.push(task.path.clone());
                            } else {
                                list.space.failed(&e);
                            }
                            list.skipped += 1;
                        }
                    }
                    if s.error.is_none() && !p.stopped() {
                        s.publish(task, list, &p);
                    }
                    if s.active == 0 || s.pending.len() > 1 || p.stopped() {
                        wake.notify_all();
                    } else if !s.pending.is_empty() {
                        wake.notify_one();
                    }
                }
            });
        }
    });
    let (mut tree, ids) = state.into_inner().unwrap().finish(&p)?;
    // Single folders may be missing, but not the drive. One that disappeared
    // leaves only part of its contents behind.
    let (_, _, info) = open_dir(root).map_err(|e| format!("{} {e}", tr!(Unreadable)))?;
    if info.VolumeSerialNumber != volume || info.FileId.Identifier != expected {
        return Err(tr!(Unreadable).into());
    }
    tree.unreadable = below(root, &tree.unreadable);
    tree.elapsed = start.elapsed().as_secs_f32();
    Ok((tree, ids))
}

/// Only a normal local fixed-drive root is eligible, never a UNC path, a
/// substituted directory or a volume mounted beneath another volume.
pub(crate) fn scan(root: &Path, p: Arc<Progress>, threads: usize) -> Result<Tree, String> {
    if !super::ntfs::eligible(root) {
        return Err(tr!(SelectLocal).into());
    }
    walk(root, p, threads, false).map(|(tree, _)| tree)
}

/// Store NTFS references only for reconciliation with the MFT helper. The
/// second column is the allocation charged to the node, never to an alias.
pub(crate) fn indexed(root: &Path, p: Arc<Progress>, threads: usize) -> Result<(Tree, Index), String> {
    if !super::ntfs::eligible(root) {
        return Err(tr!(SelectLocal).into());
    }
    walk(root, p, threads, true)
}

#[cfg(test)]
pub(super) fn fixture_index(root:&Path)->Result<(Tree,Index),String>{
    walk(root,Arc::default(),2,true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rejects_non_roots_before_opening_anything() {
        for name in [r"C:", r"C:\folder", r"C:\..\", r"\\server\share\", r"\\?\C:\", "."] {
            assert!(scan(Path::new(name), Arc::default(), 1).is_err());
            assert!(indexed(Path::new(name), Arc::default(), 1).is_err());
        }
    }

    #[test]
    fn directory_batch_rejects_bad_offsets_and_lengths() {
        let task = Pending { id: 0, path: PathBuf::new(), expected: [0; 16] };
        let mut list = Listing::default();
        for (next, len) in [(0, 0), (0, 3), (0, 512), (8, 2), (1024, 2), (95, 2)] {
            let mut buf = [0u64; 16];
            // SAFETY: the aligned fixture is larger than one header.
            let row = unsafe { &mut *buf.as_mut_ptr().cast::<FILE_ID_EXTD_DIR_INFO>() };
            row.NextEntryOffset = next;
            row.FileNameLength = len;
            assert!(list.batch(&buf, &task, 0).is_err());
        }
        assert!(list.rows.is_empty());
    }

    #[test]
    fn names_from_other_systems_are_left_out_without_stopping_the_listing() {
        let task = Pending { id: 0, path: PathBuf::from(r"C:\fixture"), expected: [0; 16] };
        for (name, kept) in [("a:b", 0), (r"a\b", 0), ("a/b", 0), ("a.b.", 1)] {
            let mut buf = [0u64; 32];
            let units: Vec<u16> = name.encode_utf16().collect();
            // SAFETY: the aligned fixture is larger than one header and its short
            // name. The pointer is derived from the whole buffer.
            unsafe {
                let start = buf.as_mut_ptr().cast::<u8>();
                let row = &mut *start.cast::<FILE_ID_EXTD_DIR_INFO>();
                row.FileNameLength = units.len() as u32 * 2;
                row.EndOfFile = 5;
                row.AllocationSize = 8;
                row.FileId.Identifier = [7; 16];
                std::ptr::copy_nonoverlapping(units.as_ptr(), start.add(NAME_OFFSET).cast(), units.len());
            }
            let mut list = Listing::default();
            list.batch(&buf, &task, 0).unwrap();
            assert_eq!((list.rows.len(), list.skipped), (kept, 1 - kept as u32), "{name}");
            assert_eq!(list.space.known_skips, list.skipped);
        }
    }

    #[test]
    fn one_folder_that_cannot_be_opened_does_not_stop_the_fast_scan() {
        let fixture = Fixture(crate::tests::fixture("ntfs-busy"));
        let root = &fixture.0;
        if !ntfs(&open_dir(root).unwrap().0) {
            return;
        }
        for name in ["busy", "free", "odd.", "odd"] {
            let dir = exact(&root.join(name));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("data.bin"), vec![1; name.len()]).unwrap();
        }
        // Another program keeps this folder to itself.
        let held = fs::OpenOptions::new().access_mode(FILE_LIST_DIRECTORY).share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(root.join("busy")).unwrap();
        let normal = scan_with(root, Arc::default(), 1).unwrap();
        for threads in [1, 4] {
            let (tree, _) = walk(root, Arc::default(), threads, false).unwrap();
            assert_eq!((tree.at(0).files, tree.at(0).bytes, tree.at(0).skipped), (3, 11, 1));
            assert_eq!(tree.space, normal.space);
        }
        drop(held);
        // The same listing again, now with a different folder under that name.
        let (mut buf, p) = (vec![0u64; 8192], Progress::default());
        let volume = open_dir(root).unwrap().2.VolumeSerialNumber;
        for path in [root.join("free"), root.join("gone")] {
            let task = Pending { id: 1, path, expected: [9; 16] };
            let error = Listing::default().read(&task, volume, &mut buf, &p).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn hard_link_attribution_is_order_independent() {
        // Even a sandbox that denies CreateHardLinkW can exercise both
        // possible arrival orders and the final allocation accounting.
        for order in [["z", "a"], ["a", "z"]] {
            let mut s = State {
                tree: Tree {
                    nodes: vec![Node { files: 0, ..example_node("root", 0, 0, 0, true) }],
                    ..Default::default()
                },
                owners: HashMap::new(), directories: HashSet::new(),
                unidentified: 0, index: Some(vec![(5, None)]),
                pending: vec![], active: 0, error: None,
            };
            let rows = order.map(|name| {
                let node = Node::windows(name.into(), 0, 0, 7, 1, 2, 3);
                Row { node, key: 42u128.to_le_bytes(), allocation: Some(4096) }
            });
            let p = Progress::default();
            s.publish(
                Pending { id: 0, path: PathBuf::new(), expected: [2; 16] },
                Listing { rows: rows.into(), ..Default::default() }, &p,
            );
            let (tree, index) = s.finish(&p).unwrap();
            assert_eq!(tree.at(0).bytes, 7);
            assert_eq!(tree.at(0).files, 1);
            assert_eq!(tree.space.repeated, 7);
            assert_eq!(tree.space.allocated, 4096);
            assert_eq!(tree.space.aliases, 1);
            assert_eq!(p.files.load(Relaxed), 1);
            assert_eq!(p.bytes.load(Relaxed), 7);
            let mut expected = 0u64;
            for (i, n) in tree.nodes.iter().enumerate().skip(1) {
                assert!(n.guarded);
                assert_eq!(n.alias(), n.name == "z");
                assert_eq!(index[i], (42, (!n.alias()).then_some(4096)));
                expected = expected.wrapping_add(digest(&(n.sig, &n.name, 0u64, 0u32)));
            }
            assert_eq!(tree.at(0).sig, expected);
        }
    }

    #[test]
    fn identity_and_unknown_allocation_are_not_guessed() {
        assert_eq!(reference([0; 16]), 0);
        assert_eq!(reference([255; 16]), 0);
        assert_eq!(reference((u64::MAX as u128).to_le_bytes()), 0);
        assert_eq!(reference(((1u128 << 64) | 42).to_le_bytes()), 0);
        let id = (12u64 << 48) | 42;
        assert_eq!(reference(u128::from(id).to_le_bytes()), id);
        let mut s = State {
            tree: Tree {
                nodes: vec![Node::windows("root".into(), 0, DIR, 0, 1, 2, 3)],
                ..Default::default()
            },
            owners: HashMap::new(), directories: HashSet::new(),
            unidentified: 0, index: Some(vec![(5, None)]),
            pending: vec![], active: 0, error: None,
        };
        let rows = ["a", "b", "c"].into_iter().map(|name| Row {
            node: Node::windows(name.into(), 0, 0, 3, 1, 2, 3),
            key: if name == "c" { 42u128.to_le_bytes() } else { [0;16] },
            allocation: None,
        }).collect();
        let p = Progress::default();
        s.publish(
            Pending { id: 0, path: PathBuf::new(), expected: [2; 16] },
            Listing { rows, ..Default::default() }, &p,
        );
        let (tree, index) = s.finish(&p).unwrap();
        assert_eq!(index, [(5, None), (0, None), (0, None), (42, None)]);
        assert!(tree.nodes.iter().all(|n| n.guarded && !n.alias()));
        assert_eq!((tree.at(0).files, tree.space.unavailable, tree.space.unknown), (3, 3, 9));
        assert_eq!(p.files.load(Relaxed), 3);
    }

    #[test]
    fn windows_signatures_keep_original_precision_and_guards() {
        let epoch = 116_444_736_000_000_000u64;
        let file = |written, read| Node::windows("data".into(), 1, 0, 7, epoch, written, read);
        let before = file(epoch + 1, epoch);
        let after = file(epoch + 2, epoch);
        assert_eq!(before.modified, after.modified);
        assert_ne!(before.sig, after.sig);
        assert_eq!(before.sig, file(epoch + 1, epoch + 10_000_000).sig);
        assert_eq!(file(epoch + 1, epoch + 10_000_000).accessed, 1);
        assert!(!before.guarded);
        for (name, attr) in [(".git", DIR), ("PAGEFILE.SYS", 0), ("system", 4)] {
            assert!(Node::windows(name.into(), 0, attr, 0, 0, 0, 0).guarded);
        }
        let dir = |t| Node::windows("dir".into(), 0, DIR, 0, epoch, t, t);
        assert_eq!(dir(epoch).sig, dir(epoch + 10_000_000).sig);
    }

    #[test]
    fn directory_scan_matches_a_small_local_fixture() {
        let fixture = Fixture(crate::tests::fixture("ntfs-directory"));
        let root = &fixture.0;
        if !ntfs(&open_dir(root).unwrap().0) {
            return;
        }
        let first = root.join("a");
        let last = root.join("z");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&last).unwrap();
        let data = last.join("original.bin");
        fs::write(&data, b"example").unwrap();
        let linked = match fs::hard_link(&data, first.join("kopya.bin")) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => false,
            Err(e) => panic!("hard-link fixture: {e}"),
        };
        let cache = first.join("node_modules");
        fs::create_dir(&cache).unwrap();
        let aged = cache.join("déjà-東京.bin");
        fs::write(&aged, b"data").unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(DAY * 40);
        let times = FileTimes::new().set_modified(old).set_accessed(old);
        fs::File::options().write(true).open(&aged).unwrap().set_times(times).unwrap();
        fs::OpenOptions::new().access_mode(windows_sys::Win32::Storage::FileSystem::FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&cache).unwrap().set_times(times).unwrap();
        let excluded = root.join("$Recycle.Bin");
        fs::create_dir(&excluded).unwrap();
        fs::write(excluded.join("ignored"), b"ignored").unwrap();
        let reserved = last.join(".git");
        fs::create_dir(&reserved).unwrap();
        // Force at least two batches without involving any real user files.
        for i in 0..640 {
            fs::write(root.join(format!("zero-{i:03}")), b"").unwrap();
        }
        let normal = scan_with(root, Arc::default(), 1).unwrap();
        let paths: HashMap<_,_> = (0..normal.nodes.len() as Id)
            .map(|i| (normal.path(i), normal.at(i))).collect();
        assert_eq!(normal.method, Method::Standard);
        for threads in [1, 4] {
            let progress = Arc::new(Progress::default());
            let with_index = threads == 4;
            let (tree, index) = walk(root, progress.clone(), threads, with_index).unwrap();
            assert_eq!(tree.method, Method::Automatic);
            assert!(!tree.historical && !tree.sample && tree.admin_bytes.is_none());
            assert_eq!(index.len(), if with_index { tree.nodes.len() } else { 0 });
            assert_eq!(tree.at(0).bytes, 11);
            assert_eq!(tree.at(0).files, 642);
            assert_eq!(tree.at(0).skipped, 1);
            assert_eq!(tree.space.aliases, u64::from(linked));
            assert_eq!(tree.space.repeated, if linked { 7 } else { 0 });
            assert_eq!(tree.space.unique(), tree.at(0).bytes);
            assert_eq!(tree.space, normal.space);
            assert_eq!(progress.bytes.load(Relaxed), 11);
            assert_eq!(progress.files.load(Relaxed), 642);
            assert_eq!(progress.dirs.load(Relaxed), 5);
            assert_eq!(progress.skipped.load(Relaxed), 1);
            assert_eq!(tree.nodes.len(), normal.nodes.len());
            for (id, node) in tree.nodes.iter().enumerate() {
                let path = tree.path(id as Id);
                let standard = paths[&path];
                assert_eq!((node.files, node.bytes, node.alias()), (standard.files, standard.bytes, standard.alias()));
                assert_eq!(node.sig, standard.sig, "signature mismatch at {path:?}");
                assert_eq!(node.guarded, standard.guarded, "guard mismatch at {path:?}");
                if with_index {
                    assert_ne!(index[id].0, 0);
                    assert_eq!(index[id].1.is_some(), !node.alias() && !node.dir());
                }
                if path == reserved || (linked && (path == data || path == first.join("kopya.bin"))) {
                    assert!(node.guarded);
                }
                if path == cache {
                    assert!(node.old());
                }
                if path == aged {
                    assert_eq!(node.modified, old.duration_since(UNIX_EPOCH).unwrap().as_secs());
                    assert!(age(node.accessed as u64) >= 39);
                }
                // Read only on the last pass, after checking the original access time.
                if with_index && path == aged {
                    let mut checked = crate::duplicates::files::Checked::open(&tree, id as Id).unwrap();
                    let mut bytes = vec![];
                    io::Read::read_to_end(&mut checked.handle, &mut bytes).unwrap();
                    assert_eq!(bytes.as_slice(), b"data");
                    assert!(checked.current(&tree));
                    drop(checked);
                    fs::write(&path, b"changed").unwrap();
                    assert!(crate::duplicates::files::Checked::open(&tree, id as Id).is_none());
                }
                for child in node.children() {
                    assert!(child > id as Id);
                    assert_eq!(tree.at(child).parent, id as Id);
                }
            }
        }
        let progress = Arc::new(Progress::default());
        progress.cancel.store(true, Relaxed);
        assert!(walk(root, progress, 2, false).is_err());
    }
}
