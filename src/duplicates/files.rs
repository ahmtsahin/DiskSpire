//! Validate the scan entry before reading any bytes and again on the open
//! handle after each pass. No path, timestamp or hash is a file identity.
use crate::scan::{self, Id, Node, Tree};
use std::{
    fs::{self, File, Metadata},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Identity(u64, u64);

pub(crate) struct Checked {
    pub id: Id,
    pub handle: File,
    pub identity: Identity,
    pub linked: bool,
    path: PathBuf,
}

fn matches_scan(meta: &Metadata, node: &Node) -> bool {
    meta.is_file() && !offline(meta) && !scan::is_link(meta) && meta.len() == node.bytes
        && Node::new(node.name.clone(), node.parent, meta).sig == node.sig
}

impl Checked {
    pub fn open(tree: &Tree, id: Id) -> Option<Self> {
        let node = tree.at(id);
        if node.dir() || node.bytes == 0 || node.skipped > 0 { return None }
        let path = std::path::absolute(tree.path(id)).ok()?;
        if path.components().any(|c| matches!(c, Component::ParentDir)) { return None }
        let handle = open_local(&path, node)?;
        let meta = handle.metadata().ok()?;
        if !matches_scan(&meta, node) { return None }
        let (identity, linked) = identify(&handle, &meta)?;
        Some(Self { id, handle, identity, linked, path })
    }

    pub fn current(&self, tree: &Tree) -> bool {
        let node = tree.at(self.id);
        self.handle.metadata().is_ok_and(|m| matches_scan(&m, node))
            && fs::symlink_metadata(&self.path).is_ok_and(|m| matches_scan(&m, node))
    }
}

#[cfg(windows)]
fn offline(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    };
    meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        | FILE_ATTRIBUTE_RECALL_ON_OPEN) != 0
}

#[cfg(windows)]
fn open_local(path: &Path, node: &Node) -> Option<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_SEQUENTIAL_SCAN,
    };
    // A subfolder could have become a junction since the original scan.
    let parents: Vec<_> = path.parent()?.ancestors().collect();
    for parent in parents.into_iter().rev() {
        let m = fs::symlink_metadata(parent).ok()?;
        if !m.is_dir() || scan::is_link(&m) || offline(&m) { return None }
    }
    if !matches_scan(&fs::symlink_metadata(path).ok()?, node) { return None }
    fs::OpenOptions::new().read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
        .open(path).ok()
}

#[cfg(windows)]
fn identify(file: &File, _: &Metadata) -> Option<(Identity, bool)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the live file owns the handle and success initializes all fields.
    let info = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 { return None }
        info.assume_init()
    };
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if info.nNumberOfLinks == 0 || index == 0 { return None }
    Some((Identity(info.dwVolumeSerialNumber.into(), index), info.nNumberOfLinks > 1))
}

#[cfg(target_os = "linux")]
fn offline(_: &Metadata) -> bool { false }

#[cfg(target_os = "macos")]
fn offline(meta: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    // SF_DATALESS is set on evicted File Provider/iCloud placeholders.
    const DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & DATALESS != 0
}

#[cfg(unix)]
fn identify(_: &File, meta: &Metadata) -> Option<(Identity, bool)> {
    use std::os::unix::fs::MetadataExt;
    if meta.ino() == 0 || meta.nlink() == 0 { return None }
    Some((Identity(meta.dev(), meta.ino()), meta.nlink() > 1))
}

#[cfg(target_os = "linux")]
fn open_local(path: &Path, node: &Node) -> Option<File> {
    use std::{ffi::CString, os::unix::{ffi::OsStrExt, io::{AsRawFd, FromRawFd}}};
    // Exclude a scanned file replaced by a device or FIFO before opening it.
    if !matches_scan(&fs::symlink_metadata(path).ok()?, node) { return None }
    // Resolve each segment against a pinned parent. O_PATH works on searchable
    // directories even when permission to list their contents is denied.
    let mut directory = None::<File>;
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let name = CString::new(part.as_os_str().as_bytes()).ok()?;
        let fd = directory.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
        let flags = libc::O_NOFOLLOW | libc::O_CLOEXEC | if parts.peek().is_some() {
            libc::O_PATH | libc::O_DIRECTORY
        } else {
            // A replacement FIFO must never leave the worker waiting for a writer.
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY
        };
        // SAFETY: fd stays valid across openat and name is NUL terminated.
        // The returned descriptor has just one owner and is closed on all paths.
        let raw = unsafe { libc::openat(fd, name.as_ptr(), flags) };
        if raw < 0 { return None }
        directory = Some(unsafe { File::from_raw_fd(raw) });
    }
    directory
}

#[cfg(target_os = "macos")]
fn open_local(path: &Path, node: &Node) -> Option<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // macOS's temporary directory often starts with /var, an OS-provided
    // symlink. Permit only these exact system mappings before O_NOFOLLOW_ANY.
    let mut actual = path.to_path_buf();
    for alias in ["/var", "/tmp"] {
        if let Ok(tail) = path.strip_prefix(alias) {
            let target = Path::new("/private").join(&alias[1..]);
            if fs::canonicalize(alias).ok()? != target { return None }
            actual = target.join(tail);
        }
    }
    if !matches_scan(&fs::symlink_metadata(&actual).ok()?, node) { return None }
    fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(actual).ok()
}
