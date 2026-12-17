//! Use a volume-local inode and device number as rename identity. Never treat
//! different directory entries referring to the same file as a unique rename.
use crate::scan::{digest, Node, Progress};
use std::{
    collections::HashMap, fs, os::unix::fs::MetadataExt, path::Path,
    sync::atomic::Ordering,
};

pub(crate) fn attach(root:&Path, children:&mut [Node], progress:&Progress) {
    for node in children.iter_mut() { node.sig=0; }
    let mut ids=HashMap::<u64,Option<usize>>::with_capacity(children.len());
    for (i,node) in children.iter().enumerate() {
        if progress.cancel.load(Ordering::Relaxed) {return}
        let Ok(meta)=fs::symlink_metadata(root.join(&node.name)) else {continue};
        if meta.ino()==0 || meta.is_dir()!=node.dir() ||
            (!meta.is_dir() && (!meta.is_file() || meta.nlink()!=1)) {continue}
        // Birth time, when available, also distinguishes re-used inodes.
        // ctime, mtime and size change on ordinary writes and renames.
        let id=digest(&(meta.dev(),meta.ino(),meta.created().ok()));
        ids.entry(id).and_modify(|slot|*slot=None).or_insert(Some(i));
    }
    for (id,slot) in ids {
        if let Some(i)=slot {children[i].sig=id;}
    }
}
