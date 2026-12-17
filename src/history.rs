//! Local snapshots. DSC1 readers can still read the original fixed prefix;
//! the optional trailing index distinguishes a complete folder from a top-N
//! sample and keeps stable IDs separate from the live cleanup signatures.
use crate::scan::*;
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
#[cfg(windows)]
use std::os::windows::{fs::OpenOptionsExt, ffi::{OsStrExt, OsStringExt}};
#[cfg(unix)]
use std::os::unix::{fs::{DirBuilderExt,OpenOptionsExt}, ffi::{OsStrExt,OsStringExt}};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::FILETIME,
    Storage::FileSystem::{MoveFileW, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_OPEN_NO_RECALL},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

pub const MAX: usize = 512;
const LIMIT_BYTES: u64 = 2_000_000;
const TRAILER: &[u8; 4] = b"IDX1";
const SUMMARY: &[u8; 4] = b"SUM1";
const SUMMARY_LEN: usize = 12;
// Optional, checksummed volume reading between IDX1's IDs and its checksum.
// The original DSC1 prefix and the fast SUM1 timeline footer stay unchanged.
const VOLUME_LEN: usize = 4 + 5 * 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Volume {
    pub id: u64,
    pub total: u64,
    pub free: u64,
}

impl Volume {
    pub(crate) fn at(root:&Path,(total,free):(u64,u64))->Option<Self> {
        if total==0 || free>total { return None }
        Some(Self {id:volume_id(root)?,total,free})
    }

    fn write(self, data:&mut Vec<u8>, root:&Path, time:u64) {
        let len=(data.len()+VOLUME_LEN+8+SUMMARY_LEN) as u64;
        data.extend(b"VOL1");
        for n in [time,self.id,self.total,self.free,digest(&(root,time,self.id,self.total,self.free,len))] {
            data.extend(n.to_le_bytes());
        }
    }
}

#[cfg(unix)]
fn volume_id(root:&Path)->Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let m=fs::symlink_metadata(root).ok()?;
    m.is_dir().then(||digest(&m.dev()))
}

#[cfg(windows)]
fn volume_id(root:&Path)->Option<u64> {
    use std::{os::windows::io::AsRawHandle,ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeInformationByHandleW, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
    };
    let dir=fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_OPEN_NO_RECALL)
        .open(root).ok()?;
    let meta=dir.metadata().ok()?;
    if !meta.is_dir() || is_link(&meta) {return None}
    let mut serial=0;
    // SAFETY: dir owns the handle, serial is writable, all other outputs are optional.
    let ok=unsafe {GetVolumeInformationByHandleW(dir.as_raw_handle(),null_mut(),0,&mut serial,
        null_mut(),null_mut(),null_mut(),0)};
    (ok!=0).then(||digest(&serial))
}

#[derive(Clone)]
pub struct Snap {
    pub time: u64,
    pub file: PathBuf,
}

/// Alert references include the publication suffix, so two snapshots saved
/// during the same second can be distinguished without trusting a file path.
#[derive(Clone,Copy,Debug)]
pub struct Saved {
    pub id:u64,
    pub volume:Option<Volume>,
}

impl Snap {
    pub fn id(&self)->Option<u64>{
        let (time,seq)=key(&self.file)?;
        time.checked_mul(1_000_000)?.checked_add(seq as u64)
    }
}

pub fn base() -> Option<PathBuf> {
    #[cfg(unix)]
    return crate::platform::data_dir().map(|p|p.join("history"));
    #[cfg(windows)]
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("DiskSpire").join("history"))
}

fn bucket(base: &Path, root: &Path) -> PathBuf {
    base.join(format!("{:016x}", digest(root)))
}

// The existing key is Unix seconds. A second writer may publish a scan within
// the same second. Give it a suffix without inventing a later wall-clock time.
fn key(p: &Path) -> Option<(u64, u32)> {
    if p.extension()? != "dsc" { return None }
    let stem = p.file_stem()?.to_str()?;
    let (t, seq) = match stem.split_once('-') {
        Some((t, n)) if n.len() == 6 && n.bytes().all(|b| b.is_ascii_digit()) => (t, n.parse().ok()?),
        Some(_) => return None,
        None => (stem, 0),
    };
    if !t.bytes().all(|b| b.is_ascii_digit()) { return None }
    Some((t.parse().ok()?, seq))
}

/// Read a whole directory. An error ends a listing early, and Windows repeats
/// it on every further call, so only a fresh listing can reach the rest. The
/// flag is false if no attempt came to the end. Then this is the longest one.
fn whole<T,I:Iterator<Item=io::Result<T>>>(mut open:impl FnMut()->io::Result<I>) -> (Vec<T>,bool) {
    let mut longest=Vec::new();
    for _ in 0..3 {
        let mut items=Vec::new();
        let end=match open() {
            Ok(mut entries)=>entries.try_for_each(|item|item.map(|v|items.push(v))),
            // Nothing has been saved for this folder yet.
            Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
            Err(e)=>Err(e),
        };
        if end.is_ok() {return (items,true)}
        if items.len()>longest.len() {longest=items;}
    }
    (longest,false)
}

fn listed(base: &Path, root: &Path) -> (Vec<Snap>,bool) {
    let dir = bucket(base, root);
    let at = now();
    let mut res = vec![];
    let (entries,complete) = whole(||fs::read_dir(&dir));
    for entry in entries {
        let file = entry.path();
        let Some((time, seq)) = key(&file) else { continue };
        if time <= at && at - time <= 30 * DAY && entry.metadata().is_ok_and(|m| m.is_file() && !is_link(&m)) {
            res.push((time,seq,file));
        }
    }
    res.sort_unstable_by_key(|x| (x.0, x.1));
    (res.into_iter().map(|(time,_,file)| Snap {time,file}).collect(),complete)
}

#[cfg(test)]
pub fn list(base: &Path, root: &Path) -> Vec<Snap> { listed(base,root).0 }

/// Every saved scan of one folder, oldest first. False if the directory could
/// not be read to its end, so that earlier scans may be missing from the list.
/// The legacy location is read in place. Retention never touches it.
pub fn all(base: &Path, root: &Path) -> (Vec<Snap>,bool) {
    let saved = listed(base, root);
    #[cfg(windows)]
    let saved = {
        let old = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("DiskSehri").join("gecmis"));
        match old.filter(|p| p != base) {
            Some(old) => {
                let (mut records,complete) = listed(&old, root);
                records.extend(saved.0);
                (records,complete && saved.1)
            }
            None => saved,
        }
    };
    let (mut records,complete) = saved;
    records.sort_by_key(|s| s.time);
    (records,complete)
}

// Keep the DSC1 wire encoding for Unicode filenames. POSIX names can be
// arbitrary bytes. Reserve otherwise-invalid, unpaired low surrogate units
// for those names, so replacement characters never merge two distinct files.
#[cfg(windows)]
fn encode_name(name:&OsString)->Vec<u16> { name.encode_wide().collect() }
#[cfg(unix)]
fn encode_name(name:&OsString)->Vec<u16> {
    match name.to_str() {
        Some(s)=>s.encode_utf16().collect(),
        None=>name.as_bytes().iter().map(|&b|0xdc00 + b as u16).collect(),
    }
}

#[cfg(windows)]
fn decode_name(units:&[u16],child:bool)->Option<OsString> {
    if child && units.iter().any(|&v|matches!(v,0|47|92)) {return None}
    Some(OsString::from_wide(units))
}
#[cfg(unix)]
fn decode_name(units:&[u16],child:bool)->Option<OsString> {
    let name=if let Ok(s)=String::from_utf16(units) {
        OsString::from(s)
    }else{
        let bytes:Option<Vec<u8>>=units.iter().map(|n|u8::try_from(n.checked_sub(0xdc00)?).ok()).collect();
        OsString::from_vec(bytes?)
    };
    if name.as_bytes().contains(&0) || (child && name.as_bytes().contains(&b'/')) {return None}
    Some(name)
}

pub fn save(base: &Path, tree: &Tree) -> io::Result<Option<Saved>> {
    if tree.sample || tree.historical { return Ok(None) }
    save_with_count(base, tree, tree.at(0).children().len())
}

/// Background scans can retain just the largest MAX direct children in memory.
/// Their root still holds the whole scan's byte and file totals.
pub fn save_with_count(base: &Path, tree: &Tree, direct_count: usize) -> io::Result<Option<Saved>> {
    if tree.sample || tree.historical { return Ok(None) }
    let timestamp = now();
    // Both manual and scheduled scans pass here. A missing volume reading
    // must not prevent a normal folder snapshot from being saved.
    let volume=Volume::at(&tree.root,crate::shell::capacity(&tree.root));
    let mut ids = tree.top(0);
    if direct_count > u32::MAX as usize || ids.len() < direct_count.min(MAX) || ids.len() > direct_count {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid snapshot count"));
    }
    if ids.len() > MAX {
        ids.select_nth_unstable_by(MAX, |&a,&b| tree.at(b).bytes.cmp(&tree.at(a).bytes)
            .then_with(|| tree.at(a).name.cmp(&tree.at(b).name)));
        ids.truncate(MAX);
    }
    tree.sort(&mut ids);
    let mut children: Vec<Node> = ids.iter().map(|&id| tree.at(id).clone()).collect();
    // Only the pruned copy may receive file IDs. Never alter the original
    // signature used to recheck a user's cleanup request.
    if direct_count==children.len() && tree.at(0).skipped==0 &&
        children.iter().all(|n| n.skipped==0) {
        crate::watcher::identity::attach(&tree.root, &mut children, &Progress::default());
    } else {
        for n in &mut children { n.sig=0; }
    }
    let mut data = Vec::new();
    data.extend(b"DSC1");
    data.extend(digest(&tree.root).to_le_bytes());
    data.extend((children.len() as u32).to_le_bytes());
    let mut prefix_len=0;
    for (i,n) in std::iter::once(tree.at(0)).chain(&children).enumerate() {
        let name = encode_name(&n.name);
        data.extend((name.len() as u32).to_le_bytes());
        for v in name { data.extend(v.to_le_bytes()); }
        data.extend(n.bytes.to_le_bytes());
        data.extend(n.files.to_le_bytes());
        data.extend(n.modified.to_le_bytes());
        data.extend(n.attr.to_le_bytes());
        data.extend(n.skipped.to_le_bytes());
        if i==0 {prefix_len=data.len();}
    }
    data.extend(TRAILER);
    data.extend((direct_count as u32).to_le_bytes());
    for child in children { data.extend(child.sig.to_le_bytes()); }
    if let Some(v)=volume {
        if data.len()+VOLUME_LEN+8+SUMMARY_LEN<=LIMIT_BYTES as usize {
            v.write(&mut data,&tree.root,timestamp);
        }
    }
    let check = digest(data.as_slice());
    data.extend(check.to_le_bytes());
    // Charting thousands of records only needs the measured root. Authenticate
    // its original DSC1 prefix against the length without parsing all names.
    let size=(data.len()+SUMMARY_LEN) as u64;
    let summary=digest(&(&data[..prefix_len],size));
    data.extend(summary.to_le_bytes());
    data.extend(SUMMARY);
    if data.len() as u64 > LIMIT_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "snapshot too large"));
    }

    let dir = bucket(base,&tree.root);
    // Do not write to or prune through a substituted history directory.
    for p in base.parent().into_iter().chain([base,dir.as_path()]) {
        if p.as_os_str().is_empty() {continue}
        #[cfg(windows)]
        fs::create_dir_all(p)?;
        #[cfg(unix)]
        fs::DirBuilder::new().recursive(true).mode(0o700).create(p)?;
        let metadata = fs::symlink_metadata(p)?;
        if !metadata.is_dir() || is_link(&metadata) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,"linked history directory"));
        }
    }
    let id=publish(&dir,timestamp,&data)?;
    prune(&dir,timestamp,&data[..12]);
    Ok(Some(Saved{id,volume}))
}

fn publish(dir: &Path, timestamp:u64, bytes:&[u8]) -> io::Result<u64> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let (tmp,mut file) = loop {
        let serial = SERIAL.fetch_add(1,Ordering::Relaxed);
        let path = dir.join(format!("pending-{timestamp}-{}-{serial}.tmp",std::process::id()));
        let mut options=fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&path) {
            Ok(f) => break (path,f),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(bytes).and_then(|_|file.sync_all());
    drop(file);
    let result = written.and_then(|_| {
        for i in 0..=999_999 {
            let name = if i==0 {format!("{timestamp}.dsc")} else {format!("{timestamp}-{i:06}.dsc")};
            match publish_new(&tmp,&dir.join(name)) {
                Ok(())=>return Ok(timestamp.saturating_mul(1_000_000).saturating_add(i)),
                Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
                Err(e)=>return Err(e),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists))
    });
    if result.is_err() { let _=fs::remove_file(tmp); }
    result
}

#[cfg(windows)]
fn publish_new(tmp:&Path,dest:&Path)->io::Result<()> {
    let source=crate::shell::wide(tmp.as_os_str());
    let target=crate::shell::wide(dest.as_os_str());
    // SAFETY: both UTF-16 paths are NUL-terminated and remain alive.
    // MoveFileW never replaces a competing writer's published snapshot.
    if unsafe { MoveFileW(source.as_ptr(),target.as_ptr()) } != 0 { Ok(()) }
    else {Err(io::Error::last_os_error())}
}
#[cfg(unix)]
fn publish_new(tmp:&Path,dest:&Path)->io::Result<()> {
    // A rename on Unix could overwrite another process's concurrent record.
    // The source is already complete and lives in this very directory.
    fs::hard_link(tmp,dest)?;
    let _=fs::remove_file(tmp);
    Ok(())
}

fn prune(dir:&Path, at:u64, prefix:&[u8]) {
    // Anything that could not be listed stays until the next save.
    for file in whole(||fs::read_dir(dir)).0 {
        let p=file.path();
        let Some((t,_))=key(&p) else {continue};
        if at.saturating_sub(t)<=30*DAY || !file.metadata().is_ok_and(|m|m.is_file()&&!is_link(&m)) {
            continue;
        }
        let mut header=[0;12];
        if fs::File::open(&p).and_then(|mut f|f.read_exact(&mut header)).is_ok() && header==prefix {
            let _=fs::remove_file(p);
        }
    }
}

fn open(s:&Snap) -> Option<(fs::File,u64)> {
    let mut options=fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_OPEN_NO_RECALL);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    let file=options.open(&s.file).ok()?;
    let metadata=file.metadata().ok()?;
    if !metadata.is_file() || is_link(&metadata) || metadata.len()>LIMIT_BYTES {return None}
    Some((file,metadata.len()))
}

fn header(buf:&[u8],root:&Path) -> Option<usize> {
    if buf.get(..4)?!=b"DSC1" || buf.get(4..12)?!=digest(root).to_le_bytes() {return None}
    let count=u32::from_le_bytes(buf.get(12..16)?.try_into().ok()?) as usize;
    (count<=MAX).then_some(count)
}

fn number<const N:usize>(data:&mut &[u8]) -> Option<[u8;N]> {
    let mut tmp=[0;N];
    data.read_exact(&mut tmp).ok()?;
    Some(tmp)
}

fn decode_volume(mut data:&[u8],root:&Path,len:u64)->Option<(u64,Volume)> {
    if number::<4>(&mut data)?!=*b"VOL1" {return None}
    let time=u64::from_le_bytes(number(&mut data)?);
    let id=u64::from_le_bytes(number(&mut data)?);
    let total=u64::from_le_bytes(number(&mut data)?);
    let free=u64::from_le_bytes(number(&mut data)?);
    let check=u64::from_le_bytes(number(&mut data)?);
    if total==0 || free>total || check!=digest(&(root,time,id,total,free,len)) {return None}
    Some((time,Volume{id,total,free}))
}

/// Read just the fixed tail. A legacy snapshot, damaged record, or renamed
/// copy must not be interpreted as a fresh disk measurement.
pub(crate) fn volume(s:&Snap,root:&Path)->Option<Volume> {
    let (mut file,len)=open(s)?;
    let mut tail=[0;VOLUME_LEN+8+SUMMARY_LEN];
    if len<tail.len() as u64+50+8 {return None}
    file.seek(SeekFrom::End(-(tail.len() as i64))).ok()?;
    file.read_exact(&mut tail).ok()?;
    if !tail.ends_with(SUMMARY) {return None}
    let (time,v)=decode_volume(&tail[..VOLUME_LEN],root,len)?;
    (time==s.time).then_some(v)
}

#[cfg(test)]
pub fn total(s:&Snap,root:&Path)->Option<u64> {
    summary(s,root).map(|(bytes,_)|bytes)
}

/// Read the total and optional volume identity from the same file handle.
/// A normal timeline entry takes a 560-byte prefix plus a 64-byte tail.
/// A legacy record without a summary still gets full structural validation.
pub(crate) fn summary(s:&Snap,root:&Path)->Option<(u64,Option<Volume>)> {
    let (mut f,len)=open(s)?;
    let mut head=[0;560];
    let mut tail=[0;VOLUME_LEN+8+SUMMARY_LEN];
    let n=(len as usize).min(head.len());
    f.read_exact(&mut head[..n]).ok()?;
    let head=&head[..n];
    let count=header(head,root)?;
    let letters=u32::from_le_bytes(head.get(16..20)?.try_into().ok()?) as usize;
    if letters==0 || letters>32768 {return None}
    let prefix=48+2*letters;
    if (len as usize)<prefix+34*count {return None}
    if len<tail.len() as u64 || prefix>head.len() {
        return read_with_volume(s,root).map(|(tree,_,v)|(tree.at(0).bytes,v))
    }
    if n==len as usize {
        let start=n-tail.len();
        tail.copy_from_slice(&head[start..]);
    }else{
        f.seek(SeekFrom::End(-(tail.len() as i64))).ok()?;
        f.read_exact(&mut tail).ok()?;
    }
    let footer=&tail[tail.len()-SUMMARY_LEN..];
    if footer[8..]!=*SUMMARY {
        return read_with_volume(s,root).map(|(tree,_,v)|(tree.at(0).bytes,v))
    }
    let check=digest(&(&head[..prefix],len));
    if footer[..8]!=check.to_le_bytes() {return None}
    let offset=20+2*letters;
    let total=u64::from_le_bytes(head[offset..offset+8].try_into().ok()?);
    let volume=decode_volume(&tail[..VOLUME_LEN],root,len).map(|(_,v)|v);
    Some((total,volume))
}

pub fn read(s:&Snap,root:&Path)->Option<Tree> {
    read_for_comparison(s,root).map(|(tree,_)|tree)
}

/// Returns false for completeness when any direct child may be missing.
pub fn read_for_comparison(s:&Snap,root:&Path)->Option<(Tree,bool)> {
    read_with_volume(s,root).map(|(tree,complete,_)|(tree,complete))
}

/// Keep the identity bound to the exact snapshot whose checksum was verified.
/// The date picker must not trust a cached volume after the file was replaced.
pub(crate) fn read_with_volume(s:&Snap,root:&Path)->Option<(Tree,bool,Option<Volume>)> {
    let (mut file,len)=open(s)?;
    let mut buf=vec![0;len as usize];
    file.read_exact(&mut buf).ok()?;
    let count=header(&buf,root)?;
    let mut data=&buf[16..];
    let mut nodes=Vec::new();
    let mut names=HashSet::new();
    let mut prefix_len=0;
    let (mut total,mut skipped,mut sum)=(0u64,false,0u64);
    for i in 0..=count {
        let len=u32::from_le_bytes(number(&mut data)?) as usize;
        if len==0 || len>32768 {return None}
        let (raw,rest)=data.split_at_checked(len*2)?;
        data=rest;
        let bytes=u64::from_le_bytes(number(&mut data)?);
        let files=u32::from_le_bytes(number(&mut data)?);
        let modified=u64::from_le_bytes(number(&mut data)?);
        let attr=u32::from_le_bytes(number(&mut data)?);
        let omitted=u32::from_le_bytes(number(&mut data)?);
        skipped|=omitted!=0;
        if i==0 {
            if attr&16==0 {return None}
            total=bytes;
            prefix_len=buf.len()-data.len();
        }else{
            sum=sum.checked_add(bytes)?;
        }
        let wide:Vec<_>=raw.chunks_exact(2).map(|p|u16::from_le_bytes([p[0],p[1]])).collect();
        let name=decode_name(&wide,i>0)?;
        if i>0 && (name=="." || name==".." || !names.insert(name.clone())) {return None}
        nodes.push(Node{guarded:true,cache:if attr&16!=0{kind(&name)}else{0},name,bytes,files,
            modified,accessed:0,attr,skipped:omitted,parent:0,sig:0,start:0,end:0});
    }
    if sum>total {return None}
    let mut volume=None;
    let complete=if data.is_empty() {
        // Old snapshots carried no pre-truncation count. Even if the byte
        // sums agree, exactly 512 entries may hide additional empty items.
        count<MAX && sum==total
    }else{
        let old_len=16+8*count+SUMMARY_LEN;
        let has_volume=data.len()==old_len+VOLUME_LEN;
        if (!has_volume && data.len()!=old_len) || number::<4>(&mut data)?!=*TRAILER {return None}
        let actual=u32::from_le_bytes(number(&mut data)?) as usize;
        if actual.min(MAX)!=count || (actual==count && sum!=total) {return None}
        let mut seen=HashSet::new();
        for i in 1..=count {
            let id=u64::from_le_bytes(number(&mut data)?);
            if id!=0 && !seen.insert(id) {return None}
            nodes[i].sig=id;
        }
        if has_volume {
            volume=Some(decode_volume(&data[..VOLUME_LEN],root,len)?.1);
            data=&data[VOLUME_LEN..];
        }
        let check=u64::from_le_bytes(number(&mut data)?);
        if check!=digest(&buf[..buf.len()-8-SUMMARY_LEN]) {return None}
        let summary=u64::from_le_bytes(number(&mut data)?);
        if summary!=digest(&(&buf[..prefix_len],len)) || data!=SUMMARY {return None}
        actual==count
    };
    nodes[0].start=1;
    nodes[0].end=count as u32+1;
    let tree=Tree{root:root.to_path_buf(),historical:true,nodes,as_of:s.time,..Tree::default()};
    Some((tree,complete && !skipped,volume))
}

#[cfg(windows)]
fn local_time(t:u64)->Option<[u16;6]> {
    let q=t.checked_add(11644473600)?.checked_mul(10000000)?;
    let f=FILETIME{dwLowDateTime:q as u32,dwHighDateTime:(q>>32)as u32};
    // SAFETY: the two output buffers are independent SYSTEMTIMEs. Null means
    // the active local time zone, including the rule for the supplied date.
    unsafe {
        let mut utc=std::mem::zeroed();
        let mut local=std::mem::zeroed();
        if FileTimeToSystemTime(&f,&mut utc)==0 ||
            SystemTimeToTzSpecificLocalTime(std::ptr::null(),&utc,&mut local)==0 {return None}
        Some([local.wYear,local.wMonth,local.wDay,local.wHour,local.wMinute,local.wSecond])
    }
}

#[cfg(unix)]
fn local_time(t:u64)->Option<[u16;6]> {
    let secs=libc::time_t::try_from(t).ok()?;
    let mut local=std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both pointers are valid during the call. localtime_r writes
    // a fully initialized value to the caller's own buffer on success.
    let d=unsafe {
        if libc::localtime_r(&secs,local.as_mut_ptr()).is_null() {return None}
        local.assume_init()
    };
    Some([u16::try_from(d.tm_year.checked_add(1900)?).ok()?,(d.tm_mon+1) as u16,
          d.tm_mday as u16,d.tm_hour as u16,d.tm_min as u16,d.tm_sec as u16])
}

pub fn stamp(t:u64)->String {
    let Some([_,month,day,hour,minute,_])=local_time(t) else {return crate::lang::ago(age(t))};
    crate::lang::date(day,month,hour,minute)
}

pub fn full_stamp(t:u64)->String {
    let Some([year,month,day,hour,minute,second])=local_time(t) else {return crate::lang::ago(age(t))};
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests;
