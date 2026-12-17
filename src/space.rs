//! Read-only system storage queries. Distinguish a measured zero from
//! missing privileges, an unavailable provider and an inapplicable metric.
use crate::scan::{self,Tree};
#[cfg(unix)] use std::path::Path;
use std::sync::mpsc::{self,Receiver,TryRecvError};

#[cfg(windows)]
mod windows;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[allow(dead_code)] // Not all platforms expose the same diagnostics.
pub enum Issue {
    Denied, Init, Timeout, Missing, Unsupported, SystemOnly, Failed,
    Launch, MissingTool, Incomplete, NotFound, Canceled, QueryCanceled, Code(u32),
}
impl Issue {
    pub fn label(self)->String{
        match self {
            Self::Denied=>tr!(SpaceDenied),
            Self::Init=>tr!(SpaceInit),
            Self::Timeout=>tr!(SpaceTimeout),
            Self::Missing=>tr!(SpaceUnavailable),
            Self::Unsupported=>tr!(SpaceUnsupported),
            Self::SystemOnly=>tr!(SpaceSystemOnly),
            Self::Failed=>tr!(SpaceFailed),
            Self::Launch=>tr!(SpaceLaunch),
            Self::MissingTool=>tr!(SpaceUnavailableTool),
            Self::Incomplete=>tr!(SpaceIncomplete),
            Self::NotFound=>tr!(SpaceNotFound),
            Self::Canceled=>tr!(SpaceCanceled),
            Self::QueryCanceled=>tr!(SpaceQueryCanceled),
            Self::Code(code)=>return format!("{} · 0x{code:08X}",tr!(SpaceFailed)),
        }.into()
    }
    fn io(e:std::io::Error)->Self{
        use std::io::ErrorKind::*;
        match e.kind(){
            PermissionDenied=>Self::Denied,NotFound=>Self::NotFound,
            TimedOut=>Self::Timeout,Unsupported=>Self::Unsupported,
            _=>Self::Failed,
        }
    }
}

pub type Reading=Result<u64,Issue>;

#[derive(Debug)]
pub struct Details {
    pub trash:Reading,pub system:Reading,pub snapshots:Reading,
    pub snapshot_count:Reading,pub restore_points:Reading,pub held:Reading,
    pub shared:Reading,pub reserve:Reading,
    #[cfg(windows)] drive:Option<windows::Drive>,
}
impl Details{
    fn missing(reason:Issue)->Self{
        Self{trash:Err(reason),system:Err(reason),snapshots:Err(reason),snapshot_count:Err(reason),
            restore_points:Err(reason),held:Err(reason),shared:Err(reason),reserve:Err(reason),
            #[cfg(windows)] drive:None}
    }
}
impl Default for Details{
    fn default()->Self{Self::missing(Issue::Missing)}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
#[cfg_attr(not(windows),allow(dead_code))]
pub enum Status{
    #[default] Normal,Waiting,Canceled,Done,Partial,Failed(Issue),
}
enum Response{
    Initial(Details),
    #[cfg(windows)] Protected(Result<windows::Counters,Issue>),
}
#[derive(Default)]
pub struct Panel {
    pub details:Details,
    pub status:Status,
    rx:Option<Receiver<Response>>,
}
impl Panel {
    pub fn open(tree:&Tree)->Self{
        if tree.sample {
            return Self{details:Details{trash:Ok(9_200_000_000),system:Ok(24_000_000_000),
                snapshots:Ok(18_000_000_000),snapshot_count:Ok(5),restore_points:Ok(3),
                held:Ok(870_000_000),shared:Ok(6_900_000_000),reserve:Ok(tree.space.reserved),
                #[cfg(windows)] drive:None},..Self::default()}
        }
        let root=tree.root.clone();
        let (tx,rx)=mpsc::channel();
        let _=std::thread::Builder::new().name("system-space".into()).spawn(move||{
            let _=tx.send(Response::Initial(inspect(&root)));
        });
        Self{rx:Some(rx),..Self::default()}
    }
    pub fn pending(&self)->bool{self.rx.is_some()}
    pub fn can_retry(&self)->bool{
        #[cfg(windows)]
        {
            let d=&self.details;
            d.drive.is_some() && !self.pending() && windows::available() &&
                [d.snapshots,d.snapshot_count,d.restore_points].iter().any(|v|
                    matches!(v,Err(e) if !matches!(e,Issue::SystemOnly|Issue::Unsupported|Issue::MissingTool)))
        }
        #[cfg(not(windows))]
        {false}
    }
    /// Reached exclusively from the interactive system-storage dialog.
    /// No elevated entry point exists on the command line.
    #[cfg(windows)]
    pub fn retry(&mut self,owner:isize){
        if owner==0||!self.can_retry(){return}
        let Some(drive)=self.details.drive.clone() else{return};
        let Some(ticket)=windows::Ticket::acquire() else{return};
        let(tx,rx)=mpsc::channel();
        self.status=Status::Waiting;
        self.rx=Some(rx);
        let _=std::thread::Builder::new().name("protected-counters".into()).spawn(move||{
            let result=windows::retry(&drive,owner);
            drop(ticket);
            let _=tx.send(Response::Protected(result));
        });
    }
    pub fn poll(&mut self){
        let Some(rx)=&self.rx else{return};
        match rx.try_recv(){
            Ok(Response::Initial(d))=>self.details=d,
            #[cfg(windows)]
            Ok(Response::Protected(r))=>self.apply(r),
            Err(TryRecvError::Disconnected)=>{
                if self.status==Status::Waiting{self.status=Status::Failed(Issue::Launch);}
                else{self.details=Details::missing(Issue::Launch);}
            }
            Err(TryRecvError::Empty)=>return,
        }
        self.rx=None;
    }
    #[cfg(windows)]
    fn apply(&mut self,result:Result<windows::Counters,Issue>){
        self.status=match result{
            Err(Issue::Canceled)=>Status::Canceled,
            Err(e)=>Status::Failed(e),
            Ok(c)=>if c.merge(&mut self.details){Status::Done}else{Status::Partial},
        };
    }
}

#[cfg(windows)]
use windows::inspect;

#[cfg(unix)]
fn trash_bytes(dir:&Path,dev:u64)->Reading{
    use std::os::unix::fs::MetadataExt;
    if !dir.is_absolute()||std::fs::symlink_metadata(dir).map_err(Issue::io)?.dev()!=dev{return Err(Issue::NotFound)}
    let start=std::time::Instant::now();
    let (t,_)=scan::background::measure(dir,||start.elapsed().as_secs()>4)
        .map_err(|_|if start.elapsed().as_secs()>4{Issue::Timeout}else{Issue::Incomplete})?;
    (t.at(0).skipped==0 && t.space.unavailable==0).then_some(t.space.allocated).ok_or(Issue::Incomplete)
}
#[cfg(target_os="linux")]
fn inspect(root:&Path)->Details{
    use std::{fs,os::unix::fs::MetadataExt,path::PathBuf};
    let mut d=Details::default();
    let meta=match fs::metadata(root){Ok(m)=>m,Err(e)=>return Details::missing(Issue::io(e))};
    let dev=meta.dev();
    d.reserve=Ok(scan::storage::scope(root).1);
    let home=std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p|p.is_absolute())
        .or_else(||crate::platform::home().map(|p|p.join(".local/share")));
    d.trash=home.ok_or(Issue::NotFound).and_then(|p|trash_bytes(&p.join("Trash/files"),dev));
    // Inspect only the current user's accessible file descriptors. File
    // contents and process arguments are not read. Count each inode once.
    let proc=match fs::read_dir("/proc"){Ok(p)=>p,Err(e)=>{d.held=Err(Issue::io(e));return d}};
    let mut seen=std::collections::HashSet::new();
    let mut held=0u64;
    let start=std::time::Instant::now();
    let uid=unsafe{libc::geteuid()};
    for task in proc.flatten(){
        if !task.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit)
            || !task.metadata().is_ok_and(|m|m.uid()==uid){continue}
        let Ok(fds)=fs::read_dir(task.path().join("fd")) else{continue};
        for fd in fds.flatten(){
            if start.elapsed().as_secs()>=5{d.held=Err(Issue::Timeout);return d}
            let Ok(m)=fs::metadata(fd.path()) else{continue};
            if m.dev()==dev && m.is_file() && m.nlink()==0 && seen.insert(m.ino()){
                held=held.saturating_add(m.blocks().saturating_mul(512));
            }
        }
    }
    d.held=Ok(held);d
}
#[cfg(target_os="macos")]
fn inspect(root:&Path)->Details{
    use std::{fs,os::unix::fs::MetadataExt,process::Command};
    use plist::Value;
    let mut d=Details::default();
    let m=match fs::metadata(root){Ok(m)=>m,Err(e)=>return Details::missing(Issue::io(e))};
    d.trash=crate::platform::home().ok_or(Issue::NotFound).and_then(|p|trash_bytes(&p.join(".Trash"),m.dev()));
    d.reserve=Ok(scan::storage::scope(root).1);
    d.snapshot_count=Err(Issue::Unsupported);d.shared=Err(Issue::Unsupported);
    let mut mount=root;
    while let Some(p)=mount.parent(){
        if !fs::metadata(p).is_ok_and(|parent|parent.dev()==m.dev()){break}
        mount=p;
    }
    let run=|args:&[&str],path:&Path|->Option<Value>{
        let out=Command::new("/usr/sbin/diskutil").args(args).arg(path).output().ok()?;
        if !out.status.success()||out.stdout.len()>16*1024*1024{return None}
        Value::from_reader_xml(out.stdout.as_slice()).ok()
    };
    let Some(info)=run(&["info","-plist"],mount) else{d.snapshot_count=Err(Issue::Failed);d.shared=Err(Issue::Failed);return d};
    let Some(dict)=info.as_dictionary() else{return d};
    let Some(id)=dict.get("DeviceIdentifier").and_then(Value::as_string) else{return d};
    let device=Path::new(id);
    d.snapshot_count=run(&["apfs","listSnapshots","-plist"],device).and_then(|v|
        Some(v.as_dictionary()?.get("Snapshots")?.as_array()?.len() as u64)).ok_or(Issue::Failed);
    let Some(container)=dict.get("APFSContainerReference").and_then(Value::as_string) else{return d};
    d.shared=(||{
        let list=run(&["apfs","list","-plist"],Path::new(container))?;
        let volumes=list.as_dictionary()?.get("Containers")?.as_array()?.first()?.as_dictionary()?.get("Volumes")?.as_array()?;
        let (mut sum,mut found)=(0u64,false);
        for volume in volumes {
            let item=volume.as_dictionary()?;
            if item.get("DeviceIdentifier")?.as_string()?==id{found=true;continue}
            sum=sum.checked_add(item.get("CapacityInUse")?.as_unsigned_integer()?)?;
        }
        found.then_some(sum)
    })().ok_or(Issue::Incomplete);
    d
}

#[cfg(test)]
mod tests{
    #[cfg(target_os="linux")]
    #[test]
    fn deleted_file_on_same_volume_is_counted_once(){
        use std::{fs,io::Write,os::unix::fs::MetadataExt};
        let root=crate::tests::fixture("held");
        let p=root.join("temp");
        let mut file=fs::File::create(&p).unwrap();
        file.write_all(&vec![1u8;1_048_576]).unwrap();file.sync_all().unwrap();
        let second=file.try_clone().unwrap();fs::remove_file(p).unwrap();
        let bytes=file.metadata().unwrap().blocks()*512;
        assert!(super::inspect(&root).held.unwrap()>=bytes);
        drop((file,second));fs::remove_dir(root).unwrap();
    }
}


