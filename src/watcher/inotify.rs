//! inotify watches directories non-recursively. Use the existing parallel walk
//! to subscribe before each listing, with a bound on kernel watch resources.
use std::{
    ffi::CString,
    os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::ffi::OsStrExt},
    path::Path,
    sync::atomic::{AtomicBool,AtomicUsize,Ordering::Relaxed},
    time::Duration,
};

const MAX_WATCHES:usize=4096;
const MASK:u32=libc::IN_ATTRIB|libc::IN_MODIFY|libc::IN_CLOSE_WRITE|
    libc::IN_CREATE|libc::IN_DELETE|libc::IN_MOVED_FROM|libc::IN_MOVED_TO|
    libc::IN_DELETE_SELF|libc::IN_MOVE_SELF|libc::IN_DONT_FOLLOW|libc::IN_ONLYDIR;

pub(super) struct Changes {
    fd:OwnedFd,
    count:AtomicUsize,
    incomplete:AtomicBool,
    mounted:bool,
}

impl Changes {
    pub(super) fn open(root:&Path)->Option<Self> {
        // SAFETY: this allocates a new file descriptor and takes no pointers.
        let raw=unsafe {libc::inotify_init1(libc::IN_CLOEXEC|libc::IN_NONBLOCK)};
        if raw<0 {return None}
        // SAFETY: raw is a newly-owned, valid descriptor. Closing it also
        // releases every directory watch when the next rescan begins.
        let fd=unsafe{OwnedFd::from_raw_fd(raw)};
        Some(Self {fd,count:AtomicUsize::new(0),incomplete:AtomicBool::new(false),
            mounted:root.starts_with("/mnt")||root.starts_with("/media")})
    }

    pub(super) fn watch(&self,path:&Path) {
        if self.incomplete.load(Relaxed) {return}
        if self.count.fetch_add(1,Relaxed)>=MAX_WATCHES {
            self.incomplete.store(true,Relaxed);
            return
        }
        let Ok(path)=CString::new(path.as_os_str().as_bytes()) else {
            self.incomplete.store(true,Relaxed);
            return
        };
        // SAFETY: fd is borrowed while the worker is live, and path is a
        // NUL-terminated string valid for this syscall. Links are rejected.
        let result=unsafe {libc::inotify_add_watch(self.fd.as_raw_fd(),path.as_ptr(),MASK)};
        if result<0 {self.incomplete.store(true,Relaxed)}
    }

    pub(super) fn dirty(&self)->bool {
        // Any event, queue overflow or error calls for reconciliation. No
        // decoding is necessary because the entire descriptor is replaced.
        let mut event=libc::pollfd{fd:self.fd.as_raw_fd(),events:libc::POLLIN,revents:0};
        // SAFETY: exactly one valid pollfd is provided for a nonblocking wait.
        unsafe {libc::poll(&mut event,1,0)!=0}
    }

    pub(super) fn reconcile(&self)->Duration {
        // Host-side writes on WSL's mounted Windows drives can be invisible
        // to inotify, even when the kernel accepted the watch.
        if self.mounted || self.incomplete.load(Relaxed) {Duration::from_secs(1)}
        else {Duration::from_secs(30)}
    }
}
