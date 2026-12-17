//! Interactive scan selection. Live monitoring, scheduled summaries and
//! cleanup verification keep their dedicated scan paths.
use crate::scan::{self, Method, Progress, Tree};
use std::{
    path::Path,
    sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}},
    time::Instant,
};

#[cfg(windows)]
const PREF: &str = "scan-method-v1.txt";

#[cfg(windows)]
fn preference(dir: &Path) -> bool {
    use std::{fs, io::Read};
    let path = dir.join(PREF);
    let valid = |m:fs::Metadata| !scan::is_link(&m);
    if !fs::symlink_metadata(dir).is_ok_and(valid)
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len()<=16 && valid(m)) {
        return false;
    }
    let mut bytes=Vec::new();
    fs::File::open(path).and_then(|f| f.take(17).read_to_end(&mut bytes)).is_ok()
        && bytes == b"standard\n"
}

#[cfg(windows)]
pub fn force_standard() -> bool {
    crate::history::base().as_deref().and_then(Path::parent).is_some_and(preference)
}

#[cfg(windows)]
pub fn store_standard(on: bool) -> std::io::Result<()> {
    let dir = crate::history::base().and_then(|p| p.parent().map(Path::to_owned))
        .filter(|p| p.is_absolute()).ok_or(std::io::ErrorKind::NotFound)?;
    write_preference(&dir,on)
}

#[cfg(windows)]
fn write_preference(dir: &Path, on: bool) -> std::io::Result<()> {
    crate::schedule::write_atomic(dir, PREF, if on { "standard\n" } else { "auto\n" })
}

pub fn default_method() -> Method {
    #[cfg(windows)]
    if !force_standard() { return Method::Automatic }
    Method::Standard
}

/// This clock is shared by the scanner and the UI. Do not count time spent
/// waiting at the UAC prompt or saving history, or depend on the render FPS.
#[derive(Default)]
pub struct Clock {
    requested: Method,
    started: OnceLock<Instant>,
    finished: OnceLock<f32>,
    fallback: AtomicBool,
}

impl Clock {
    pub fn new(path: &Path, requested: Method) -> Self {
        let requested = match requested {
            Method::Automatic if !cfg!(windows) || path.parent().is_some() => Method::Standard,
            method => method,
        };
        Self {requested, ..Self::default()}
    }

    pub fn waiting(&self) -> bool {
        self.requested == Method::Mft && self.started.get().is_none()
    }
    pub fn method(&self) -> Method {
        if self.fallback() { Method::Standard } else { self.requested }
    }
    pub fn seconds(&self) -> f32 {
        self.finished.get().copied().unwrap_or_else(||
            self.started.get().map_or(0.,|t| t.elapsed().as_secs_f32()))
    }
    pub fn fallback(&self) -> bool { self.fallback.load(Relaxed) }

    pub fn scan(&self,path:&Path,p:Arc<Progress>,threads:usize) -> Result<Tree,String> {
        if p.cancel.load(Relaxed) {return Err(tr!(ScanStopped).into())}
        let mut tree = match self.requested {
            Method::Mft => {
                #[cfg(windows)]
                { scan::ntfs::scan(path,p.clone(),threads,&self.started)? }
                #[cfg(not(windows))]
                return Err(tr!(NtfsUnavailable).into());
            }
            method => {
                self.started.get_or_init(Instant::now);
                self.ordinary(path,&p,threads,method)?
            }
        };
        if p.cancel.load(Relaxed){return Err(tr!(ScanStopped).into())}
        tree.elapsed = self.seconds();
        let _ = self.finished.set(tree.elapsed);
        Ok(tree)
    }

    fn ordinary(&self,path:&Path,p:&Arc<Progress>,threads:usize,method:Method) -> Result<Tree,String> {
        #[cfg(windows)]
        if method==Method::Automatic {
            match scan::directory::scan(path,p.clone(),threads) {
                Ok(tree)=>return Ok(tree),
                Err(_) if p.cancel.load(Relaxed)=>return Err(tr!(ScanStopped).into()),
                Err(_)=> {
                    self.fallback.store(true,Relaxed);
                    for v in [&p.dirs,&p.bytes,&p.files,&p.skipped] { v.store(0,Relaxed); }
                }
            }
        }
        #[cfg(not(windows))]
        let _=method;
        scan::scan_with(path,p.clone(),threads)
    }
}

pub fn run(root:&Path, p:Arc<Progress>, threads:usize, method:Method)->Result<Tree,String>{
    Clock::new(root,method).scan(root,p,threads)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_folder_uses_standard_worker_and_freezes_the_clock() {
        let root=crate::tests::fixture("scan-choice");
        std::fs::write(root.join("example"),b"1234").unwrap();
        let clock=Clock::new(&root, Method::Automatic);
        assert_eq!(clock.method(),Method::Standard);
        let tree=clock.scan(&root,Arc::default(),1).unwrap();
        assert_eq!((tree.at(0).bytes,tree.method),(4,Method::Standard));
        assert_eq!(clock.seconds(),tree.elapsed);
        assert!(!clock.waiting() && !clock.fallback());
        let p=Arc::new(Progress::default());
        p.cancel.store(true,Relaxed);
        assert!(run(&root,p,1,Method::Automatic).is_err());
        let mft=Clock::new(&root,Method::Mft);
        assert!(mft.waiting());
        assert_eq!(mft.seconds(),0.);
        // Never launch the helper for a subdirectory.
        assert!(mft.scan(&root,Arc::default(),1).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn automatic_default_and_persistent_explicit_override() {
        let dir=crate::tests::fixture("scan-preference");
        assert!(!preference(&dir));
        write_preference(&dir,true).unwrap();
        assert!(preference(&dir));
        write_preference(&dir,false).unwrap();
        assert!(!preference(&dir));
        std::fs::write(dir.join(PREF),b"mft\n").unwrap();
        assert!(!preference(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
