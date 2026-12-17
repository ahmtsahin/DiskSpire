//! An opt-in LaunchAgent in the current user's GUI domain. launchd owns the
//! timer; each invocation independently checks the saved opt-in, AC and idle.
use super::unix;
use std::{env,fs,io,path::{Path,PathBuf},process::Command};

const LABEL:&str="app.diskspire.history";
const FILE:&str="app.diskspire.history.plist";
const MARK:&str="<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- DiskSpire user history v1 -->\n";

pub(super) fn local_volume(path:&Path)->bool {
    unix::volume(path).is_some_and(|s|s.f_flags & libc::MNT_LOCAL as u32 != 0)
}

/// macOS puts temporary directories under /var/folders or /tmp. Do not
/// generalize this exception to arbitrary aliases under those directories.
pub(super) fn system_alias(path:&Path)->bool {
    let target=match path.to_str() {
        Some("/var")=>"private/var",
        Some("/tmp")=>"private/tmp",
        Some("/etc")=>"private/etc",
        _=>return false,
    };
    fs::read_link(path).is_ok_and(|p|p==Path::new(target)||p==Path::new("/").join(target))
}

#[link(name="CoreGraphics",kind="framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state:i32,event:u32)->f64;
}

pub(super) fn idle_enough()->bool {
    // kCGEventSourceStateHIDSystemState and kCGAnyInputEventType. Only time
    // since input is queried. Fail closed if there is no usable idle clock.
    let elapsed=unsafe {CGEventSourceSecondsSinceLastEventType(1,u32::MAX)};
    elapsed.is_finite() && elapsed>=300.
}

fn plist(exe:&Path,minutes:u32)->io::Result<String> {
    if !super::valid_path(exe) {return Err(unix::conflict(exe))}
    if !(super::MIN_MINUTES..=super::MAX_MINUTES).contains(&minutes) {
        return Err(io::Error::other(tr!(BadTime)));
    }
    let path=exe.to_str().unwrap().replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;");
    let seconds=minutes*60;
    Ok(format!(r#"{MARK}<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{path}</string><string>--scheduled-scan</string></array>
  <key>StartInterval</key><integer>{seconds}</integer>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>19</integer>
  <key>Umask</key><integer>63</integer>
</dict>
</plist>
"#))
}

fn directory()->io::Result<PathBuf> {
    Ok(unix::home()?.join("Library/LaunchAgents"))
}

trait Manager {
    fn loaded(&self,path:&Path)->io::Result<bool>;
    fn load(&self,path:&Path)->io::Result<()>;
    fn unload(&self,path:&Path)->io::Result<()>;
}

struct Launchctl;
impl Launchctl {
    fn domain()->String { format!("gui/{}",unsafe {libc::geteuid()}) }

    fn command(action:&str,path:&Path)->io::Result<()> {
        let out=Command::new("/bin/launchctl").arg(action).arg(Self::domain()).arg(path).output()?;
        if out.status.success() {return Ok(())}
        Err(io::Error::other(format!("launchctl {action}: {}",String::from_utf8_lossy(&out.stderr).trim())))
    }
}

impl Manager for Launchctl {
    fn loaded(&self,path:&Path)->io::Result<bool> {
        let target=format!("{}/{LABEL}",Self::domain());
        let out=Command::new("/bin/launchctl").arg("print").arg(target).output()?;
        if !out.status.success() {
            // launchctl returns 113 for a missing service in a valid domain.
            if out.status.code()==Some(113) {return Ok(false)}
            return Err(io::Error::other(format!("launchctl: {}",String::from_utf8_lossy(&out.stderr).trim())));
        }
        // A matching label from a different agent must never be booted out.
        // Reject unrecognized output conservatively as well.
        let listing=String::from_utf8_lossy(&out.stdout);
        if !listing.lines().any(|line|line.trim().strip_prefix("path = ").is_some_and(|p|Path::new(p)==path)) {
            return Err(unix::conflict(path));
        }
        Ok(true)
    }
    fn load(&self,path:&Path)->io::Result<()> {Self::command("bootstrap",path)}
    fn unload(&self,path:&Path)->io::Result<()> {Self::command("bootout",path)}
}

fn change(dir:&Path,desired:Option<String>,manager:&impl Manager)->io::Result<()> {
    let path=dir.join(FILE);
    if fs::symlink_metadata(dir).is_ok_and(|m|!m.is_dir()) {return Err(unix::conflict(dir))}
    let previous=unix::owned(&path,MARK)?;
    if desired.is_none() && previous.is_none() {return Ok(())}
    let loaded=manager.loaded(&path)?;
    if loaded {
        if previous.is_none() {return Err(unix::conflict(&path))}
        if previous==desired {return Ok(())}
        manager.unload(&path)?;
    }
    let result=unix::replace(dir,FILE,MARK,desired.as_deref()).and_then(|_| {
        if desired.is_some() {manager.load(&path)}else{Ok(())}
    });
    if let Err(e)=result {
        if unix::replace(dir,FILE,MARK,previous.as_deref()).is_ok() && loaded {
            let _=manager.load(&path);
        }
        return Err(e);
    }
    Ok(())
}

fn expected(minutes:u32)->io::Result<String> {plist(&env::current_exe()?,minutes)}

pub(super) fn set(minutes:Option<u32>)->Result<(),String> {
    let dir=directory().map_err(|e|e.to_string())?;
    let desired=minutes.map(expected).transpose().map_err(|e|e.to_string())?;
    change(&dir,desired,&Launchctl).map_err(|e|e.to_string())
}

pub(super) fn matches(minutes:u32)->Result<bool,String> {
    let path=directory().map_err(|e|e.to_string())?.join(FILE);
    let content=unix::owned(&path,MARK).map_err(|e|e.to_string())?;
    if content!=Some(expected(minutes).map_err(|e|e.to_string())?) {return Ok(false)}
    Launchctl.loaded(&path).map_err(|e|e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::Fixture;
    use std::cell::Cell;

    #[test]
    fn launch_agent_uses_argv_and_validated_intervals() {
        for minutes in [15,60,360,1440] {
            let text=plist(Path::new("/Applications/İş & <test>.app/Contents/MacOS/DiskSpire"),minutes).unwrap();
            assert!(text.contains("İş &amp; &lt;test&gt;.app/Contents/MacOS/DiskSpire</string>"));
            assert!(text.contains("<string>--scheduled-scan</string>"));
            assert!(text.contains(&format!("<key>StartInterval</key><integer>{}</integer>",minutes*60)));
            assert!(!text.contains("RunAtLoad") && !text.contains("KeepAlive"));
        }
        assert!(plist(Path::new("relative"),360).is_err());
        assert!(plist(Path::new("/invalid\npath"),360).is_err());
        assert!(plist(Path::new("/usr/bin/x"),0).is_err());
    }

    #[derive(Default)]
    struct Fake {
        running: Cell<bool>,
        reject: Cell<bool>,
    }
    impl Manager for Fake {
        fn loaded(&self,_:&Path)->io::Result<bool>{Ok(self.running.get())}
        fn load(&self,path:&Path)->io::Result<()> {
            assert!(path.is_file());
            if self.reject.replace(false) {return Err(io::Error::other("refused"));}
            assert!(!self.running.replace(true));
            Ok(())
        }
        fn unload(&self,_:&Path)->io::Result<()> {
            assert!(self.running.replace(false));
            Ok(())
        }
    }

    #[test]
    fn install_change_and_rollback_without_launchctl() {
        let f=Fixture::new();
        let dir=f.root.join("agents");
        let manager=Fake::default();
        let text=expected(360).unwrap();
        manager.reject.set(true);
        assert!(change(&dir,Some(text.clone()),&manager).is_err());
        assert!(!dir.join(FILE).exists());
        change(&dir,Some(text.clone()),&manager).unwrap();
        change(&dir,Some(text.clone()),&manager).unwrap();
        manager.reject.set(true);
        assert!(change(&dir,Some(expected(15).unwrap()),&manager).is_err());
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(),text);
        assert!(manager.running.get());
        change(&dir,None,&manager).unwrap();
        assert!(!manager.running.get() && !dir.join(FILE).exists());
        fs::write(dir.join(FILE),"unrelated").unwrap();
        assert!(change(&dir,None,&manager).is_err());
    }

    #[test]
    fn system_temp_aliases_are_narrowly_scoped() {
        let f=Fixture::new();
        let link=f.root.join("tmp");
        std::os::unix::fs::symlink(&f.data,&link).unwrap();
        assert!(!system_alias(&link));
        assert!(!crate::schedule::local_folder(&link));
        assert!(crate::schedule::local_folder(&f.data));
    }
}
