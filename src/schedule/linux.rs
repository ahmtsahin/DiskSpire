//! A user timer starts a short-lived, low-priority process. No root account,
//! shell, system-wide unit, or monitored folder name is involved.
use super::unix;
use std::{env,fs,io,os::unix::fs::symlink,path::{Path,PathBuf},process::Command};

const SERVICE: &str = "diskspire-history.service";
const TIMER: &str = "diskspire-history.timer";
const MARK: &str = "# DiskSpire user history v1\n";

pub(super) fn local_volume(path:&Path) -> bool {
    // Linux statfs magic values for NFS, SMB, CIFS, SMB2, AFS, Coda and Ceph.
    unix::volume(path).is_some_and(|s| !matches!(s.f_type as u32,
        0x6969|0x517b|0xff534d42|0xfe534d42|0x5346414f|0x73757245|0x00c36400))
}

fn directory() -> io::Result<PathBuf> {
    let config=env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .filter(|p|super::valid_path(p)).unwrap_or(unix::home()?.join(".config"));
    Ok(config.join("systemd/user"))
}

fn escape(path:&Path)->io::Result<String> {
    if !super::valid_path(path) {return Err(unix::conflict(path))}
    Ok(path.to_str().unwrap().replace('\\',"\\\\").replace('"',"\\\"").replace('%',"%%"))
}

fn units(exe:&Path,data_home:&Path,minutes:u32)->io::Result<(String,String)> {
    if !(super::MIN_MINUTES..=super::MAX_MINUTES).contains(&minutes) {
        return Err(io::Error::other(tr!(BadTime)));
    }
    // ':' disables systemd's dollar-variable substitution for ExecStart.
    // Environment= doesn't expand variables. Both allow '%' specifiers.
    let exe=escape(exe)?;
    let home=escape(data_home)?;
    let service=format!(r#"{MARK}[Unit]
Description=DiskSpire folder history
ConditionACPower=true

[Service]
Type=oneshot
Environment="XDG_DATA_HOME={home}"
ExecStart=":{exe}" --scheduled-scan
Nice=19
IOSchedulingClass=idle
UMask=0077
"#);
    let timer=format!(r#"{MARK}[Unit]
Description=DiskSpire automatic scans

[Timer]
Unit={SERVICE}
OnActiveSec=1min
OnUnitInactiveSec={minutes}min
AccuracySec=15s
WakeSystem=false

[Install]
WantedBy=timers.target
"#);
    Ok((service,timer))
}

fn expected(minutes:u32)->io::Result<(String,String)> {
    let dir=super::base().map_err(io::Error::other)?;
    let xdg=dir.parent().ok_or_else(||unix::conflict(&dir))?;
    units(&env::current_exe()?,xdg,minutes)
}

fn systemctl(args:&[&str])->io::Result<String> {
    let out=Command::new("/usr/bin/systemctl")
        .args(["--user","--no-pager","--no-ask-password"]).args(args).output()
        .map_err(|e|io::Error::other(format!("systemd --user: {e}")))?;
    let text=String::from_utf8_lossy(&out.stdout);
    if !out.status.success() && !(args[0]=="show" && text.lines().any(|l|l=="LoadState=not-found")) {
        let error=String::from_utf8_lossy(&out.stderr);
        return Err(io::Error::other(format!("systemd --user: {}",error.trim())))
    }
    Ok(text.into_owned())
}

type Manager<'a>=&'a dyn Fn(&[&str])->io::Result<String>;

/// Do not start or replace a masked, overridden or non-DiskSpire unit, even
/// when installed in a lower-priority (system-supplied) unit directory.
fn active(dir:&Path,unit:&str,ctl:Manager<'_>)->io::Result<bool> {
    let state=ctl(&["show","--property=LoadState,ActiveState,FragmentPath,DropInPaths",unit])?;
    let path=dir.join(unit);
    let field=|key:&str|state.lines().find_map(|s|s.strip_prefix(key)).unwrap_or("");
    match field("LoadState=") {
        "not-found"=>Ok(false),
        "loaded" if Path::new(field("FragmentPath="))==path && field("DropInPaths=").is_empty()=>
            Ok(matches!(field("ActiveState="),"active"|"activating")),
        _=>Err(unix::conflict(&path)),
    }
}

fn enabled(dir:&Path)->io::Result<bool> {
    let link=dir.join("timers.target.wants").join(TIMER);
    match fs::read_link(&link) {
        Ok(path) if path==Path::new("..").join(TIMER) || path==dir.join(TIMER)=>Ok(true),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(false),
        _=>Err(unix::conflict(&link)),
    }
}

fn enable(dir:&Path,desired:bool)->io::Result<()> {
    if enabled(dir)?==desired {return Ok(())}
    let wants=dir.join("timers.target.wants");
    super::check_dir(&wants)?;
    let link=wants.join(TIMER);
    if desired {symlink(Path::new("..").join(TIMER),link)}else{fs::remove_file(link)}
}

fn change(dir:&Path,desired:Option<(String,String)>,ctl:Manager<'_>)->io::Result<()> {
    let service=unix::owned(&dir.join(SERVICE),MARK)?;
    let timer=unix::owned(&dir.join(TIMER),MARK)?;
    let linked=enabled(dir)?;
    if desired.is_none() && service.is_none() && timer.is_none() && !linked {return Ok(())}
    // Check manager availability before touching the filesystem.
    let running=active(dir,TIMER,ctl)?;
    active(dir,SERVICE,ctl)?;
    if running && linked && desired.as_ref().is_some_and(|(s,t)|Some(s)==service.as_ref() && Some(t)==timer.as_ref()) {
        return Ok(());
    }
    let apply=||->io::Result<()> {
        if running {ctl(&["stop",TIMER])?;}
        if desired.is_none() {enable(dir,false)?;}
        unix::replace(dir,SERVICE,MARK,desired.as_ref().map(|u|u.0.as_str()))?;
        unix::replace(dir,TIMER,MARK,desired.as_ref().map(|u|u.1.as_str()))?;
        if desired.is_some() {enable(dir,true)?;}
        ctl(&["daemon-reload"])?;
        if desired.is_some() {ctl(&["start",TIMER])?;}
        Ok(())
    };
    if let Err(e)=apply() {
        // Restore only our own files. If disabling failed, the detached
        // worker independently checks the already-committed disabled flag.
        let _=unix::replace(dir,SERVICE,MARK,service.as_deref());
        let _=unix::replace(dir,TIMER,MARK,timer.as_deref());
        let _=enable(dir,linked);
        let _=ctl(&["daemon-reload"]);
        if running {let _=ctl(&["start",TIMER]);}
        return Err(e);
    }
    Ok(())
}

pub(super) fn set(minutes:Option<u32>)->Result<(),String> {
    let dir=directory().map_err(|e|e.to_string())?;
    let wanted=minutes.map(expected).transpose().map_err(|e|e.to_string())?;
    change(&dir,wanted,&systemctl).map_err(|e|e.to_string())
}

pub(super) fn matches(minutes:u32)->Result<bool,String> {
    let dir=directory().map_err(|e|e.to_string())?;
    let (service,timer)=expected(minutes).map_err(|e|e.to_string())?;
    let check=||->io::Result<bool>{
        Ok(unix::owned(&dir.join(SERVICE),MARK)?==Some(service)
            && unix::owned(&dir.join(TIMER),MARK)?==Some(timer)
            && enabled(&dir)? && active(&dir,TIMER,&systemctl)?)
    };
    check().map_err(|e|e.to_string())
}

fn idle(state:&str,load:f64,cores:usize)->bool {
    // WSL and headless sessions may have no logind display. Fall back to
    // deferring work under CPU / I/O pressure in those environments.
    let graphical=state.lines().any(|s|s.starts_with("Display=") && s!="Display=");
    let busy=state.lines().any(|s|s=="IdleHint=no");
    !(graphical && busy) && load<0.75*cores.max(1) as f64
}

pub(super) fn idle_enough()->bool {
    let uid=unsafe {libc::geteuid()}.to_string();
    let state=Command::new("/usr/bin/loginctl")
        .args(["show-user",&uid,"--property=Display,IdleHint","--no-pager"])
        .output().ok().filter(|o|o.status.success())
        .map(|o|String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let load=fs::read_to_string("/proc/loadavg").ok()
        .and_then(|s|s.split_whitespace().next()?.parse().ok()).unwrap_or(0.);
    idle(&state,load,std::thread::available_parallelism().map_or(1,usize::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::Fixture;

    #[test]
    fn timer_definition_preserves_literal_paths() {
        let exe=Path::new("/home/test bin/$USER İ %i/DiskSpire");
        let home=Path::new("/home/user/100% data");
        for n in [15,60,360,1440] {
            let (s,t)=units(exe,home,n).unwrap();
            assert!(s.contains("ExecStart=\":/home/test bin/$USER İ %%i/DiskSpire\" --scheduled-scan"));
            assert!(s.contains("XDG_DATA_HOME=/home/user/100%% data"));
            assert!(s.contains("ConditionACPower=true") && s.contains("IOSchedulingClass=idle"));
            assert!(t.contains(&format!("OnUnitInactiveSec={n}min")));
        }
        assert!(units(Path::new("/tmp/x\n[Service]"),home,15).is_err());
        assert!(units(exe,home,1).is_err());
    }

    #[test]
    fn unavailable_manager_and_failed_start_leave_no_registration() {
        let f=Fixture::new();
        let dir=f.root.join("units");
        let pair=units(&f.root.join("app"),&f.root,60).unwrap();
        let unsupported=|_:&[&str]|Err(io::Error::other("no systemd"));
        assert!(change(&dir,Some(pair.clone()),&unsupported).is_err());
        assert!(!dir.exists());
        let fail_start=|args:&[&str]|if args[0]=="start" {Err(io::Error::other("refused"))}
            else {Ok("LoadState=not-found".into())};
        assert!(change(&dir,Some(pair),&fail_start).is_err());
        assert!(!dir.join(TIMER).exists() && !dir.join(SERVICE).exists() && !enabled(&dir).unwrap());
        change(&dir,None,&unsupported).unwrap();
    }

    #[test]
    fn install_update_disable_only_managed_files() {
        let f=Fixture::new();
        let dir=f.root.join("units");
        let fake=|_:&[&str]|Ok("LoadState=not-found".into());
        for minutes in [60,360] {
            let wanted=units(&f.root.join("app"),&f.root,minutes).unwrap();
            change(&dir,Some(wanted.clone()),&fake).unwrap();
            assert!(enabled(&dir).unwrap());
            assert_eq!(fs::read_to_string(dir.join(TIMER)).unwrap(),wanted.1);
        }
        change(&dir,None,&fake).unwrap();
        assert!(!enabled(&dir).unwrap() && !dir.join(SERVICE).exists());
        fs::write(dir.join(SERVICE),"another app").unwrap();
        assert!(change(&dir,None,&fake).is_err());
        assert_eq!(fs::read_to_string(dir.join(SERVICE)).unwrap(),"another app");
    }

    #[test]
    fn failed_update_restores_both_files_and_timer_state() {
        let f=Fixture::new();
        let dir=f.root.join("units");
        let pair=units(&f.root.join("app"),&f.root,60).unwrap();
        change(&dir,Some(pair.clone()),&|_|Ok("LoadState=not-found".into())).unwrap();
        let starts=std::cell::Cell::new(0);
        let controller=|args:&[&str]|{
            match args[0] {
                "show"=>Ok(format!("LoadState=loaded\nFragmentPath={}\nActiveState=active",
                    dir.join(args[2]).display())),
                "start"=>{
                    starts.set(starts.get()+1);
                    if starts.get()==1 {Err(io::Error::other("rejected"))}else{Ok(String::new())}
                }
                _=>Ok(String::new()),
            }
        };
        let update=units(&f.root.join("new"),&f.root,360).unwrap();
        assert!(change(&dir,Some(update),&controller).is_err());
        assert_eq!(starts.get(),2);
        assert!(enabled(&dir).unwrap());
        assert_eq!(fs::read_to_string(dir.join(SERVICE)).unwrap(),pair.0);
        assert_eq!(fs::read_to_string(dir.join(TIMER)).unwrap(),pair.1);
    }

    #[test]
    fn idle_hint_and_load_act_as_guards() {
        assert!(!idle("Display=7\nIdleHint=no",0.1,4));
        assert!(idle("Display=7\nIdleHint=yes",0.1,4));
        assert!(idle("",0.1,4));
        assert!(!idle("",4.,4));
    }
}
