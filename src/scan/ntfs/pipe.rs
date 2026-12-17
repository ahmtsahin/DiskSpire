//! Windows only. Call receive on the scan worker, never on the UI thread.
//! The elevated process gets a drive letter and a one-shot destination only.
use crate::scan::Progress;
use std::{
    ffi::{OsStr, OsString},
    io::{self, BufReader, BufWriter, Error, ErrorKind, Read, Write},
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStringExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    ptr::{null, null_mut},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED,
        GENERIC_WRITE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::{AddAccessAllowedAce, EqualSid, GetTokenInformation, InitializeAcl,
        InitializeSecurityDescriptor, SetSecurityDescriptorDacl, TokenElevation, TokenUser,
        ACL_REVISION, PSID, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, TOKEN_ELEVATION,
        TOKEN_QUERY, TOKEN_USER, Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG}},
    Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_ALL_ACCESS,
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES,
        OPEN_EXISTING, PIPE_ACCESS_INBOUND, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
            GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS},
        Threading::{CreateEventW, GetCurrentProcess, GetExitCodeProcess, GetProcessId, OpenProcess,
            OpenProcessToken, QueryFullProcessImageNameW, ResetEvent, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE},
    },
    UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW, SEE_MASK_FLAG_NO_UI,
        SEE_MASK_NOCLOSEPROCESS, SEE_MASK_NOASYNC},
};

const BLOCK: usize = 256 * 1024;
/// How long one transfer may stay silent. The helper sends a heartbeat for
/// every block that it reads, so this is no limit on the scan as a whole.
const LIMIT: Duration = Duration::from_secs(300);

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(Error::last_os_error()) } else { Ok(()) }
}

// Only fresh non-inheritable handles returned by the Win32 calls below.
unsafe fn own(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE { return Err(Error::last_os_error()) }
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

fn name(drive: u8, pid: u32, nonce: &str) -> io::Result<Vec<u16>> {
    if !drive.is_ascii_uppercase() || pid == 0 || nonce.len() != 32 ||
        !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into())
    }
    Ok(crate::shell::wide(OsStr::new(&format!(r"\\.\pipe\DiskSpire-NTFS-{}-{pid}-{nonce}",drive as char))))
}

// TokenUser returns a pointer into its own buffer. Keep that buffer aligned
// and at a stable address, with room for TOKEN_USER and SECURITY_MAX_SID_SIZE.
struct User(Box<[u64; 16]>);
impl User {
    fn query(process: HANDLE, require_admin: bool) -> io::Result<Self> {
        let mut data = Box::new([0u64; 16]);
        let (mut h, mut len) = (null_mut(), 0);
        // SAFETY: token and output buffers stay live until each query returns.
        unsafe {
            check(OpenProcessToken(process, TOKEN_QUERY, &mut h))?;
            let _token = own(h)?;
            if require_admin {
                let mut e: TOKEN_ELEVATION = zeroed();
                check(GetTokenInformation(h, TokenElevation, (&mut e as *mut TOKEN_ELEVATION).cast(),
                    size_of::<TOKEN_ELEVATION>() as u32, &mut len))?;
                if e.TokenIsElevated == 0 { return Err(ErrorKind::PermissionDenied.into()) }
            }
            check(GetTokenInformation(h, TokenUser, data.as_mut_ptr().cast(), 128, &mut len))?;
        }
        Ok(Self(data))
    }
    fn sid(&self) -> PSID {
        // SAFETY: only constructed by a successful TokenUser query above.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

fn server(path: &[u16]) -> io::Result<OwnedHandle> {
    let mut acl = [0u64; 16];
    let acl = acl.as_mut_ptr().cast();
    // SAFETY: aligned, local ACL and descriptor live through CreateNamedPipe.
    // Exactly one allow ACE, for this user. No default Everyone read access.
    unsafe {
        let user = User::query(GetCurrentProcess(), false)?;
        let mut sd: SECURITY_DESCRIPTOR = zeroed();
        let ptr = (&mut sd as *mut SECURITY_DESCRIPTOR).cast();
        check(InitializeAcl(acl, 128, ACL_REVISION))?;
        check(AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, user.sid()))?;
        check(InitializeSecurityDescriptor(ptr, 1))?;
        check(SetSecurityDescriptorDacl(ptr, 1, acl, 0))?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: ptr, bInheritHandle: 0 };
        own(CreateNamedPipeW(path.as_ptr(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE |
            FILE_FLAG_OVERLAPPED, PIPE_REJECT_REMOTE_CLIENTS, 1, 0, BLOCK as u32, 0, &sa))
    }
}

fn image(process: HANDLE) -> io::Result<OsString> {
    let mut buf = vec![0u16; 32768];
    let mut n = buf.len() as u32;
    // SAFETY: n is the buffer capacity in WCHARs, updated on success.
    unsafe { check(QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n))? }
    Ok(OsString::from_wide(&buf[..n as usize]))
}

fn launch(drive: u8, nonce: &str) -> io::Result<OwnedHandle> {
    use crate::shell::{Com, wide};
    let _com = Com::init();
    let exe = std::env::current_exe()?;
    let file = wide(exe.as_os_str());
    let dir = wide(exe.parent().ok_or(ErrorKind::InvalidInput)?.as_os_str());
    let args = wide(OsStr::new(&format!("--ntfs-helper {} {} {nonce}", drive as char, std::process::id())));
    let verb = wide(OsStr::new("runas"));
    // SAFETY: all four strings remain NUL-terminated through the call.
    unsafe {
        let mut s: SHELLEXECUTEINFOW = zeroed();
        s.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        s.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        s.lpVerb = verb.as_ptr();
        s.lpFile = file.as_ptr();
        s.lpDirectory = dir.as_ptr();
        s.lpParameters = args.as_ptr();
        s.nShow = 0;
        check(ShellExecuteExW(&mut s))?;
        own(s.hProcess)
    }
}

// One outstanding operation at a time. Both ends are cancellable, including
// a writer stuck on a full pipe. No polling sleeps between successful blocks.
struct Channel<'a> {
    pipe: OwnedHandle,
    event: OwnedHandle,
    progress: Option<&'a Progress>,
    limit: Duration,
}
impl<'a> Channel<'a> {
    fn new(pipe: OwnedHandle, progress: Option<&'a Progress>) -> io::Result<Self> {
        // SAFETY: private, unnamed manual reset event, owned by this channel.
        let event = unsafe { own(CreateEventW(null(), 1, 0, null()))? };
        Ok(Self { pipe, event, progress, limit: LIMIT })
    }

    fn active(&self, since: Instant) -> io::Result<()> {
        if self.progress.is_some_and(|p| p.cancel.load(Ordering::Relaxed)) {
            // Interrupted would be silently retried by read_exact.
            return Err(ErrorKind::ConnectionAborted.into())
        }
        if since.elapsed() >= self.limit { return Err(ErrorKind::TimedOut.into()) }
        Ok(())
    }

    fn run(&mut self, peer: Option<&OwnedHandle>,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> io::Result<usize> {
        let since = Instant::now();
        self.active(since)?;
        let (h, event) = (self.pipe.as_raw_handle(), self.event.as_raw_handle());
        // SAFETY: keep the OVERLAPPED, event and caller's slice alive until
        // completion. Even on cancellation, drain the pending request first.
        unsafe {
            check(ResetEvent(event))?;
            let mut ov: OVERLAPPED = zeroed();
            ov.hEvent = event;
            let ptr = &raw mut ov;
            let mut n = 0;
            if start(h, ptr) == 0 {
                let err = Error::last_os_error();
                match err.raw_os_error().map(|n| n as u32) {
                    Some(ERROR_PIPE_CONNECTED) if peer.is_some() => return Ok(0),
                    Some(ERROR_IO_PENDING) => {}
                    _ => return Err(err),
                }
                let err = loop {
                    match WaitForSingleObject(event, 50) {
                        WAIT_OBJECT_0 => break None,
                        WAIT_TIMEOUT => {}
                        _ => break Some(Error::last_os_error()),
                    }
                    if let Err(e) = self.active(since) { break Some(e) }
                    if peer.is_some_and(|p| WaitForSingleObject(p.as_raw_handle(),0) != WAIT_TIMEOUT) {
                        break Some(ErrorKind::BrokenPipe.into())
                    }
                };
                if let Some(e) = err {
                    CancelIoEx(h, ptr);
                    GetOverlappedResult(h, ptr, &mut n, 1);
                    return Err(e)
                }
            }
            check(GetOverlappedResult(h, ptr, &mut n, 1))?;
            Ok(n as usize)
        }
    }

    fn connect(&mut self, child: &OwnedHandle) -> io::Result<()> {
        let mut writer = 0;
        // SAFETY: the retained process handle pins the expected PID.
        unsafe {
            self.run(Some(child), |h, op| ConnectNamedPipe(h, op))?;
            check(GetNamedPipeClientProcessId(self.pipe.as_raw_handle(), &mut writer))?;
            if writer == 0 || writer != GetProcessId(child.as_raw_handle()) {
                return Err(ErrorKind::PermissionDenied.into())
            }
        }
        Ok(())
    }
}
impl Read for Channel<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0) }
        let len = buf.len().min(BLOCK) as u32;
        // SAFETY: run drains the operation before returning this mutable borrow.
        match self.run(None, |h, op| unsafe { ReadFile(h, buf.as_mut_ptr(), len, null_mut(), op) }) {
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => Ok(0),
            r => r,
        }
    }
}
impl Write for Channel<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0) }
        let len = buf.len().min(BLOCK) as u32;
        // SAFETY: run drains the operation before returning this shared borrow.
        self.run(None, |h, op| unsafe { WriteFile(h, buf.as_ptr(), len, null_mut(), op) })
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

fn nonce() -> io::Result<String> {
    let mut random = [0u8; 16];
    // SAFETY: 16 writable bytes, system RNG, no provider handle.
    if unsafe { BCryptGenRandom(null_mut(), random.as_mut_ptr(), 16, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        return Err(Error::other("NTFS pipe nonce unavailable"))
    }
    Ok(format!("{:032x}", u128::from_le_bytes(random)))
}

pub(super) fn receive<T>(drive: u8, progress: &Progress,
    read: impl FnOnce(&mut dyn Read) -> io::Result<T>) -> io::Result<T> {
    let nonce = nonce()?;
    let path = name(drive, std::process::id(), &nonce)?;
    let pipe = server(&path)?;
    if progress.cancel.load(Ordering::Relaxed) { return Err(ErrorKind::ConnectionAborted.into()) }
    let child = launch(drive, &nonce)?;
    let mut pipe = Channel::new(pipe, Some(progress))?;
    pipe.connect(&child)?;
    let mut input = BufReader::with_capacity(BLOCK, &mut pipe);
    let result = read(&mut input)?;
    if input.read(&mut [0])? != 0 { return Err(ErrorKind::InvalidData.into()) }
    let since = Instant::now();
    loop {
        pipe.active(since)?;
        // SAFETY: child is retained through the wait and exit-code query.
        unsafe {
            match WaitForSingleObject(child.as_raw_handle(), 50) {
                WAIT_TIMEOUT => continue,
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(GetExitCodeProcess(child.as_raw_handle(), &mut code))?;
                    if code != 0 { return Err(Error::other(format!("NTFS helper exited with {code}"))) }
                    return Ok(result)
                }
                _ => return Err(Error::last_os_error()),
            }
        }
    }
}

fn client(path: &[u16], pid: u32) -> io::Result<OwnedHandle> {
    // SAFETY: only a local pipe name built from validated fields. Explicit
    // anonymous SQOS forbids impersonation of the elevated client.
    unsafe {
        let pipe = own(CreateFileW(path.as_ptr(), GENERIC_WRITE | FILE_READ_ATTRIBUTES, 0, null(),
            OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS, null_mut()))?;
        let mut listener = 0;
        check(GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut listener))?;
        if listener != pid { return Err(ErrorKind::PermissionDenied.into()) }
        Ok(pipe)
    }
}

pub(super) fn send(drive: u8, pid: u32, nonce: &str,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    let path = name(drive, pid, nonce)?;
    if pid == std::process::id() { return Err(ErrorKind::InvalidInput.into()) }
    // SAFETY: pin parent identity before connecting, require same image and
    // account, reject over-the-shoulder elevation using someone else's login.
    let parent = unsafe { own(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid))? };
    let p = parent.as_raw_handle();
    unsafe {
        let me = GetCurrentProcess();
        let elevated = User::query(me, true)?;
        let caller = User::query(p, false)?;
        if EqualSid(elevated.sid(), caller.sid()) == 0 || image(me)? != image(p)? {
            return Err(ErrorKind::PermissionDenied.into())
        }
    }
    let pipe = client(&path, pid)?;
    if unsafe { WaitForSingleObject(p, 0) } != WAIT_TIMEOUT { return Err(ErrorKind::BrokenPipe.into()) }
    let mut output = BufWriter::with_capacity(BLOCK, Channel::new(pipe, None)?);
    let status = write(&mut output).and_then(|_| output.flush());
    // On failure do not retry an unsent tail from BufWriter::drop.
    drop(output.into_parts());
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_noncanonical_arguments_before_launch_or_io() {
        let n = "00000000000000000000000000000000";
        for (drive, pid, nonce) in [(b'c', 1, n), (b'/', 1, n), (b'C', 0, n),
            (b'C', 1, &n[1..]), (b'C', 1, "0123456789abcdef0123456789abcde\\")] {
            assert_eq!(name(drive, pid, nonce).unwrap_err().kind(), ErrorKind::InvalidInput);
        }
        assert!(send(b'C', std::process::id(), n, |_| panic!()).is_err());
    }

    // Both endpoints belong to this test process. No launcher or volume I/O.
    fn loopback(progress: &Progress) -> (Channel<'_>, Channel<'static>) {
        let pid = std::process::id();
        let path = name(b'C', pid, &nonce().unwrap()).unwrap();
        let mut reader = Channel::new(server(&path).unwrap(), Some(progress)).unwrap();
        let writer = client(&path, pid).unwrap();
        // SAFETY: obtain a real, owned process handle to this test process.
        let me = unsafe { own(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid)) }.unwrap();
        reader.connect(&me).unwrap();
        (reader, Channel::new(writer, None).unwrap())
    }

    #[test]
    fn local_multi_block_transfer_and_cancellation_without_elevation() {
        let progress = Progress::default();
        let (mut reader, mut writer) = loopback(&progress);
        let size = 5 * BLOCK + 17;
        let thread = std::thread::spawn(move || {
            writer.write_all(&vec![0xa7; size]).unwrap();
        });
        let mut data = Vec::new();
        reader.read_to_end(&mut data).unwrap();
        thread.join().unwrap();
        assert_eq!(data.len(), size);
        assert!(data.iter().all(|&b| b == 0xa7));
        progress.cancel.store(true, Ordering::Relaxed);
        assert_eq!(reader.read(&mut [0]).unwrap_err().kind(), ErrorKind::ConnectionAborted);
    }

    #[test]
    fn cancellation_drains_an_outstanding_read_before_channel_reuse() {
        use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
        let progress = Progress::default();
        let (mut reader, mut writer) = loopback(&progress);
        let mut byte = [0u8; 1];
        let mut pending = false;
        // Bound this test even if cancellation handling regresses.
        reader.limit = Duration::from_secs(3);
        // The connected writer stays silent. Cancel only once Windows has
        // accepted the operation, without racing a sleep against a worker.
        let result = reader.run(None, |h, op| unsafe {
            // SAFETY: byte remains allocated and untouched until run drains
            // the request. No assertions or other unwinding while it is live.
            let ok = ReadFile(h, byte.as_mut_ptr(), 1, null_mut(), op);
            let code = GetLastError();
            pending = ok == 0 && code == ERROR_IO_PENDING;
            progress.cancel.store(true, Ordering::Relaxed);
            SetLastError(code);
            ok
        });
        assert!(pending);
        assert_eq!(result.unwrap_err().kind(), ErrorKind::ConnectionAborted);
        // SAFETY: this is the same live manual-reset event used by the read.
        assert_eq!(unsafe { WaitForSingleObject(reader.event.as_raw_handle(), 0) }, WAIT_OBJECT_0);
        progress.cancel.store(false, Ordering::Relaxed);
        writer.write_all(&[0x5a]).unwrap();
        drop(writer);
        reader.read_exact(&mut byte).unwrap();
        assert_eq!(byte, [0x5a]);
    }

    #[test]
    fn only_silence_counts_towards_the_limit_and_not_the_whole_scan() {
        let progress = Progress::default();
        let (mut reader, mut writer) = loopback(&progress);
        reader.limit = Duration::from_millis(150);
        writer.write_all(&[1, 2, 3, 4]).unwrap();
        let mut data = [0u8; 4];
        reader.read_exact(&mut data).unwrap();
        // A slow folder scan finishes long after the index has arrived.
        std::thread::sleep(reader.limit * 2);
        writer.write_all(&[5]).unwrap();
        reader.read_exact(&mut data[..1]).unwrap();
        assert_eq!(data, [5, 2, 3, 4]);
        assert_eq!(reader.read(&mut [0]).unwrap_err().kind(), ErrorKind::TimedOut);
        drop(writer);
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn early_writer_exit_cannot_complete_a_partial_index_record() {
        let progress = Progress::default();
        let (reader, mut writer) = loopback(&progress);
        // Deliver one full record and all but the last byte of the next.
        writer.write_all(&[0xb3; 63]).unwrap();
        drop(writer);
        let mut input = BufReader::with_capacity(BLOCK, reader);
        let mut record = [0u8; 32];
        input.read_exact(&mut record).unwrap();
        assert_eq!(record, [0xb3; 32]);
        assert_eq!(input.read_exact(&mut record).unwrap_err().kind(), ErrorKind::UnexpectedEof);
        assert_eq!(input.read(&mut record).unwrap(), 0);
    }
}
