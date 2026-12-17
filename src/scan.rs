//! Parallel, metadata-only scan. Every directory is appended in one contiguous
//! range, so parent indices are always smaller than the child indices.
pub mod background;
#[cfg(windows)]
pub(crate) mod directory;
#[cfg(windows)]
pub(crate) mod ntfs;
pub(crate) mod storage;
mod accounting;
pub use accounting::Space;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    collections::hash_map::DefaultHasher,ffi::{OsStr,OsString},fs,
    hash::{Hash,Hasher},
    path::{Path,PathBuf},sync::{Arc,Condvar,Mutex,atomic::{AtomicU64,AtomicBool,Ordering::*}},
    time::{Instant,SystemTime,UNIX_EPOCH}
};
pub type Id=u32;
pub const DAY:u64=86400;
const DIR:u32=16;
const PROTECTED:u32=0x4|0x400|0x1000|0x40000|0x400000;
pub fn now()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
pub fn digest<T:Hash+?Sized>(v:&T)->u64{let mut h=DefaultHasher::new();v.hash(&mut h);h.finish()}
pub fn age(m:u64)->u64{if m==0{0}else{now().saturating_sub(m)/DAY}}
pub fn size(n:u64)->String{
    let mut x=n as f64;
    let mut i=0;
    while x>=1000.&&i<4{x/=1000.;i+=1}
    let s=if i==0||x>=100.{format!("{x:.0}")}else if x>=10.{format!("{x:.1}")}else{format!("{x:.2}")};
    format!("{} {}",crate::lang::decimal(&s),["B","KB","MB","GB","TB"][i])
}
pub fn kind(name:&OsStr)->u8{
    if name.len()>42{return 0}
    classify(&name.to_string_lossy().to_ascii_lowercase())
}
fn classify(lower:&str)->u8{
    match lower{
        "node_modules"=>1,"target"=>2,".venv"|"venv"=>3,"__pycache__"|".pytest_cache"|".ruff_cache"=>4,
        ".next"|".nuxt"|".turbo"=>5,".gradle"|".parcel-cache"|".dart_tool"=>6,
        "docker"|"dockerdesktop"=>7,_=>0
    }
}
pub fn typename(kind:u8)->&'static str{match kind{
    1=>tr!(Node),2=>tr!(BuildDir),3=>tr!(Env),
    4=>tr!(Py),5=>tr!(WebBuild),6=>tr!(Tools),7=>tr!(Docker),_=>tr!(Folder)
}}
#[derive(Debug,Clone)]
pub struct Node {
    pub name:OsString,pub parent:Id,pub start:Id,pub end:Id,pub bytes:u64,pub files:u32,
    /// Unix seconds, or zero when absent/out of range. Fits the existing
    /// 64-bit node padding. Never part of change signatures or saved history.
    pub accessed:u32,
    pub modified:u64,pub sig:u64,pub skipped:u32,pub attr:u32,pub cache:u8,pub guarded:bool
}
impl Node{
    #[cfg(windows)]
    pub fn new(name:OsString,parent:Id,meta:&fs::Metadata)->Self{
        Self::windows(name,parent,meta.file_attributes(),meta.file_size(),
            meta.creation_time(),meta.last_write_time(),meta.last_access_time())
    }

    #[cfg(windows)]
    pub(crate) fn windows(name:OsString,parent:Id,attr:u32,len:u64,created:u64,written:u64,read:u64)->Self{
        let dir=attr&DIR!=0;
        let modified=written.saturating_sub(116444736000000000)/10_000_000;
        let accessed=u32::try_from(read.saturating_sub(116444736000000000)/10_000_000).unwrap_or(0);
        // NTFS parent directory listings can lag a directory handle's last write
        // time. Compare directory identity, attributes and the complete subtree;
        // keep file sizes and file write times at their original precision.
        let sig=digest(&(&name,if dir{0}else{len},created,if dir{0}else{written},attr));
        Self::entry(name,parent,attr,len,modified,accessed,sig)
    }

    #[cfg(unix)]
    pub fn new(name:OsString,parent:Id,meta:&fs::Metadata)->Self{
        let dir=meta.is_dir();
        // Keep the on-disk directory bit portable. POSIX mode bits do not
        // correspond to NTFS attributes and cannot be substituted for them.
        let attr=(if dir {DIR}else{0}) | if name.to_str().is_none() || (!dir && !meta.is_file()) {4}else{0};
        let modified=meta.mtime().max(0) as u64;
        let accessed=u32::try_from(meta.atime()).unwrap_or(0);
        let sig=digest(&(&name,meta.dev(),meta.ino(),meta.mode(),meta.uid(),meta.gid(),
            meta.nlink(),meta.len(),meta.mtime(),meta.mtime_nsec(),meta.ctime(),meta.ctime_nsec()));
        Self::entry(name,parent,attr,meta.len(),modified,accessed,sig)
    }

    fn entry(name:OsString,parent:Id,attr:u32,len:u64,modified:u64,accessed:u32,sig:u64)->Self{
        let dir=attr&DIR!=0;
        // Carry only a local guard bit. Tree::finish propagates it to every parent.
        let guard=attr&PROTECTED!=0;
        // Handle ordinary files without allocating a lower-case copy of the name.
        let (cache,guarded)=if let Some(s)=name.to_str().filter(|n|n.is_ascii()){
            let mut word=[0u8;64];
            if s.len()<=word.len(){
                let v=&mut word[..s.len()];v.copy_from_slice(s.as_bytes());v.make_ascii_lowercase();
                let lower=std::str::from_utf8(v).unwrap();
                (if dir{classify(lower)}else{0},guard||crate::shell::reserved_component(lower)||crate::shell::reserved_leaf(lower))
            }else{ (0,guard) }
        }else{(0,guard)};
        Self{name,parent,start:0,end:0,bytes:if dir{0}else{len},files:(!dir)as u32,
            modified,accessed,sig,skipped:0,attr,cache,guarded}
    }
    pub fn dir(&self)->bool{self.attr&DIR!=0}
    pub fn alias(&self)->bool{self.guarded&&!self.dir()&&self.files==0&&self.bytes==0}
    pub fn children(&self)->std::ops::Range<u32>{self.start..self.end}
    pub fn old(&self)->bool{self.cache>0 && self.cache<7 && age(self.modified)>=30}
    pub fn title(&self)->String{self.name.to_string_lossy().into_owned()}
}
#[derive(Default)]
pub struct Progress {
    pub files:AtomicU64,pub bytes:AtomicU64,pub dirs:AtomicU64,pub skipped:AtomicU64,pub cancel:AtomicBool,
    /// Another part of the same scan has failed. This stops the workers too,
    /// while only `cancel` tells that the user asked for it.
    #[cfg(windows)] pub abort:AtomicBool,
}
#[cfg(windows)]
impl Progress{
    pub fn stopped(&self)->bool{self.cancel.load(Relaxed)||self.abort.load(Relaxed)}
}
#[derive(Clone,Copy,Eq,PartialEq,Debug,Default)]
pub enum Method {
    Automatic,
    #[default]
    Standard,
    Mft,
}

#[derive(Default)]
pub struct Tree {
    pub root:PathBuf,pub nodes:Vec<Node>,pub sample:bool,pub historical:bool,
    pub as_of:u64,pub elapsed:f32,pub space:Space,
    pub method:Method,
    /// Items that exist but could not be read, as sorted paths below the root.
    pub unreadable:Vec<PathBuf>,
    /// Optional volume-wide total. Never folded into the visible tree or history.
    pub admin_bytes:Option<u64>,
}
impl Tree{
    pub fn at(&self,id:Id)->&Node{&self.nodes[id as usize]}
    pub fn path(&self,mut id:Id)->PathBuf{
        let mut chain=Vec::new();
        while id!=0{let n=self.at(id);chain.push(&n.name);id=n.parent}
        let mut p=self.root.clone();for n in chain.into_iter().rev(){p.push(n)}
        p
    }
    pub fn contains(&self,ancestor:Id,mut id:Id)->bool{
        while id>ancestor {id=self.at(id).parent}
        ancestor==id
    }
    pub fn factories(&self,mut id:Id)->Vec<Id>{
        let mut result=Vec::new();let mut stack=vec![id];
        while let Some(k)=stack.pop(){
            id=k;
            for child in self.at(id).children(){
                let n=self.at(child);
                if n.cache>0{result.push(child)}else if n.dir(){stack.push(child)}
            }
        }
        result
    }
    pub fn top(&self,at:Id)->Vec<Id>{self.at(at).children().collect()}
    /// Follow the guard flags down one branch, without rescanning the disk.
    pub fn guarded_path(&self, id:Id) -> Option<String> {
        if self.sample || self.historical || id==0 || !self.at(id).guarded {return None}
        let mut current=id;
        let mut path=PathBuf::new();
        loop {
            let n=self.at(current);
            path.push(&n.name);
            let name=n.title().to_ascii_lowercase();
            if n.attr&PROTECTED!=0 || crate::shell::reserved_component(&name) ||
                crate::shell::reserved_leaf(&name) {break}
            let Some(child)=n.children().find(|&i| self.at(i).guarded) else {break};
            current=child;
        }
        Some(path.to_string_lossy().into_owned())
    }
    pub fn sort(&self,items:&mut[Id]){
        items.sort_unstable_by(|&a,&b|self.at(b).bytes.cmp(&self.at(a).bytes).then_with(||self.at(a).name.cmp(&self.at(b).name)));
    }
    fn finish(&mut self){
        for i in (1..self.nodes.len()).rev(){
            let (left,right)=self.nodes.split_at_mut(i);
            let child=&right[0];
            let p=&mut left[child.parent as usize];
            p.files=p.files.saturating_add(child.files);
            p.bytes=p.bytes.saturating_add(child.bytes);
            p.skipped=p.skipped.saturating_add(child.skipped);
            p.modified=p.modified.max(child.modified);
            p.guarded|=child.guarded;
            p.sig=p.sig.wrapping_add(digest(&(child.sig,&child.name,child.bytes,child.files)));
        }
    }
}
struct Work{nodes:Vec<Node>,stack:Vec<(Id,PathBuf)>,running:usize,space:Space,unreadable:Vec<PathBuf>}
#[cfg(windows)]
pub fn is_link(m:&fs::Metadata)->bool{m.file_attributes()&0x400!=0}
#[cfg(unix)]
pub fn is_link(m:&fs::Metadata)->bool{m.file_type().is_symlink()}

/// Ordinary Windows paths drop a trailing dot or space, so a folder named
/// "foo." would open its neighbour "foo". Open the verbatim form, in which
/// every name stays exactly as its parent folder lists it.
#[cfg(windows)]
pub(crate) fn exact(path:&Path)->PathBuf{
    use std::path::{Component,Prefix};
    let mut parts=path.components();
    let (Some(Component::Prefix(p)),Some(Component::RootDir))=(parts.next(),parts.next()) else{return path.to_owned()};
    let mut full=OsString::from(r"\\?\");
    match p.kind(){
        Prefix::Disk(drive)=>full.push(format!("{}:",drive as char)),
        // Network shares, and WSL folders, where such names are more common.
        Prefix::UNC(server,share)=>{full.push(r"UNC\");full.push(server);full.push(r"\");full.push(share);}
        _=>return path.to_owned(),
    }
    let mut root=true;
    for part in parts{
        let Component::Normal(name)=part else{return path.to_owned()};
        full.push(r"\");full.push(name);
        root=false;
    }
    if root{full.push(r"\");}
    full.into()
}
#[cfg(unix)]
pub(crate) fn exact(path:&Path)->&Path{path}

/// Other systems can store names on NTFS that no Windows path can express.
/// Joined to their folder, they would point at a different item.
#[cfg(windows)]
pub(crate) fn addressable(name:&OsStr)->bool{
    !name.as_encoded_bytes().iter().any(|b|matches!(b,b'/'|b'\\'|b':'))
}

/// One failed read ends a listing. Windows repeats the same error on every
/// later call, for example once a drive is unplugged, so waiting for the
/// iterator to finish could take forever. The rest counts as one omission.
fn next_entry<T>(entries:&mut impl Iterator<Item=std::io::Result<T>>,omitted:&mut u32,space:&mut Space)->Option<T>{
    entries.next()?.map_err(|e|{*omitted=omitted.saturating_add(1);space.failed(&e);}).ok()
}

/// A drive can recover from a failed read. Ask once more before a whole folder
/// is missing from the total.
fn read_folder(path:&Path)->std::io::Result<fs::ReadDir>{
    fs::read_dir(path).or_else(|e|if drive_error(&e){fs::read_dir(path)}else{Err(e)})
}

/// A folder that is protected, in use or gone says nothing about the drive.
/// These errors do: a bad sector, a damaged directory or a device that is no
/// longer there. The missing part can be large, so the user has to know.
#[cfg(windows)]
pub(crate) fn drive_error(e:&std::io::Error)->bool{
    matches!(e.raw_os_error(),Some(
        21|23|25|26|27|30|31| // not ready, CRC, seek, unknown format, sector not found, read fault, general failure
        55|433|483| // the device is gone or reports a hardware error
        1005|1006|1110|1112| // unrecognized or replaced volume, changed or missing medium
        1117|1127|1128|1167| // I/O device error, failed disk operation or reset, not connected
        1392|1393 // damaged file, directory or disk structure
    ))
}
#[cfg(unix)]
pub(crate) fn drive_error(e:&std::io::Error)->bool{
    // Linux reports a failed metadata checksum as EBADMSG and a damaged
    // file system as EUCLEAN, which other systems do not define. A server
    // that has gone away (ENOTCONN, ESTALE) is no failing drive.
    #[cfg(target_os="linux")]
    if matches!(e.raw_os_error(),Some(libc::EUCLEAN|libc::ENOMEDIUM|libc::EREMOTEIO)){return true}
    matches!(e.raw_os_error(),Some(libc::EIO|libc::ENXIO|libc::ENODEV|libc::EBADMSG))
}

/// Two scans can be compared whatever their worker order was.
fn below(root:&Path,paths:&[PathBuf])->Vec<PathBuf>{
    let mut list:Vec<_>=paths.iter().filter_map(|p|Some(p.strip_prefix(root).ok()?.to_owned())).collect();
    list.sort_unstable();
    list
}
fn skip(name:&OsStr,m:&fs::Metadata)->bool{
    if is_link(m) {return true}
    #[cfg(target_os="macos")]
    if std::os::macos::fs::MetadataExt::st_flags(m)&0x4000_0000!=0{return true}
    #[cfg(windows)]
    if m.file_attributes()&(0x1000|0x40000|0x400000)!=0 || !addressable(name) {return true}
    #[cfg(unix)]
    if !m.is_dir() && !m.is_file() {return true}
    m.is_dir()&&matches!(name.to_string_lossy().to_ascii_lowercase().as_str(),"$recycle.bin"|"system volume information")
}

#[cfg(unix)]
mod boundary;
pub fn workers(choice:usize,cpus:usize,battery:bool)->usize{
    if choice!=0{return choice.clamp(1,12)}
    if battery{(cpus/2).clamp(1,6)}else{(cpus*3/4).clamp(1,12)}
}
pub fn worker_count(choice:usize,battery:bool)->usize{
    workers(choice,std::thread::available_parallelism().map(|n|n.get()).unwrap_or(4),battery)
}
pub fn scan(root:&Path,progress:Arc<Progress>)->Result<Tree,String>{
    scan_with(root,progress,worker_count(0,false))
}
pub fn scan_with(root:&Path,progress:Arc<Progress>,threads:usize)->Result<Tree,String>{
    scan_observed(root,progress,threads,|_|{})
}
/// Watchers subscribe before enumerating each directory so that writes
/// concurrent with the traversal can trigger a follow-up measurement.
pub(crate) fn scan_observed(root:&Path,progress:Arc<Progress>,threads:usize,
    observe:impl Fn(&Path)+Sync)->Result<Tree,String>{
    let time=Instant::now();
    if root.components().any(|c|matches!(c,std::path::Component::ParentDir)){return Err(tr!(SelectPath).into())}
    let open_root=||fs::symlink_metadata(exact(root)).map_err(|e|format!("{} {e}",tr!(Unreadable)));
    let m=open_root()?;
    if !m.is_dir()||is_link(&m){return Err(tr!(SelectLocal).into())}
    #[cfg(unix)]
    let boundary=boundary::Boundary::new(root,&m)?;
    let first=Node::new(root.file_name().unwrap_or(root.as_os_str()).to_os_string(),0,&m);
    let links=accounting::Links::default();
    let locker=Mutex::new(Work{nodes:vec![first],stack:vec![(0,root.to_path_buf())],running:0,space:Space::default(),unreadable:vec![]});
    let ready=Condvar::new();
    let threads=threads.clamp(1,12);
    std::thread::scope(|scope|{
        for _ in 0..threads{
            scope.spawn(||loop{
                let (id,dir)={
                    let mut w=locker.lock().unwrap();
                    loop{
                        if progress.cancel.load(Relaxed){ready.notify_all();return}
                        if let Some(v)=w.stack.pop(){w.running+=1;break v}
                        if w.running==0{return}
                        w=ready.wait(w).unwrap();
                    }
                };
                let (mut omitted,mut count)=(0u32,0u64);
                let mut out=Vec::new();
                let mut subdirs=Vec::new();
                let mut space=Space::default();
                let mut unreadable=Vec::new();
                let at=exact(&dir);
                #[cfg(unix)]
                let ready_dir=boundary.check(&dir);
                #[cfg(windows)]
                let ready_dir=fs::symlink_metadata(&at).map(|m|m.is_dir()&&!is_link(&m));
                let listing=ready_dir.and_then(|ready|{
                    if !ready{return Err(std::io::ErrorKind::NotADirectory.into())}
                    observe(&dir);read_folder(&at)
                });
                match listing{Ok(mut entries)=>{
                    while let Some(entry)=next_entry(&mut entries,&mut omitted,&mut space){
                        if progress.cancel.load(Relaxed){break}
                        let name=entry.file_name();
                        let meta=match entry.metadata(){
                            Ok(meta)=>meta,
                            Err(e)=>{
                                #[cfg(unix)]
                                let e=boundary.own_error(&dir,&name,e);
                                space.unread(&e);unreadable.push(dir.join(&name));omitted+=1;continue
                            }
                        };
                        if skip(&name,&meta){space.excluded(Some(&meta));omitted+=1;continue}
                        #[cfg(unix)]
                        if !boundary.includes(&dir,&name,&meta){space.excluded(Some(&meta));omitted+=1;continue}
                        let mut n=Node::new(name,id,&meta);
                        if !n.dir() && space.include(&links,&dir,&mut n,&meta,out.len()){count+=1;}
                        if n.dir(){subdirs.push((out.len()as u32,dir.join(&n.name)));}
                        out.push(n);
                    }
                }Err(e)=>{space.unread(&e);unreadable.push(dir);omitted+=1;}}
                progress.dirs.fetch_add(1,Relaxed);progress.files.fetch_add(count,Relaxed);
                progress.bytes.fetch_add(space.unique(),Relaxed);progress.skipped.fetch_add(omitted as u64,Relaxed);
                let mut w=locker.lock().unwrap();
                w.running-=1;
                w.space.merge(space);
                w.unreadable.append(&mut unreadable);
                if w.nodes.len()+out.len()>10_000_000{progress.cancel.store(true,Relaxed);}
                if progress.cancel.load(Relaxed){ready.notify_all();return}
                let base=w.nodes.len()as u32;
                w.nodes[id as usize].start=base;w.nodes[id as usize].end=base+out.len()as u32;
                w.nodes[id as usize].skipped=omitted;
                let added=subdirs.len();w.stack.extend(subdirs.into_iter().map(|(i,p)|(base+i,p)));
                w.nodes.append(&mut out);
                if w.running==0||added>1{ready.notify_all();}else if added==1{ready.notify_one();}
            });
        }
    });
    if progress.cancel.load(Relaxed){return Err(tr!(ScanStopped).into())}
    // A drive that disappeared leaves only part of its contents behind.
    open_root()?;
    let work=locker.into_inner().unwrap();
    let mut tree=Tree{root:root.to_path_buf(),nodes:work.nodes,space:work.space,
        unreadable:below(root,&work.unreadable),..Default::default()};
    (tree.space.full_volume,tree.space.reserved)=storage::scope(root);
    tree.finish();
    links.finish_tree(&mut tree.nodes);
    tree.elapsed=time.elapsed().as_secs_f32();
    if tree.at(0).skipped!=0&&tree.at(0).end==tree.at(0).start{return Err(tr!(NoneReadable).into())}
    Ok(tree)
}
fn example_node(name:&str,parent:Id,bytes:u64,age:u64,dir:bool)->Node{
    let modified=now().saturating_sub(age*DAY);
    Node{name:name.into(),parent,bytes,files:if dir {(bytes/148_000).max(1)as u32}else{1},start:0,end:0,
        modified,accessed:u32::try_from(modified).unwrap_or(0),sig:0,guarded:false,attr:if dir{16}else{0},cache:kind(OsStr::new(name)),skipped:0}
}
pub fn demo()->Tree{
    let mut nodes=vec![example_node(tr!(Projects),0,0,0,true)];
    let major=[("node_modules",47200,193),(tr!(Archive),33200,258),(tr!(Photos),24400,15),(tr!(Games),17100,2),("target",15800,47),(tr!(Videos),14600,71),(tr!(Music),9000,23),(".venv",7200,2),(tr!(Design),6700,18),("Web",5100,2),(tr!(Documents),4000,28),(tr!(Models),3650,9),(".next",2600,37),(tr!(Records),2400,190),(tr!(Machine),19600,12),(tr!(Backup),11200,64),(tr!(Movie),6100,96)];
    for(n,b,d)in major{nodes.push(example_node(n,0,b*1_000_000,d,!n.trim_start_matches('.').contains('.')))}
    for i in 1..96{
        let label=[tr!(Builds),tr!(Library),tr!(Source),tr!(Texture),tr!(Scene),tr!(Project),tr!(Collection),tr!(Album)][(i%8)as usize];
        let file=i%7==3;let name=if file{format!("{}-{i:02}.{}",label.to_lowercase(),["zip","blend","psd","iso"][(i%4)as usize])}else{format!("{label} {i:02}")};
        nodes.push(example_node(&name,0,(5+(i*1739)%2200)*1_000_000,(i*41)%213,!file));
    }
    let count=nodes.len();
    nodes[0].start=1;nodes[0].end=count as u32;
    for i in 1..count{
        nodes[0].bytes+=nodes[i].bytes;nodes[0].files+=nodes[i].files;
        if !nodes[i].dir(){continue}
        let b=nodes[i].bytes;let d=age(nodes[i].modified);
        nodes[i].start=nodes.len()as u32;
        let packages=if nodes[i].cache==1{[".cache.tar","chromium.pak","electron.zip","native.node","assets.dat","index.bin"]}else{["main.pak","data.bin","video.mp4","catalog.db","sample.zip",tr!(Readme)]};
        for (j,key)in packages.iter().enumerate(){
            nodes.push(example_node(key,i as u32,b/100*[39,23,17,11,7,3][j],d+j as u64,false))
        }
        nodes[i].end=nodes.len()as u32;
    }
    let root=PathBuf::from(if cfg!(windows){r"C:\"}else{"/"}).join(tr!(Projects));
    let space=Space::sample(nodes[0].bytes);
    Tree{root,nodes,sample:true,space,..Default::default()}
}
pub fn human_age(s:u64)->String{crate::lang::ago(age(s))}
pub fn flags_unsafe(n:&Node)->bool{n.guarded||n.skipped!=0||n.attr&PROTECTED!=0||n.cache==7}

#[test]
fn access_time_matches_metadata_and_fits_the_existing_node_budget() {
    let path=std::env::current_exe().unwrap();
    let meta=fs::metadata(&path).unwrap();
    let node=Node::new(path.file_name().unwrap().to_owned(),0,&meta);
    let expected=meta.accessed().ok().and_then(|time|time.duration_since(UNIX_EPOCH).ok())
        .and_then(|elapsed|u32::try_from(elapsed.as_secs()).ok()).unwrap_or(0);
    assert_eq!(node.accessed,expected);
    #[cfg(target_pointer_width="64")]
    {
        // OsString is larger on Windows. Compare with the pre-access field
        // budget on this target rather than assuming a Unix string layout.
        type PriorFields=(OsString,[u64;3],[u32;6],u8,bool);
        assert!(std::mem::size_of::<Node>()<=std::mem::size_of::<PriorFields>());
    }
}

#[cfg(test)]
mod listing_tests{
    use super::*;
    use crate::tests::fixture;

    #[test]
    fn a_listing_error_that_never_ends_counts_once(){
        // FindNextFileW repeats its error for as long as it is called.
        let mut entries=[Ok(1),Ok(2)].into_iter()
            .chain(std::iter::repeat_with(||Err(std::io::Error::from_raw_os_error(1167))));
        let (mut seen,mut omitted,mut space)=(vec![],0,Space::default());
        while let Some(n)=next_entry(&mut entries,&mut omitted,&mut space){seen.push(n);}
        assert_eq!((seen,omitted),(vec![1,2],1));
        #[cfg(windows)] // 1167 is a Windows code for a disconnected device.
        assert_eq!((space.drive_errors,space.known_skips),(1,0));
    }

    #[test]
    fn a_failing_drive_is_told_apart_from_a_protected_folder(){
        use std::io::{Error,ErrorKind};
        #[cfg(windows)]
        let (drive,folder)=([21,23,31,1117,1167,1392,1393],[2,3,5,32,267,1450,1920]);
        #[cfg(unix)]
        let (drive,folder)=([libc::EIO,libc::ENXIO,libc::ENODEV,libc::EBADMSG],
            [libc::EACCES,libc::EPERM,libc::ENOENT,libc::ENOTDIR,libc::ENOTCONN,libc::ESTALE]);
        for code in drive{assert!(drive_error(&Error::from_raw_os_error(code)),"{code}");}
        for code in folder{assert!(!drive_error(&Error::from_raw_os_error(code)),"{code}");}
        assert!(!drive_error(&ErrorKind::NotADirectory.into()));
        // Both leave a known gap. Only one of them is a warning sign.
        let mut space=Space::default();
        space.unread(&Error::from_raw_os_error(folder[0]));
        assert_eq!((space.known_skips,space.drive_errors),(1,0));
        space.unread(&Error::from_raw_os_error(drive[0]));
        assert_eq!((space.known_skips,space.drive_errors),(2,1));
        let mut sum=space;sum.merge(space);
        assert_eq!((sum.known_skips,sum.drive_errors),(4,2));
    }

    #[test]
    fn a_root_that_disappears_is_an_error_and_not_a_smaller_result(){
        let base=fixture("vanish");
        let root=base.join("drive");
        fs::create_dir_all(root.join("later")).unwrap();
        fs::write(root.join("first.bin"),b"12345").unwrap();
        let result=scan_observed(&root,Arc::default(),1,|dir|{
            if dir.ends_with("later"){fs::rename(&root,base.join("unplugged")).unwrap();}
        });
        assert!(result.is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn exact_paths_keep_names_and_leave_other_paths_alone(){
        for (path,expected) in [(r"C:\",r"\\?\C:\"),(r"D:/a/b. ",r"\\?\D:\a\b. "),(r"C:\x\nul.",r"\\?\C:\x\nul."),
            (r"\\server\share",r"\\?\UNC\server\share\"),(r"\\wsl.localhost\Ubuntu\a\b.",r"\\?\UNC\wsl.localhost\Ubuntu\a\b."),
            (r"C:\a\..\b",r"C:\a\..\b"),(r"C:a",r"C:a"),(r"\\?\C:\a.",r"\\?\C:\a."),(r"\\.\C:\a.",r"\\.\C:\a.")]{
            assert_eq!(exact(Path::new(path)),Path::new(expected));
        }
        let root=fixture("names");
        let meta=fs::metadata(&root).unwrap();
        for name in ["a:b",r"a\b","a/b","C:"]{assert!(skip(OsStr::new(name),&meta),"{name}");}
        for name in ["a.b","a. ","İ"]{assert!(!skip(OsStr::new(name),&meta),"{name}");}
        fs::remove_dir(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn folders_that_differ_only_by_a_trailing_dot_or_space_stay_apart(){
        let root=fixture("trailing");
        let odd=["same.","same ","same.."].map(|n|exact(&root.join(n)));
        fs::create_dir(root.join("same")).unwrap();
        fs::write(root.join("same").join("data.bin"),vec![1;1000]).unwrap();
        for (i,dir) in odd.iter().enumerate(){
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("file.txt."),vec![2;i+1]).unwrap();
        }
        let full=scan_with(&root,Arc::default(),2).unwrap();
        let (brief,_)=background::measure(&root,||false).unwrap();
        for tree in [&full,&brief]{
            assert_eq!((tree.at(0).files,tree.at(0).bytes,tree.at(0).skipped),(4,1006,0));
            assert_eq!(tree.space.unavailable,0);
            for (name,size) in [("same",1000),("same.",1),("same ",2),("same..",3)]{
                assert_eq!(tree.nodes.iter().find(|n|n.name==name).unwrap().bytes,size,"{name:?}");
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}
