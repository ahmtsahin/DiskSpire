//! Opt-in desktop alerts, after recording a manual or scheduled measurement.
//! A missing notification service is never a scan error.
use std::{path::Path, thread, time::{Duration, Instant}};

const DISPLAY_TIME: Duration = Duration::from_secs(5);

fn short_name(root:&Path)->String {
    let Some(name)=root.file_name().and_then(|s|s.to_str()) else{return tr!(Folder).into()};
    // Keep multi-line names and bidi controls from rearranging the message.
    // Use a generic label for a root, an invalid name or a path-like component.
    if name.trim().is_empty() || name.chars().any(|c|c.is_control()||
        matches!(c,'/'|'\\'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
        return tr!(Folder).into()
    }
    let mut chars=name.chars();
    let mut label:String=chars.by_ref().take(48).collect();
    if chars.next().is_some(){label.push('…');}
    label
}

pub(crate) fn growth(root:&Path,bytes:u64) {
    let title=format!("DiskSpire · {}",tr!(AlertsTitle));
    let body=msg!(AlertBody,short_name(root),crate::scan::size(bytes));
    show(&title,&body);
}

#[cfg(windows)]
fn wide<const N:usize>(s:&str)->[u16;N] {
    let mut out=[0;N];
    let mut next=0;
    for ch in s.chars(){
        let end=next+ch.len_utf16();
        if end>=N{break}
        ch.encode_utf16(&mut out[next..end]);
        next=end;
    }
    out
}

#[cfg(windows)]
fn show(title:&str,body:&str){
    use std::{mem::{size_of,zeroed},ptr::{null,null_mut}};
    use windows_sys::Win32::UI::{
        Shell::{Shell_NotifyIconW,NOTIFYICONDATAW,NIF_ICON,NIF_INFO,NIF_REALTIME,NIF_TIP,
            NIIF_INFO,NIM_ADD,NIM_DELETE,NIM_MODIFY},
        WindowsAndMessaging::{CreateWindowExW,DestroyWindow,DispatchMessageW,HWND_MESSAGE,
            IDI_INFORMATION,LoadIconW,MSG,PeekMessageW,PM_REMOVE},
    };
    // SAFETY: STATIC is a predefined class. This thread owns the hidden
    // message-only window. All strings live in the notification structure,
    // and the standard information icon is shared and must not be destroyed.
    unsafe{
        let icon=LoadIconW(null_mut(),IDI_INFORMATION);
        if icon.is_null(){return}
        let hwnd=CreateWindowExW(0,wide::<7>("STATIC").as_ptr(),null(),0,0,0,0,0,
            HWND_MESSAGE,null_mut(),null_mut(),null());
        if hwnd.is_null(){return}
        let mut data:NOTIFYICONDATAW=zeroed();
        data.cbSize=size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd=hwnd;
        data.uID=1;
        data.hIcon=icon;
        data.uFlags=NIF_ICON|NIF_TIP;
        data.szTip=wide("DiskSpire");
        if Shell_NotifyIconW(NIM_ADD,&data)!=0{
            data.uFlags=NIF_INFO|NIF_REALTIME;
            data.szInfoTitle=wide(title);
            data.szInfo=wide(body);
            data.dwInfoFlags=NIIF_INFO;
            data.Anonymous.uTimeout=DISPLAY_TIME.as_millis() as u32;
            if Shell_NotifyIconW(NIM_MODIFY,&data)!=0{
                let until=Instant::now()+DISPLAY_TIME;
                let mut msg:MSG=zeroed();
                while Instant::now()<until {
                    if PeekMessageW(&mut msg,hwnd,0,0,PM_REMOVE)!=0{DispatchMessageW(&msg);}
                    else{thread::sleep(Duration::from_millis(50));}
                }
            }
            Shell_NotifyIconW(NIM_DELETE,&data);
        }
        DestroyWindow(hwnd);
    }
}

#[cfg(target_os="linux")]
fn command(title:&str,body:&str)->std::process::Command {
    // The freedesktop notification body can contain a subset of markup.
    let plain=body.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;");
    let mut cmd=std::process::Command::new("/usr/bin/notify-send");
    cmd.args(["--app-name=DiskSpire","--expire-time"]).arg(DISPLAY_TIME.as_millis().to_string())
        .args(["--",title,&plain]);
    cmd
}

#[cfg(target_os="macos")]
fn command(title:&str,body:&str)->std::process::Command {
    const SCRIPT:&str="on run argv\n display notification (item 2 of argv) with title (item 1 of argv)\nend run";
    let mut cmd=std::process::Command::new("/usr/bin/osascript");
    cmd.args(["-e",SCRIPT,title,body]);
    cmd
}

#[cfg(unix)]
fn show(title:&str,body:&str){
    use std::process::Stdio;
    let Ok(mut child)=command(title,body).stdin(Stdio::null()).stdout(Stdio::null())
        .stderr(Stdio::null()).spawn() else{return};
    let until=Instant::now()+DISPLAY_TIME;
    while Instant::now()<until {
        match child.try_wait(){
            Ok(Some(_))=>return,
            Err(_)=>break,
            Ok(None)=>thread::sleep(Duration::from_millis(50)),
        }
    }
    // Never leave a hung desktop client blocking future scans.
    let _=child.kill();
    let _=child.wait();
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn labels_do_not_leak_parent_paths_or_control_text(){
        assert_eq!(short_name(Path::new("/private/person/Café 💽")),"Café 💽");
        assert_eq!(short_name(Path::new("/private/person/test\nline")),tr!(Folder));
        assert_eq!(short_name(Path::new("/private/person/test\u{202e}")),tr!(Folder));
        assert_eq!(short_name(Path::new("/")),tr!(Folder));
        assert_eq!(short_name(Path::new(&"📁".repeat(90))).chars().count(),49);
    }
    #[cfg(windows)]
    #[test]
    fn utf16_buffers_are_terminated_at_character_boundaries(){
        assert_eq!(wide::<3>("X💻"),[88,0,0]);
        assert_eq!(wide::<4>("X💻Z"),[88,0xd83d,0xdcbb,0]);
    }
    #[cfg(unix)]
    #[test]
    fn notification_text_is_a_single_argument(){
        let cmd=command("DiskSpire","--hidden ' & <sample> \"ok\"");
        let args:Vec<_>=cmd.get_args().map(|a|a.to_str().unwrap()).collect();
        #[cfg(target_os="linux")]
        assert_eq!(args.last().copied(),Some("--hidden ' &amp; &lt;sample&gt; \"ok\""));
        #[cfg(target_os="macos")]
        assert_eq!(args.last().copied(),Some("--hidden ' & <sample> \"ok\""));
        assert!(args[..args.len()-1].iter().all(|arg|!arg.contains("hidden")));
    }
}
