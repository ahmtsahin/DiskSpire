//! Stable identities for direct children of an NTFS directory. The scanner
//! already has names and sizes, so enumerate IDs in batches with one handle.
use crate::scan::{self, Node, Progress};
use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    mem::{offset_of, size_of_val},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr::null_mut,
    sync::atomic::Ordering,
};
use windows_sys::Win32::{
    Foundation::{ERROR_HANDLE_EOF, ERROR_NO_MORE_FILES},
    Storage::FileSystem::{
        FileIdBothDirectoryInfo, GetFileInformationByHandleEx, GetVolumeInformationByHandleW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_BOTH_DIR_INFO as Info,
        FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
    },
};

/// Only used after marking a shallow watcher tree as historical. The normal
/// scanner's cleanup signature changes on writes and must never serve as an ID.
pub(crate) fn attach(root: &Path, children: &mut [Node], progress: &Progress) {
    for node in children.iter_mut() { node.sig = 0; }
    if children.is_empty() || progress.cancel.load(Ordering::Relaxed) { return; }
    let Some(dir) = ntfs_directory(root) else { return };
    if let Some(ids) = unique_ids(&dir, children, progress) {
        for (id, index) in ids {
            if let Some(i) = index { children[i].sig = id; }
        }
    }
}

fn ntfs_directory(root: &Path) -> Option<fs::File> {
    let dir = fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root).ok()?;
    let meta = dir.metadata().ok()?;
    if !meta.is_dir() || scan::is_link(&meta) { return None; }
    let mut name = [0u16; 32];
    // SAFETY: dir owns the handle and name contains the advertised number of WCHARs.
    let ok = unsafe {
        GetVolumeInformationByHandleW(dir.as_raw_handle(), null_mut(), 0, null_mut(),
            null_mut(), null_mut(), name.as_mut_ptr(), name.len() as u32)
    };
    (ok != 0 && name[..5].iter().copied().eq("NTFS\0".encode_utf16())).then_some(dir)
}

fn note(ids: &mut HashMap<u64, Option<usize>>, id: u64, index: Option<usize>) {
    ids.entry(id).and_modify(|slot| *slot = None).or_insert(index);
}

#[test]
fn repeated_ids_never_select_one_hard_link() {
    let mut ids=HashMap::new();
    note(&mut ids,47,Some(0));
    note(&mut ids,47,Some(1));
    note(&mut ids,47,Some(2));
    assert_eq!(ids[&47],None);
}

// Each ID maps to exactly one child index, or None for hard links. Don't
// publish partial results: a later batch could contain another link.
fn unique_ids(dir: &fs::File, children: &[Node], progress: &Progress)
    -> Option<HashMap<u64, Option<usize>>>
{
    let mut by_name: HashMap<_,_> = children.iter().enumerate()
        .map(|(i,n)| (n.name.as_os_str(),i)).collect();
    let mut ids = HashMap::with_capacity(children.len());
    let mut buffer = vec![0u64; 8192];
    while !progress.cancel.load(Ordering::Relaxed) {
        // SAFETY: 64 KiB of writable, 8-byte aligned storage. Successive
        // calls on this same handle advance the directory cursor.
        let ok = unsafe {
            GetFileInformationByHandleEx(dir.as_raw_handle(), FileIdBothDirectoryInfo,
                buffer.as_mut_ptr().cast(), size_of_val(buffer.as_slice()) as u32)
        };
        if ok == 0 {
            let code = std::io::Error::last_os_error().raw_os_error()? as u32;
            return matches!(code, ERROR_NO_MORE_FILES | ERROR_HANDLE_EOF).then_some(ids);
        }
        let mut row: &[u8] = bytemuck::cast_slice(&buffer);
        loop {
            // The final field is a variable-length, non-NUL-terminated UTF-16
            // name. Respect byte lengths, padding and record boundaries.
            let word = |at: usize| Some(u32::from_ne_bytes(row.get(at..at+4)?.try_into().ok()?));
            let next = word(offset_of!(Info, NextEntryOffset))? as usize;
            let attrs = word(offset_of!(Info, FileAttributes))?;
            let len = word(offset_of!(Info, FileNameLength))? as usize;
            let at = offset_of!(Info, FileName);
            let end = at.checked_add(len)?;
            if next != 0 && next < end { return None; }
            let raw = bytemuck::try_cast_slice::<u8,u16>(row.get(at..end)?).ok()?;
            let at = offset_of!(Info, FileId);
            let id = u64::from_ne_bytes(row.get(at..at+8)?.try_into().ok()?);
            if id != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                let name = OsString::from_wide(raw);
                let index = by_name.remove(name.as_os_str())
                    .filter(|&i| children[i].dir() == (attrs & FILE_ATTRIBUTE_DIRECTORY != 0));
                note(&mut ids,id,index);
            }
            if next == 0 { break; }
            row = row.get(next..)?;
        }
    }
    None
}
