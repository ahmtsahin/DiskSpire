//! Opt-in scheduling. The only task action is our own executable with a
//! fixed switch. User-selected paths never go through a command interpreter.
#[cfg(windows)]
mod task;
#[cfg(target_os = "linux")]
#[path = "schedule/linux.rs"]
mod task;
#[cfg(target_os = "macos")]
#[path = "schedule/macos.rs"]
mod task;
#[cfg(unix)]
mod unix;
mod worker;
pub mod alerts;
pub use worker::run;
use crate::{history, scan, shell};
use std::{
    fs, io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use std::{os::windows::fs::OpenOptionsExt, path::Prefix};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

const SETTINGS: &str = "schedule-v1.txt";
const STATUS: &str = "last-scan.txt";
pub const MAX_FOLDERS: usize = 8;
pub const MIN_MINUTES: u32 = 15;
pub const MAX_MINUTES: u32 = 1440;
pub const THRESHOLDS:[u32;6]=[100,1000,5000,10000,25000,50000];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    pub minutes: u32,
    pub folders: Vec<PathBuf>,
    pub growth:bool,
    pub threshold_mb:u32,
    pub desktop:bool,
    arm:u64,
    exe: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {enabled:false, minutes:360, folders:vec![], exe:PathBuf::new(),
            growth:false,threshold_mb:10_000,desktop:false,arm:0}
    }
}

fn base() -> Result<PathBuf,String> {
    history::base().and_then(|p|p.parent().map(Path::to_owned))
        .filter(|p|p.is_absolute()).ok_or_else(||tr!(ScheduleReadFail).into())
}

fn valid_path(path:&Path) -> bool {
    #[cfg(windows)]
    let local=matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)));
    #[cfg(unix)]
    let local=true;
    local && path.is_absolute() && path.to_str().is_some_and(|v| !v.chars().any(char::is_control))
        && !path.components().any(|c|matches!(c,Component::ParentDir))
}

pub(crate) fn local_folder(path:&Path) -> bool {
    if !valid_path(path) {return false}
    #[cfg(windows)]
    let local={
        let root=path.ancestors().last().unwrap();
        // Reject mapped network drives as well as UNC paths and junctions.
        let drive=unsafe{GetDriveTypeW(shell::wide(root.as_os_str()).as_ptr())};
        matches!(drive,2|3)
    };
    #[cfg(unix)]
    let local=task::local_volume(path);
    local && path.ancestors().all(|p| {
        #[cfg(target_os = "macos")]
        if p!=path && task::system_alias(p) {return true}
        fs::symlink_metadata(p).is_ok_and(|m|m.is_dir()&&!scan::is_link(&m))
    })
}

fn distinct(folders:&[PathBuf]) -> bool {
    let mut keys=std::collections::HashSet::new();
    #[cfg(windows)]
    let unique=folders.iter().all(|p|keys.insert(p.to_string_lossy().trim_end_matches(['\\','/']).replace('/',"\\").to_lowercase()));
    #[cfg(unix)]
    let unique=folders.iter().all(|p|keys.insert(p));
    unique
}
/// Snapshot buckets use the spelling of the scan root. On Windows only
/// reuse a tracked spelling if the two open directory handles agree.
pub(crate) fn normalize_root(_path:&mut PathBuf){
    #[cfg(windows)]
    {
        let path=_path;
        let Ok(cfg)=base().and_then(|d|Config::read(&d)) else{return};
        if !cfg.growth&&!cfg.enabled{return}
        let normalized=|p:&Path|p.to_string_lossy().trim_end_matches(['\\','/']).replace('/',"\\").to_lowercase();
        let key=normalized(path);
        for root in cfg.folders{
            if root==*path||normalized(&root)!=key{continue}
            if let (Ok(a),Ok(b))=(fs::canonicalize(&root),fs::canonicalize(&*path)){
                if a==b{*path=root;break}
            }
        }
    }
}

fn check_dir(dir:&Path) -> io::Result<()> {
    #[cfg(windows)]
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    let m=fs::symlink_metadata(dir)?;
    if scan::is_link(&m)||!m.is_dir() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput))
    }
    Ok(())
}

pub(crate) fn write_atomic(dir:&Path,name:&str,text:&str) -> io::Result<()> {
    check_dir(dir)?;
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tmp=dir.join(format!("{name}-{}-{stamp}.tmp",std::process::id()));
    let mut opts=fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut f=opts.open(&tmp)?;
    let written=f.write_all(text.as_bytes()).and_then(|_|f.sync_all());
    drop(f);
    let result=written.and_then(|_|fs::rename(&tmp,dir.join(name)));
    if result.is_err() {let _=fs::remove_file(tmp);}
    result
}

fn lock(dir:&Path,name:&str) -> io::Result<fs::File> {
    check_dir(dir)?;
    let mut opts=fs::OpenOptions::new();
    opts.create(true).truncate(false).write(true);
    #[cfg(windows)]
    opts.share_mode(0);
    #[cfg(unix)]
    opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    let file=opts.open(dir.join(name))?;
    #[cfg(unix)]
    file.try_lock()?;
    Ok(file)
}

impl Config {
    fn text(&self) -> String {
        let mut lines=vec!["DiskSpire-2".into(),self.enabled.to_string(),self.minutes.to_string(),
            self.exe.to_string_lossy().into_owned(),
            format!("{} {} {} {}",self.growth,self.threshold_mb,self.desktop,self.arm)];
        lines.extend(self.folders.iter().map(|p|p.to_string_lossy().into_owned()));
        lines.join("\n")
    }

    fn from_text(text:&str) -> Option<Self> {
        let mut lines=text.lines();
        let v2=match lines.next()?{"DiskSpire-1"=>false,"DiskSpire-2"=>true,_=>return None};
        let enabled=lines.next()?.parse::<bool>().ok()?;
        let minutes=lines.next()?.parse::<u32>().ok()?;
        let exe=PathBuf::from(lines.next()?);
        let (growth,threshold_mb,desktop,arm)=if v2{
            let mut fields=lines.next()?.split_ascii_whitespace();
            let settings=(fields.next()?.parse::<bool>().ok()?,fields.next()?.parse::<u32>().ok()?,
                fields.next()?.parse::<bool>().ok()?,fields.next()?.parse::<u64>().ok()?);
            if fields.next().is_some() || !THRESHOLDS.contains(&settings.1) || (!settings.0 && settings.2){return None}
            settings
        }else{(false,10_000,false,0)};
        let folders:Vec<PathBuf>=lines.map(PathBuf::from).collect();
        if !(MIN_MINUTES..=MAX_MINUTES).contains(&minutes) || !valid_path(&exe)
            || ((enabled||growth) && folders.is_empty()) || folders.len()>MAX_FOLDERS
            || !distinct(&folders) || folders.iter().any(|p| !valid_path(p)) {return None}
        Some(Self {enabled,minutes,folders,exe,growth,threshold_mb,desktop,arm})
    }

    fn read(dir:&Path) -> Result<Self,String> {
        let path=dir.join(SETTINGS);
        let file=match fs::File::open(path) {
            Ok(f)=>f,
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(Self::default()),
            Err(_)=>return Err(tr!(ScheduleReadFail).into()),
        };
        let mut text=String::new();
        file.take(1_048_577).read_to_string(&mut text).map_err(|_|tr!(ScheduleReadFail))?;
        if text.len()>1_048_576 {return Err(tr!(ScheduleReadFail).into())}
        Self::from_text(&text).ok_or_else(||tr!(ScheduleReadFail).into())
    }

    fn commit(&self, dir:&Path, update:impl Fn(Option<u32>)->Result<(),String>) -> Result<(),String> {
        let _guard=lock(dir,"settings.lock").map_err(|e|e.to_string())?;
        let previous=Config::read(dir);
        if self.growth && self.folders.is_empty(){return Err(tr!(AlertReady).into())}
        if self.enabled && self.folders.is_empty() {return Err(tr!(ScheduleEmpty).into())}
        if (self.enabled||self.growth) && self.folders.iter().any(|p|!local_folder(p)) {
            return Err(tr!(ScheduleLocal).into())
        }
        let text=self.text();
        if Self::from_text(&text).as_ref()!=Some(self) {return Err(tr!(ScheduleReadFail).into())}
        if !self.enabled {
            // Fail closed even if the system is unable to unregister the task.
            let existing=dir.join(SETTINGS).exists();
            write_atomic(dir,SETTINGS,&text).map_err(|e|e.to_string())?;
            // A previous attempt may have saved Off but failed to unregister.
            if existing && (previous.as_ref().is_ok_and(|c|c.enabled) || previous.is_err()
                || !self.growth) {update(None)?;}
            return Ok(())
        }
        update(Some(self.minutes))?;
        if let Err(e)=write_atomic(dir,SETTINGS,&text) {
            // Restore the previous frequency after a failed settings write.
            let prior=previous.ok().filter(|p|p.enabled && p.exe==self.exe).map(|p|p.minutes);
            let _=update(prior);
            return Err(e.to_string())
        }
        Ok(())
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Edit {
    Toggle, Preset(u32), Custom, Adjust(i32), Add, Remove(usize), History(usize), Save,
    Growth,Threshold(u32),Desktop,
}

#[derive(Default)]
pub struct Editor {
    pub draft:Config,
    pub custom:bool,
    pub message:String,
    pub last:String,
    pub problem:bool,
}

impl Editor {
    /// Settings are opened independently of the editor. Do not query COM or
    /// create a settings file just to show the current opt-in state.
    pub fn summary()->String {
        match base().and_then(|dir|Config::read(&dir)) {
            Ok(c) if c.enabled=>format!("{}   ·   {}   ·   {} ({})",
                tr!(ScheduleEnabled),msg!(ScheduleMinutes,c.minutes),tr!(ScheduleRoots),c.folders.len()),
            Ok(_)=>tr!(ScheduleOff).into(),
            Err(e)=>e,
        }
    }

    pub fn open() -> Self {
        let mut edit=Self::default();
        match base().and_then(|dir|Config::read(&dir)) {
            Ok(config)=>{
                edit.custom=!matches!(config.minutes,60|360|1440);
                if config.enabled && (!std::env::current_exe().is_ok_and(|p|p==config.exe)
                    || !task::matches(config.minutes).unwrap_or(false)) {
                    edit.message=tr!(ScheduleMissing).into();
                    edit.problem=true;
                }
                edit.last=worker::status(&config);
                edit.draft=config;
            }
            Err(e)=>{edit.message=e;edit.problem=true;}
        }
        edit
    }

    pub fn add(&mut self,path:PathBuf)->Result<(),String> {
        if valid_path(&path) && fs::symlink_metadata(&path).is_err() {return Err(tr!(ScheduleUnavailable).into())}
        if !local_folder(&path) {return Err(tr!(ScheduleLocal).into())}
        let mut next=self.draft.folders.clone();
        next.push(path);
        if next.len()>MAX_FOLDERS || !distinct(&next) {return Err(tr!(ScheduleLimit).into())}
        self.draft.folders=next;
        Ok(())
    }

    pub fn change(&mut self,action:Edit,hwnd:isize)->Result<(),String> {
        match action {
            Edit::Toggle=>self.draft.enabled=!self.draft.enabled,
            Edit::Growth=>{
                self.draft.growth=!self.draft.growth;
                if !self.draft.growth{self.draft.desktop=false;}
            }
            Edit::Threshold(n) if THRESHOLDS.contains(&n)=>self.draft.threshold_mb=n,
            Edit::Desktop if self.draft.growth=>self.draft.desktop=!self.draft.desktop,
            Edit::Preset(n) if matches!(n,60|360|1440)=>{self.draft.minutes=n;self.custom=false;}
            Edit::Custom=>self.custom=true,
            Edit::Adjust(n) if self.custom=>{
                self.draft.minutes=self.draft.minutes.saturating_add_signed(n).clamp(MIN_MINUTES,MAX_MINUTES);
            }
            Edit::Add=>if let Some(path)=shell::folder(hwnd) {self.add(path)?;},
            Edit::Remove(i) if i<self.draft.folders.len()=>{self.draft.folders.remove(i);}
            Edit::Save=>{
                self.save_at(&base()?,task::set)?;
            }
            _=>{}
        }
        Ok(())
    }
    fn save_at(&mut self,dir:&Path,update:impl Fn(Option<u32>)->Result<(),String>)->Result<(),String>{
        self.draft.exe=std::env::current_exe().map_err(|e|e.to_string())?;
        let prior=Config::read(dir).unwrap_or_default();
        if self.draft.growth && (!prior.growth || prior.threshold_mb!=self.draft.threshold_mb) {
            self.draft.arm=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        }else if self.draft.growth{
            self.draft.arm=prior.arm;
        }
        self.draft.commit(dir,update)?;
        if self.draft.growth && prior.folders.iter().any(|p|!self.draft.folders.contains(p)){
            alerts::remove_baselines(dir,&prior,&self.draft)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) struct Fixture {
        pub root:PathBuf, pub store:PathBuf, pub data:PathBuf,
    }
    impl Fixture {
        pub(super) fn new() -> Self {
            let root=crate::tests::fixture("schedule");
            let store=root.join("preferences");
            let data=root.join("İndirilen dosyalar & test");
            fs::create_dir(&data).unwrap();
            Self{root,store,data}
        }
        pub(super) fn config(&self)->Config {
            Config{enabled:true,minutes:360,folders:vec![self.data.clone()],exe:self.root.join("DiskSpire.exe"),..Default::default()}
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { fs::remove_dir_all(&self.root).unwrap(); }
    }

    #[test]
    fn default_invalid_and_unicode_settings() {
        assert!(!Config::default().enabled);
        let f=Fixture::new();
        let mut c=f.config();
        assert_eq!(Config::from_text(&c.text()),Some(c.clone()));
        assert!(Config::from_text("bad").is_none());
        for v in [0,14,1441] {
            c.minutes=v;
            assert!(Config::from_text(&c.text()).is_none());
        }
        assert!(!valid_path(Path::new(r"\\server\share")));
        assert!(!valid_path(Path::new(r"D:\Users\..\Other")));
    }

    #[test]
    fn saving_changes_only_when_requested_and_fails_closed() {
        let f=Fixture::new();
        let mut cfg=f.config();
        assert!(cfg.commit(&f.store,|_|Err("registration failed".into())).is_err());
        assert!(!Config::read(&f.store).unwrap().enabled);
        for n in [60,360,1440,75] {
            cfg.minutes=n;
            cfg.commit(&f.store,|m|{assert_eq!(m,Some(n));Ok(())}).unwrap();
            assert_eq!(Config::read(&f.store).unwrap(),cfg);
        }
        let old=cfg.clone();
        cfg.minutes=180;
        assert!(cfg.commit(&f.store,|_|Err("update failed".into())).is_err());
        assert_eq!(Config::read(&f.store).unwrap(),old);
        cfg.enabled=false;
        assert!(cfg.commit(&f.store,|m|{assert!(m.is_none());Err("offline".into())}).is_err());
        assert!(!Config::read(&f.store).unwrap().enabled);
        let retried=std::cell::Cell::new(false);
        cfg.commit(&f.store,|m|{assert!(m.is_none());retried.set(true);Ok(())}).unwrap();
        assert!(retried.get());
    }

    #[test]
    fn no_implicit_roots_and_no_duplicates() {
        let f=Fixture::new();
        let mut edit=Editor::default();
        edit.change(Edit::Toggle,0).unwrap();
        assert!(edit.draft.folders.is_empty());
        assert!(edit.draft.commit(&f.store,|_|panic!("empty selection")).is_err());
        edit.add(f.data.clone()).unwrap();
        assert!(edit.add(f.data.clone()).is_err());
        edit.change(Edit::Custom,0).unwrap();
        edit.change(Edit::Adjust(-9999),0).unwrap();
        assert_eq!(edit.draft.minutes,15);
        edit.change(Edit::Adjust(9999),0).unwrap();
        assert_eq!(edit.draft.minutes,1440);
        edit.change(Edit::Remove(0),0).unwrap();
        assert!(edit.draft.folders.is_empty());
    }
}
