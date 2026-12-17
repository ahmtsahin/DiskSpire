//! Shared guard for per-user scheduler files. Refuse an unrelated file at a
//! well-known path, and never follow a symlink during a replacement.
use std::{
    env, ffi::CString, fs, io::{self, Read},
    os::unix::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}},
    path::{Path, PathBuf},
};

pub(super) fn home() -> io::Result<PathBuf> {
    env::var_os("HOME").map(PathBuf::from).filter(|p| super::valid_path(p))
        .ok_or_else(|| io::Error::other("HOME is unavailable"))
}

pub(super) fn volume(path: &Path) -> Option<libc::statfs> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::uninit();
    // SAFETY: the name remains NUL-terminated through the call. A successful
    // statfs fills the result for this target's native ABI.
    unsafe {
        if libc::statfs(c.as_ptr(), stat.as_mut_ptr()) != 0 { return None }
        Some(stat.assume_init())
    }
}

pub(super) fn conflict(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists,format!("{}: {}",tr!(BadPath),path.display()))
}

pub(super) fn owned(path: &Path, marker: &str) -> io::Result<Option<String>> {
    let m = match fs::symlink_metadata(path) {
        Err(e) if e.kind()==io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !m.is_file() || m.nlink()!=1 || m.uid()!=unsafe {libc::geteuid()} || m.len()>256*1024 {
        return Err(conflict(path))
    }
    let mut text = String::new();
    fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?
        .take(256*1024+1).read_to_string(&mut text)?;
    if !text.starts_with(marker) || text.len()>256*1024 {return Err(conflict(path))}
    Ok(Some(text))
}

pub(super) fn replace(dir:&Path, file:&str, marker:&str, content:Option<&str>) -> io::Result<()> {
    let path=dir.join(file);
    if fs::symlink_metadata(dir).is_ok_and(|m|!m.is_dir()) {return Err(conflict(dir))}
    let previous=owned(&path,marker)?;
    if previous.as_deref()==content {return Ok(())}
    if let Some(text)=content {
        super::write_atomic(dir,file,text)
    }else{
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduler_entry_rejects_foreign_and_linked_files() {
        let f=crate::schedule::tests::Fixture::new();
        let path=f.root.join("job");
        fs::write(&path,"foreign").unwrap();
        assert!(replace(&f.root,"job","owned\n",None).is_err());
        std::os::unix::fs::symlink(&path,f.root.join("link")).unwrap();
        assert!(replace(&f.root,"link","owned\n",Some("owned\n")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(),"foreign");
    }

    #[test]
    fn concurrent_worker_lock_releases_on_drop() {
        let f=crate::schedule::tests::Fixture::new();
        let file=crate::schedule::lock(&f.root,"test.lock").unwrap();
        assert!(crate::schedule::lock(&f.root,"test.lock").is_err());
        drop(file);
        assert!(crate::schedule::lock(&f.root,"test.lock").is_ok());
    }
}
