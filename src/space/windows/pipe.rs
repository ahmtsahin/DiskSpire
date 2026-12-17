//! Windows does not redirect an elevated ShellExecute process's stdout to
//! an ordinary caller. A local, single-use, receive-only pipe carries the
//! answer. The helper accepts no input from DiskSpire after launch.
use super::{Counters,Drive,Issue,LIMIT,powershell,query,system_dir};
use crate::shell::{Com,wide};
use std::{
    ffi::OsStr,os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle},
    ptr::{null,null_mut},time::Instant,
};
use windows_sys::Win32::{
    Foundation::{GetLastError,INVALID_HANDLE_VALUE,ERROR_CANCELLED,ERROR_PIPE_CONNECTED,
        ERROR_PIPE_LISTENING,ERROR_BROKEN_PIPE,WAIT_OBJECT_0,WAIT_TIMEOUT},
    Security::Cryptography::{BCryptGenRandom,BCRYPT_USE_SYSTEM_PREFERRED_RNG},
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE,PIPE_ACCESS_INBOUND,ReadFile},
    System::{Pipes::{ConnectNamedPipe,CreateNamedPipeW,GetNamedPipeClientProcessId,
        PeekNamedPipe,PIPE_NOWAIT,PIPE_REJECT_REMOTE_CLIENTS},Threading::{GetProcessId,WaitForSingleObject}},
    UI::Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_FLAG_NO_UI,SEE_MASK_NOCLOSEPROCESS,SEE_MASK_NOASYNC},
};

struct Channel{
    name:String,
    pipe:OwnedHandle,
}
impl Channel{
    fn new()->Result<Self,Issue>{
        let mut bytes=[0u8;16];
        // SAFETY: the provider fills exactly 16 bytes of local storage.
        if unsafe{BCryptGenRandom(null_mut(),bytes.as_mut_ptr(),16,BCRYPT_USE_SYSTEM_PREFERRED_RNG)}!=0{
            return Err(Issue::Launch)
        }
        let name=format!("DiskSpire-{:032x}",u128::from_le_bytes(bytes));
        let path=wide(OsStr::new(&format!(r"\\.\pipe\{name}")));
        // SAFETY: local-only single-instance pipe with the account's default
        // access descriptor. The handle is owned exclusively by this worker.
        let raw=unsafe{CreateNamedPipeW(path.as_ptr(),PIPE_ACCESS_INBOUND|FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_NOWAIT|PIPE_REJECT_REMOTE_CLIENTS,1,0,512,2000,null())};
        if raw==INVALID_HANDLE_VALUE{return Err(Issue::Launch)}
        let pipe=unsafe{OwnedHandle::from_raw_handle(raw)};
        // NOWAIT first enters the listening state. No blocking connect or
        // overlapped storage survives this call.
        if unsafe{ConnectNamedPipe(raw,null_mut())}==0 &&
            !matches!(unsafe{GetLastError()},ERROR_PIPE_LISTENING|ERROR_PIPE_CONNECTED){
            return Err(Issue::Launch)
        }
        Ok(Self{name,pipe})
    }
    fn receive(&self,child:&OwnedHandle)->Result<Counters,Issue>{
        let started=Instant::now();
        let process=child.as_raw_handle();
        let server=self.pipe.as_raw_handle();
        // SAFETY: the owned process and pipe stay live throughout the loop.
        let pid=unsafe{GetProcessId(process)};
        if pid==0{return Err(Issue::Launch)}
        let mut answer=None;
        while started.elapsed()<LIMIT{
            if answer.is_none(){
                let mut available=0;
                let ok=unsafe{PeekNamedPipe(server,null_mut(),0,null_mut(),&mut available,null_mut())};
                if ok!=0 && available>0 {
                    let mut writer=0;
                    if unsafe{GetNamedPipeClientProcessId(server,&mut writer)}==0||writer!=pid{
                        return Err(Issue::Denied)
                    }
                    // One small ASCII message ending in LF, sent in a single
                    // write. No paths, JSON, files or executable text are read.
                    let mut bytes=[0u8;128];
                    if available>bytes.len()as u32{return Err(Issue::Incomplete)}
                    let mut n=0;
                    if unsafe{ReadFile(server,bytes.as_mut_ptr(),available,&mut n,null_mut())}==0 ||
                        n!=available || bytes[n as usize-1]!=b'\n'{return Err(Issue::Incomplete)}
                    answer=Some(Counters::parse(&bytes[..n as usize])?);
                }else if ok==0 && unsafe{GetLastError()}==ERROR_BROKEN_PIPE{
                    return Err(Issue::Incomplete)
                }
            }
            match unsafe{WaitForSingleObject(process,35)}{
                WAIT_OBJECT_0=>return answer.ok_or(Issue::Failed),
                WAIT_TIMEOUT=>{},
                _=>return Err(Issue::Failed),
            }
        }
        Err(Issue::Timeout)
    }
}

// Anonymous identification prevents the unelevated listener impersonating the
// elevated writer. WaitForPipeDrain keeps the writer alive for PID validation.
// Disconnecting the listener also unblocks the writer on a failed read.
const SEND:&str=r#"
$client=[System.IO.Pipes.NamedPipeClientStream]::new(
    '.', '@CHANNEL@', [System.IO.Pipes.PipeDirection]::Out,
    [System.IO.Pipes.PipeOptions]::None, [System.Security.Principal.TokenImpersonationLevel]::Anonymous)
try {
    $client.Connect(2000)
    $data=[Text.Encoding]::ASCII.GetBytes($result+[char]10)
    $client.Write($data,0,$data.Length)
    $client.WaitForPipeDrain()
} finally { $client.Dispose() }
"#;

fn launch_error(code:u32)->Issue{
    match code{
        ERROR_CANCELLED=>Issue::Canceled,
        5=>Issue::Denied,
        2|3=>Issue::MissingTool,
        _=>Issue::Launch,
    }
}
enum Mode{
    Admin,
    #[cfg(test)] Unelevated,
}
fn run(d:&Drive,owner:isize,mode:Mode)->Result<Counters,Issue>{
    let _com=Com::init();
    let exe=powershell()?;
    let directory=wide(system_dir()?.as_os_str());
    let file=wide(exe.as_os_str());
    let channel=Channel::new()?;
    let verb=match mode{
        Mode::Admin=>wide(OsStr::new("runas")),
        #[cfg(test)] Mode::Unelevated=>wide(OsStr::new("open")),
    };
    let code=query(d)?+&SEND.replace("@CHANNEL@",&channel.name);
    if code.contains(['"','\0']){return Err(Issue::Launch)}
    let args=wide(OsStr::new(&format!("-NoProfile -NonInteractive -NoLogo -Command \"{code}\"")));
    // SAFETY: every string is NUL-terminated and lives through ShellExecuteExW.
    // The executable and working directory are absolute OS paths. Only a
    // validated volume GUID, boolean and local random pipe name vary.
    let mut launch=unsafe{std::mem::zeroed::<SHELLEXECUTEINFOW>()};
    launch.cbSize=std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    launch.fMask=SEE_MASK_NOCLOSEPROCESS|SEE_MASK_NOASYNC|SEE_MASK_FLAG_NO_UI;
    launch.hwnd=owner as _;
    launch.lpVerb=verb.as_ptr();
    launch.lpFile=file.as_ptr();
    launch.lpDirectory=directory.as_ptr();
    launch.lpParameters=args.as_ptr();
    launch.nShow=0;
    if unsafe{ShellExecuteExW(&mut launch)}==0{return Err(launch_error(unsafe{GetLastError()}))}
    if launch.hProcess.is_null(){return Err(Issue::Launch)}
    let process=unsafe{OwnedHandle::from_raw_handle(launch.hProcess)};
    // A user may take time at the UAC prompt. Start the deadline only after
    // Windows returns a process. All handles are released on every outcome.
    channel.receive(&process)
}
pub(super) fn measure(d:&Drive,owner:isize)->Result<Counters,Issue>{
    run(d,owner,Mode::Admin)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn cancellation_and_missing_tool_are_distinct(){
        assert_eq!(launch_error(1223),Issue::Canceled);
        assert_eq!(launch_error(5),Issue::Denied);
        assert_eq!(launch_error(2),Issue::MissingTool);
        assert!(!SEND.contains('"'));
    }
    #[test]
    fn ordinary_transport_smoke_test_if_requested(){
        // This test must never invoke runas, even on a developer workstation.
        if std::env::var_os("DISKSPIRE_TEST_LOCAL_PIPE").is_none(){return}
        let drive=Drive::read(b'C').unwrap();
        let result=run(&drive,0,Mode::Unelevated).expect("local one-shot result");
        assert_ne!(result.storage,Err(Issue::MissingTool));
    }
}
