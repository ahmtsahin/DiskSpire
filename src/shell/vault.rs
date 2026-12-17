//! Verified local undo copies. Keep the system trash separate from the
//! explicitly confirmed management of copies inside the vault.
use super::Item;
use crate::{history, scan};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

mod archive;
mod location;
mod management;
pub use management::{Command,Panel,Prompt};
use management::Partial;

pub const LIMITS: [u64; 5] = [1, 5, 10, 25, 50];
pub const PAGE: usize = 5;
const GB: u64 = 1_000_000_000;
const DEFAULT_LIMIT: u64 = 5 * GB;
const DAYS: u64 = 30;
const RESERVE: u64 = 64 * 1024 * 1024;
const FOLDER: &str = "vault-v1";
const CONFIG: &str = "quota.txt";

fn invalid() -> String { tr!(VaultInvalid).into() }
fn full() -> String { tr!(VaultFull).into() }
fn disk(err: io::Error) -> String {
    if err.kind() == io::ErrorKind::StorageFull {full()} else {invalid()}
}
fn default_dir() -> Option<PathBuf> {
    let path=history::base()?.parent()?.join(FOLDER);
    path.is_absolute().then_some(path)
}
fn active()->Result<PathBuf,String>{
    location::resolve(&default_dir().ok_or_else(invalid)?)
}

// Keep file I/O out of per-frame eligibility and of the archive parser.
// The final handoff always re-resolves the location under the location lock.
type Current=Option<(PathBuf,Option<PathBuf>)>;
static CURRENT:std::sync::Mutex<Current>=std::sync::Mutex::new(None);
fn refresh_location(){
    if let Some(dir)=default_dir(){
        let current=location::configured(&dir).ok();
        *CURRENT.lock().unwrap()=Some((dir,current));
    }
}

/// Prevent cleanup of the vault itself, a parent of the vault or its contents.
pub(super) fn managed(path:&Path)->bool{
    fn overlaps(dir:&Path,path:&Path)->bool{
        #[cfg(windows)]
        return dir.components().zip(path.components()).all(|(a,b)|a.as_os_str().eq_ignore_ascii_case(b.as_os_str()));
        #[cfg(unix)]
        return dir.starts_with(path) || path.starts_with(dir);
    }
    // A disconnected vault can reappear under a different drive letter.
    // Never let its files become ordinary cleanup candidates.
    if path.iter().any(|c|c.eq_ignore_ascii_case(std::ffi::OsStr::new("DiskSpire-Vault"))){return true}
    let Some(dir)=default_dir() else{return true};
    if overlaps(dir.parent().unwrap_or(&dir),path){return true}
    if CURRENT.lock().unwrap().as_ref().is_none_or(|(p,_)|p!=&dir){refresh_location();}
    CURRENT.lock().unwrap().as_ref().and_then(|(_,p)|p.as_ref()).is_none_or(|p|overlaps(p,path))
}

/// Keep Windows calls that consume raw UTF-16 paths independent of MAX_PATH
/// and the process manifest. Only ordinary absolute local disk paths are
/// accepted, as in validate_path. Rebuild the components so the verbatim
/// spelling never contains forward slashes or relative parent segments.
#[cfg(windows)]
fn extended(path:&Path)->Result<Vec<u16>,String>{
    use std::{os::windows::ffi::OsStrExt,path::{Component,Prefix}};
    let mut parts=path.components();
    let Some(Component::Prefix(prefix))=parts.next() else{return Err(invalid())};
    let Prefix::Disk(letter)=prefix.kind() else{return Err(invalid())};
    if parts.next()!=Some(Component::RootDir){return Err(invalid())}
    let mut value:Vec<u16>=format!(r"\\?\{}:\",letter as char).encode_utf16().collect();
    for (i,part) in parts.enumerate(){
        let Component::Normal(name)=part else{return Err(invalid())};
        if i>0{value.push(92)}
        value.extend(name.encode_wide());
        if matches!(value.last().copied(),Some(32|46)){return Err(invalid())}
    }
    if value.contains(&0)||value[6..].contains(&58)||value.len()>=32_767{return Err(invalid())}
    value.push(0);Ok(value)
}

#[cfg(windows)]
fn capacity(path:&Path)->(u64,u64){
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let Ok(path)=extended(path) else{return (0,0)};
    let (mut free,mut total)=(0,0);
    // SAFETY: the input lives through the call and both outputs are writable.
    if unsafe{GetDiskFreeSpaceExW(path.as_ptr(),&mut free,&mut total,std::ptr::null_mut())}==0{
        return (0,0)
    }
    (total,free)
}
#[cfg(unix)]
fn capacity(path:&Path)->(u64,u64){super::capacity(path)}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Entry {
    path:PathBuf,
    pub original:PathBuf,
    pub time:u64,
    pub bytes:u64,
    pub files:u32,
    nodes:u32,
    len:u64,
    digest:[u8;32],
}
impl Entry {
    fn expired_at(&self,now:u64)->bool { now.saturating_sub(self.time)>DAYS*scan::DAY }
    pub fn expired(&self)->bool { self.expired_at(scan::now()) }
}

fn new_file(path:&Path)->io::Result<File>{
    let mut opts=OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    opts.open(path)
}

fn mkdir(path:&Path)->io::Result<()>{
    #[cfg(unix)]
    return fs::DirBuilder::new().mode(0o700).create(path);
    #[cfg(windows)]
    return fs::create_dir(path);
}

/// Never prune or write through symlinks, including a substituted parent.
fn safe_parents(dir:&Path)->Result<(),String>{
    if !dir.is_absolute() || dir.components().any(|c|matches!(c,std::path::Component::ParentDir)){
        return Err(invalid())
    }
    for p in dir.ancestors(){
        #[cfg(target_os="macos")]
        if (p==Path::new("/var")||p==Path::new("/tmp")) &&
            fs::canonicalize(p).is_ok_and(|t|t==Path::new("/private").join(p.file_name().unwrap())){
            continue
        }
        match fs::symlink_metadata(p){
            Ok(m) if !m.is_dir() || scan::is_link(&m)=>return Err(invalid()),
            Ok(_)=>{},
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
            Err(_)=>return Err(invalid()),
        }
    }
    Ok(())
}
fn check_dir(dir:&Path)->Result<(),String>{
    safe_parents(dir)?;
    let m=fs::symlink_metadata(dir).map_err(disk)?;
    if !m.is_dir() || scan::is_link(&m) {return Err(invalid())}
    #[cfg(unix)]
    if m.uid()!=unsafe{libc::geteuid()} || m.mode()&0o077!=0{return Err(invalid())}
    Ok(())
}

fn file_options()->OpenOptions{
    let mut opts=OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    opts.mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_NO_RECALL,FILE_FLAG_OPEN_REPARSE_POINT};
        opts.custom_flags(FILE_FLAG_OPEN_NO_RECALL|FILE_FLAG_OPEN_REPARSE_POINT);
    }
    opts
}
fn regular(path:&Path)->Result<File,String>{
    let m=fs::symlink_metadata(path).map_err(disk)?;
    if !m.is_file() || scan::is_link(&m){return Err(invalid())}
    let file=file_options().open(path).map_err(disk)?;
    let meta=file.metadata().map_err(disk)?;
    if !meta.is_file() || scan::is_link(&meta){return Err(invalid())}
    #[cfg(unix)]
    if meta.uid()!=unsafe{libc::geteuid()} || meta.nlink()!=1{return Err(invalid())}
    Ok(file)
}

fn lock(dir:&Path)->Result<File,String>{
    safe_parents(dir)?;
    let mut maker=fs::DirBuilder::new();
    #[cfg(unix)]
    maker.mode(0o700);
    maker.recursive(true).create(dir).map_err(disk)?;
    check_dir(dir)?;
    let path=dir.join("vault.lock");
    if fs::symlink_metadata(&path).is_ok(){regular(&path)?;}
    let file=file_options().write(true).create(true).truncate(false).open(path).map_err(disk)?;
    file.try_lock().map_err(|_|invalid())?;
    Ok(file)
}

fn unique()->String{
    let tick=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
    format!("{}-{tick}-{}",std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed))
}

fn set_limit(dir:&Path,bytes:u64)->Result<(),String>{
    let _guard=lock(dir)?;
    if !LIMITS.into_iter().any(|g|g*GB==bytes){return Err(invalid())}
    if inventory(dir)?.used>bytes{return Err(full())}
    let tmp=dir.join(format!("{}.new",unique()));
    let mut file=new_file(&tmp).map_err(disk)?;
    let ok=writeln!(file,"{bytes}").and_then(|_|file.sync_all());
    drop(file);
    let result=ok.and_then(|_|fs::rename(&tmp,dir.join(CONFIG)));
    if result.is_err(){let _=fs::remove_file(tmp);}
    result.map_err(disk)
}

fn inventory(dir:&Path)->Result<Panel,String>{
    let mut panel=Panel{limit:DEFAULT_LIMIT,dir:dir.to_owned(),..Panel::default()};
    if matches!(fs::symlink_metadata(dir),Err(e) if e.kind()==io::ErrorKind::NotFound){return Ok(panel)}
    check_dir(dir)?;
    for item in fs::read_dir(dir).map_err(disk)?{
        let item=item.map_err(disk)?;
        let p=item.path();
        if item.file_name()==CONFIG {
            let mut s=String::new();
            regular(&p)?.take(48).read_to_string(&mut s).map_err(disk)?;
            let bytes=s.trim().parse::<u64>().map_err(|_|invalid())?;
            if !LIMITS.into_iter().any(|g|g*GB==bytes){return Err(invalid())}
            panel.limit=bytes;
        }else if p.extension().is_some_and(|ext|ext=="dsv"||ext=="new"){
            let m=fs::symlink_metadata(&p).map_err(disk)?;
            if !m.is_file() || scan::is_link(&m){panel.message=invalid();continue}
            panel.used=panel.used.saturating_add(m.len());
            if p.extension().is_some_and(|ext|ext=="new"){
                match Partial::read(&p){
                    Ok(row)=>panel.pending.push(row),
                    Err(e)=>panel.message=e,
                }
            }else{
                match archive::entry(&p){
                    Ok(row)=>panel.entries.push(row),
                    Err(e)=>panel.message=e,
                }
            }
        }
    }
    panel.entries.sort_unstable_by(|a,b|b.time.cmp(&a.time).then_with(||b.path.cmp(&a.path)));
    Ok(panel)
}

#[derive(Debug)]
pub enum Failure {
    /// The vault, the preflight or the last check before the trash request
    /// failed. The system trash was never called and the scan is still valid.
    Before(String),
    /// The system trash was invoked. Some originals may have moved.
    After(String),
}

/// A specific file and its verified archive contents, including the SHA-256 digest.
#[derive(Debug,PartialEq,Eq)]
struct Fresh { row:Entry, identity:(u64,u64) }
impl Fresh{
    fn unchanged(&self,dir:&Path)->bool{
        let p=&self.row.path;
        p.parent()==Some(dir) && check_dir(dir).is_ok() &&
            super::metadata_identity(p).is_ok_and(|(m,id)|
                id==self.identity && m.is_file() && !scan::is_link(&m) && m.len()==self.row.len)
    }
}

#[derive(Default,Debug)]
struct Expiry{
    quota:u64,
    allocated:u64,
    verified:Vec<Fresh>,
}

/// One confirmed estimate. Only these backups may be pruned, in this vault.
pub struct Reviewed {
    dir:PathBuf,
    expired:Vec<Fresh>,
    approved:Vec<Item>,
}

/// Keep the ledger size (quota) separate from the allocation actually
/// released by deleting the files. Both preflight and the confirmed action
/// verify the full contents, without relying on an old UI decision.
fn verified_expiry<'a>(dir:&Path,entries:impl IntoIterator<Item=&'a Entry>,running:impl Fn()->bool)->Option<Expiry>{
    let mut result=Expiry::default();
    for row in entries.into_iter().filter(|row|row.expired()){
        if !running(){return None}
        let Ok((meta,identity))=super::metadata_identity(&row.path) else{continue};
        let fresh=Fresh{row:row.clone(),identity};
        if !fresh.unchanged(dir)||archive::verified_while(row,&running).is_err(){continue}
        if !fresh.unchanged(dir){continue}
        result.quota=result.quota.saturating_add(row.len);
        if let Some(size)=row.path.file_name().and_then(|name|scan::storage::details(dir,name,&meta))
            .filter(|details|details.link.is_none()).and_then(|d|d.allocation){
            result.allocated=result.allocated.saturating_add(size);
        }
        result.verified.push(fresh);
    }
    running().then_some(result)
}

/// Only called on a confirmed trash operation. No expiry runs on app start,
/// opening the read-only list, restoring, or changing the storage limit.
fn backup(dir:&Path,items:&[Item],approved:&[Fresh])->Result<Vec<Fresh>,String>{
    if items.is_empty(){return Err(tr!(NoSelection).into())}
    for item in items{
        if managed(&item.path)||item.path.starts_with(dir)||dir.starts_with(&item.path){
            return Err(tr!(Unsafe).into())
        }
    }
    super::recheck(items)?;
    let mut panel=inventory(dir)?;
    let required=items.iter().fold(0u64,|sum,i|sum.saturating_add(i.bytes));
    // Recompute space under the lock without expanding the review to include
    // newly expired files. Verify the entire set before deleting the first one.
    let expired=verified_expiry(dir,approved.iter().map(|f|&f.row),||true).ok_or_else(invalid)?;
    if expired.verified!=approved{return Err(tr!(Recheck).into())}
    let projected_free=capacity(dir).1.saturating_add(expired.allocated).saturating_sub(RESERVE);
    let quota=panel.limit.saturating_sub(panel.used.saturating_sub(expired.quota));
    if required>projected_free.min(quota){return Err(full())}
    for copy in expired.verified{
        if !copy.unchanged(dir)||archive::entry(&copy.row.path)?!=copy.row{return Err(invalid())}
        fs::remove_file(&copy.row.path).map_err(disk)?;
        panel.used=panel.used.saturating_sub(copy.row.len);
    }
    let free=capacity(dir).1.saturating_sub(RESERVE);
    let mut left=panel.limit.saturating_sub(panel.used).min(free);
    if required>left{return Err(full())}
    let mut pending=Vec::new();
    for item in items{
        let staged=archive::pack(dir,item,left)?;
        left-=staged.len;
        pending.push(staged);
    }
    super::recheck(items)?;
    let mut created=Vec::with_capacity(pending.len());
    for file in pending{
        let (_,identity)=super::metadata_identity(&file.path)?;
        let mut row=archive::entry(&file.path)?;
        row.path=file.path.with_extension("dsv");
        archive::publish(&file.path,&row.path)?;
        let fresh=Fresh{row,identity};
        if !fresh.unchanged(dir){return Err(invalid())}
        created.push(fresh);
    }
    #[cfg(unix)]
    File::open(dir).and_then(|f|f.sync_all()).map_err(disk)?;
    Ok(created)
}

fn dispatch_with(dir:&Path,items:&[Item],approved:&[Fresh],dispatch:impl FnOnce()->Result<(),Failure>)->Result<(),Failure>{
    let _guard=lock(dir).map_err(Failure::Before)?;
    let created=backup(dir,items,approved).map_err(Failure::Before)?;
    if let Err(failure)=dispatch(){
        // A cancelled or rejected request should not fill the vault on every
        // retry. Retain the whole batch if even one original moved or changed,
        // or we cannot positively identify and verify all our new archives.
        if super::recheck(items).is_ok() &&
            created.iter().all(|f|f.unchanged(dir)&&archive::verified(&f.row).is_ok()) &&
            super::recheck(items).is_ok(){
            for f in &created {
                if !f.unchanged(dir) || fs::remove_file(&f.row.path).is_err(){break}
            }
        }
        return Err(failure)
    }
    Ok(())
}

pub fn recycle(items:&[Item],owner:isize,reviewed:&Reviewed)->Result<(),Failure>{
    if items.is_empty() || items!=reviewed.approved.as_slice(){
        return Err(Failure::Before(tr!(Recheck).into()))
    }
    let default=default_dir().ok_or_else(||Failure::Before(invalid()))?;
    let _location=location::guard(&default).map_err(Failure::Before)?;
    let dir=active().map_err(Failure::Before)?;
    if dir!=reviewed.dir{return Err(Failure::Before(tr!(Recheck).into()))}
    refresh_location();
    dispatch_with(&dir,items,&reviewed.expired,||super::recycle(items,owner))
}

fn restore(dir:&Path,row:&Entry)->Result<PathBuf,String>{
    let _guard=lock(dir)?;
    if row.path.parent()!=Some(dir) || managed(&row.original) ||
        row.original.starts_with(dir)||dir.starts_with(&row.original){return Err(invalid())}
    let parent=row.original.parent().ok_or_else(invalid)?;
    safe_parents(parent)?;
    if !matches!(fs::symlink_metadata(&row.original),Err(e) if e.kind()==io::ErrorKind::NotFound){
        return Err(tr!(VaultConflict).into())
    }
    if !parent.is_dir(){return Err(tr!(PathChanged).into())}
    if capacity(parent).1<row.bytes.saturating_add(RESERVE){return Err(full())}
    archive::restore(row,parent)?;
    Ok(parent.to_owned())
}

#[cfg(test)]
mod tests;
