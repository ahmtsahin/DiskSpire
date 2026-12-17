//! A vnode subscription on Darwin needs a descriptor per watched object.
//! Bound that cost, prefer directories, and reconcile periodically when the
//! full tree cannot be covered. No read handles or background threads here.
use crate::scan::{Node, Tree};
use std::{
    ffi::CString, fs::File,
    os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::ffi::OsStrExt},
    path::Path,
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex},
    time::Duration,
};

const NOTES: u32=libc::NOTE_DELETE|libc::NOTE_WRITE|libc::NOTE_EXTEND|
    libc::NOTE_ATTRIB|libc::NOTE_LINK|libc::NOTE_RENAME|libc::NOTE_REVOKE;

pub(super) struct Changes {
    queue: OwnedFd,
    active: Mutex<Vec<File>>,
    limit: usize,
    limited: AtomicBool,
    changed: AtomicBool,
}

impl Changes {
    pub(super) fn open(_root:&Path)->Option<Self> {
        let mut budget=libc::rlimit{rlim_cur:0,rlim_max:0};
        // SAFETY: budget is writable and the resource selector is valid.
        if unsafe {libc::getrlimit(libc::RLIMIT_NOFILE,&mut budget)} != 0 {return None}
        let limit=(budget.rlim_cur/4).min(256) as usize;
        if limit==0 {return None}
        // SAFETY: kqueue creates a fresh descriptor; OwnedFd closes it,
        // including on failure to make it private to the process.
        let raw=unsafe {libc::kqueue()};
        if raw<0 {return None}
        let queue=unsafe {OwnedFd::from_raw_fd(raw)};
        if unsafe {libc::fcntl(raw,libc::F_SETFD,libc::FD_CLOEXEC)}<0 {return None}
        Some(Self {queue,active:Mutex::new(Vec::new()),limit,
            limited:AtomicBool::new(false),changed:AtomicBool::new(false)})
    }

    fn subscribe(&self, path:&Path, file:Option<&Node>)->Option<()> {
        let mut active=self.active.lock().ok()?;
        if active.len()>=self.limit {return None}
        let path=CString::new(path.as_os_str().as_bytes()).ok()?;
        let flags=libc::O_EVTONLY|libc::O_CLOEXEC|libc::O_NOFOLLOW|libc::O_NONBLOCK
            | if file.is_none() {libc::O_DIRECTORY}else{0};
        // SAFETY: the C string outlives open. O_EVTONLY subscribes to activity
        // without requesting file contents. A replaced link is never followed.
        let raw=unsafe {libc::open(path.as_ptr(),flags)};
        if raw<0 {return None}
        let handle=unsafe {File::from_raw_fd(raw)};
        let change=libc::kevent{
            ident:raw as libc::uintptr_t, filter:libc::EVFILT_VNODE,
            flags:libc::EV_ADD|libc::EV_CLEAR, fflags:NOTES, data:0,
            udata:std::ptr::null_mut(),
        };
        // SAFETY: no events are read during registration. Both queue and
        // watched descriptor stay open for the entire subscription.
        if unsafe {libc::kevent(self.queue.as_raw_fd(),&change,1,
            std::ptr::null_mut(),0,std::ptr::null())}<0 {return None}
        if let Some(n)=file {
            // Detect a write that landed between the walk and registration.
            let m=handle.metadata().ok()?;
            if !m.is_file() || m.len()!=n.bytes {self.changed.store(true,Relaxed);}
        }
        active.push(handle);
        Some(())
    }

    pub(super) fn watch(&self,path:&Path) {
        if !self.limited.load(Relaxed) && self.subscribe(path,None).is_none() {
            self.limited.store(true,Relaxed);
        }
    }

    pub(super) fn watch_files(&self, tree:&Tree) {
        // A directory notification alone cannot reliably observe appends to
        // an existing file. Subscribe to individual files in smaller trees.
        if tree.nodes.len()>self.limit {self.limited.store(true,Relaxed);}
        if self.limited.load(Relaxed) {return}
        for (i,n) in tree.nodes.iter().enumerate().skip(1) {
            if !n.dir() && self.subscribe(&tree.path(i as u32),Some(n)).is_none() {
                self.limited.store(true,Relaxed);
                break;
            }
        }
    }

    pub(super) fn dirty(&self)->bool {
        if self.changed.load(Relaxed) {return true}
        let mut event=std::mem::MaybeUninit::<libc::kevent>::uninit();
        let timeout=libc::timespec{tv_sec:0,tv_nsec:0};
        // SAFETY: space for one event; only the return code is used. Treat an
        // error in exactly the same way as a signal to rescan the directory.
        unsafe {libc::kevent(self.queue.as_raw_fd(),std::ptr::null(),0,
            event.as_mut_ptr(),1,&timeout)!=0}
    }

    pub(super) fn reconcile(&self)->Duration {
        if self.limited.load(Relaxed) {Duration::from_secs(1)}
        else {Duration::from_secs(30)}
    }
}
