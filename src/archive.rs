//! Read-only archive listings. The entries are names and declared sizes, never
//! destinations. The only OS file handle belongs to the selected archive.
mod iso;
mod tar;
#[cfg(test)]
mod tests;

use crate::{duplicates::files::Checked,scan::{self,Id,Node,Progress,Space,Tree}};
use std::{
    collections::{BTreeMap,VecDeque},ffi::OsStr,fs::File,
    io::{self,BufReader,Read,Seek,SeekFrom},path::Path,sync::atomic::Ordering::Relaxed,
    time::Instant,
};

const MAX_ENTRIES:usize=100_000;
const MAX_NAMES:usize=32*1024*1024;
const MAX_PATH:usize=4096;
const MAX_DEPTH:usize=128;

enum Format{Zip,Seven,Iso,Tar,Gzip}
fn format(name:&OsStr)->Option<Format>{
    let s=name.to_str()?.to_ascii_lowercase();
    match s.rsplit_once('.')?.1 {
        "zip"|"jar"|"apk"=>Some(Format::Zip),
        "7z"=>Some(Format::Seven),
        "iso"=>Some(Format::Iso),
        "tar"=>Some(Format::Tar),
        "tgz"=>Some(Format::Gzip),
        "gz" if s.ends_with(".tar.gz")=>Some(Format::Gzip),
        _=>None,
    }
}

pub fn supported(path:&Path)->bool{path.file_name().and_then(format).is_some()}

fn invalid()->String{tr!(ArchiveFailed).into()}
fn too_large()->String{tr!(ArchiveLimit).into()}

#[derive(Default)]
struct Item{
    children:BTreeMap<String,Item>,
    bytes:u64,
    files:u32,
    last:u64,
    dir:bool,
}
struct Catalog<'a>{
    root:Item,progress:&'a Progress,
    entries:usize,names:usize,nodes:usize,skipped:u32,
    logical:u128,
}
impl<'a> Catalog<'a>{
    fn new(progress:&'a Progress)->Self{
        Self{root:Item::default(),progress,entries:0,names:0,nodes:0,skipped:0,logical:0}
    }
    fn check(&self)->Result<(),String>{
        if self.progress.cancel.load(Relaxed){return Err(tr!(ScanStopped).into())}
        Ok(())
    }
    fn skip(&mut self){
        self.skip_many(1);
    }
    fn skip_many(&mut self,n:u32){
        self.skipped=self.skipped.saturating_add(n);
        self.progress.skipped.store(self.skipped as u64,Relaxed);
    }
    fn entry(&mut self,name:&str,dir:bool,size:u64)->Result<(),String>{
        self.ordered_entry(name,dir,size,self.entries as u64)
    }
    fn ordered_entry(&mut self,name:&str,dir:bool,size:u64,order:u64)->Result<(),String>{
        self.check()?;
        self.entries+=1;
        if self.entries>MAX_ENTRIES{return Err(too_large())}
        if name.len()>MAX_PATH || name.starts_with(['/', '\\']) || name.contains(':')
            || name.chars().any(|c|c.is_control()||matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){
            self.skip();return Ok(())
        }
        let parts:Vec<_>=name.split(['/', '\\']).filter(|p|!p.is_empty()&&*p!=".").collect();
        if parts.is_empty()&&dir{return Ok(())} // TAR often starts with "./".
        if parts.is_empty()||parts.len()>MAX_DEPTH||parts.contains(&".."){
            self.skip();return Ok(())
        }
        self.names+=name.len();
        if self.names>MAX_NAMES{return Err(too_large())}
        let mut item=&mut self.root;
        for (i,&part) in parts.iter().enumerate(){
            let folder=dir||i+1<parts.len();
            item=item.children.entry(part.to_owned()).or_insert_with(||{
                self.nodes+=1;
                if folder{self.progress.dirs.fetch_add(1,Relaxed);}
                Item{dir:folder,..Item::default()}
            });
            if self.nodes>MAX_ENTRIES{return Err(too_large())}
            if item.dir!=folder {self.skip();return Ok(())}
        }
        if !dir {
            // One logical path gets one plot and only its last regular file.
            // Keep the rolling total wide until the final checked tree fold:
            // a later record can replace even a very large declared size.
            let replaced=item.files!=0;
            if !replaced || order>item.last {
                self.logical=self.logical-u128::from(item.bytes)+u128::from(size);
                item.bytes=size;
                item.files=1;
                item.last=order;
                self.progress.bytes.store(self.logical.min(u64::MAX as u128) as u64,Relaxed);
            }
            if replaced{self.skip()}else{self.progress.files.fetch_add(1,Relaxed);}
        }
        Ok(())
    }
    fn finish(self,name:&OsStr,packed:u64)->Result<Tree,String>{
        let mut nodes=Vec::with_capacity(self.nodes+1);
        let node=|parent,name,dir:bool,bytes,files|Node{
            parent,name,bytes,files,start:0,end:0,modified:0,accessed:0,sig:0,
            skipped:0,attr:if dir{16}else{0},guarded:true,cache:0
        };
        nodes.push(node(0,name.to_owned(),true,0,0));
        nodes[0].skipped=self.skipped;
        let mut queue=VecDeque::from([(0usize,self.root.children)]);
        while let Some((id,group))=queue.pop_front(){
            if self.progress.cancel.load(Relaxed){return Err(tr!(ScanStopped).into())}
            nodes[id].start=nodes.len() as Id;
            for (name,item) in group{
                if item.dir {queue.push_back((nodes.len(),item.children));}
                nodes.push(node(id as Id,name.into(),item.dir,item.bytes,item.files));
            }
            nodes[id].end=nodes.len() as Id;
        }
        for i in (1..nodes.len()).rev(){
            let (parents,children)=nodes.split_at_mut(i);
            let item=&children[0];
            let parent=&mut parents[item.parent as usize];
            parent.bytes=parent.bytes.checked_add(item.bytes).ok_or_else(too_large)?;
            parent.files+=item.files;
        }
        // This is a virtual tree. Never save a snapshot or allow a shell action.
        let space=Space{paths:nodes[0].bytes,allocated:packed,..Space::default()};
        Ok(Tree{nodes,root:name.into(),historical:true,space,as_of:scan::now(),..Tree::default()})
    }
}

/// Bound reads as well as result sizes. A corrupted directory must not turn
/// into a whole-disk scan. TAR.GZ separately caps the decompressed byte count.
struct Input<'a>{
    file:&'a mut File, remaining:u64,progress:&'a Progress,
}
impl Read for Input<'_>{
    fn read(&mut self,buf:&mut [u8])->io::Result<usize>{
        if self.progress.cancel.load(Relaxed)||self.remaining==0{return Err(io::Error::other("archive limit"))}
        let limit=self.remaining.min(buf.len() as u64) as usize;
        let n=self.file.read(&mut buf[..limit])?;
        self.remaining-=n as u64;
        Ok(n)
    }
}
impl Seek for Input<'_>{
    fn seek(&mut self,pos:SeekFrom)->io::Result<u64>{self.file.seek(pos)}
}

pub fn read(tree:&Tree,id:Id,progress:&Progress)->Result<Tree,String>{
    let start=Instant::now();
    if tree.sample||tree.historical{return Err(tr!(ArchiveChoose).into())}
    let n=tree.nodes.get(id as usize).ok_or_else(invalid)?;
    let fmt=format(&n.name).ok_or(tr!(ArchiveChoose))?;
    let mut source=Checked::open(tree,id).ok_or(tr!(Recheck))?;
    let mut catalog=Catalog::new(progress);
    catalog.check()?;
    let remaining=if matches!(fmt,Format::Gzip){tar::MAX_STREAM}else{128*1024*1024};
    let mut input=Input{file:&mut source.handle,remaining,progress};
    match fmt{
        Format::Zip=>list_zip(&mut input,n.bytes,&mut catalog)?,
        Format::Seven=>{
            let archive=sevenz_rust2::Archive::read_with_memory_limit(&mut input,
                &sevenz_rust2::Password::empty(),32*1024).map_err(|_|invalid())?;
            if archive.files.len()>MAX_ENTRIES{return Err(too_large())}
            for f in archive.files{
                // Skip anti-items and links. Never follow an archive target.
                let flags=f.windows_attributes;
                if f.is_anti_item || (f.has_windows_attributes &&
                    (flags&0x400!=0 || flags>>28==0xa)){catalog.skip();continue}
                catalog.entry(&f.name,f.is_directory,f.size)?;
            }
        }
        Format::Iso=>iso::list(&mut input,n.bytes,&mut catalog)?,
        Format::Tar=>tar::plain(&mut input,n.bytes,&mut catalog)?,
        Format::Gzip=>tar::gzip(&mut input,&mut catalog)?,
    }
    if !source.current(tree){return Err(tr!(Recheck).into())}
    let mut result=catalog.finish(&n.name,n.bytes)?;
    result.elapsed=start.elapsed().as_secs_f32();
    Ok(result)
}

fn le16(a:&[u8],i:usize)->u16{u16::from_le_bytes([a[i],a[i+1]])}
fn le32(a:&[u8],i:usize)->u32{u32::from_le_bytes(a[i..i+4].try_into().unwrap())}
fn le64(a:&[u8],i:usize)->u64{u64::from_le_bytes(a[i..i+8].try_into().unwrap())}

fn read_at(r:&mut (impl Read+Seek),offset:u64,buf:&mut[u8])->Result<(),String>{
    r.seek(SeekFrom::Start(offset)).and_then(|_|r.read_exact(buf)).map_err(|_|invalid())
}

// Check the advertised ZIP directory sizes before zip-rs reserves its entry
// vector. No compression backend is required to read member headers.
fn list_zip(r:&mut (impl Read+Seek),len:u64,c:&mut Catalog<'_>)->Result<(),String>{
    let tail=len.min(65535+22) as usize;
    if tail<22{return Err(invalid())}
    let start=len-tail as u64;
    let mut buf=vec![0;tail];
    read_at(r,start,&mut buf)?;
    let pos=(0..=tail-22).rev().find(|&i|buf[i..i+4]==*b"PK\x05\x06").ok_or_else(invalid)?;
    if pos+22+le16(&buf,pos+20) as usize!=tail{return Err(invalid())}
    let end=start+pos as u64;
    let mut entries=le16(&buf,pos+10) as u64;
    let mut length=le32(&buf,pos+12) as u64;
    if end>=20{
        let mut locator=[0;20];
        read_at(r,end-20,&mut locator)?;
        if locator[..4]==*b"PK\x06\x07"{
            let mut large=[0;56];
            let offset=le64(&locator,8);
            read_at(r,offset,&mut large)?;
            if large[..4]!=*b"PK\x06\x06" || offset.checked_add(56)!=Some(end-20){return Err(invalid())}
            entries=le64(&large,32);length=le64(&large,40);
        }
    }
    if entries>MAX_ENTRIES as u64||length>MAX_NAMES as u64{return Err(too_large())}
    if length>end||entries*46>length{return Err(invalid())}
    r.rewind().map_err(|_|invalid())?;
    let mut archive=zip::ZipArchive::new(r).map_err(|_|invalid())?;
    if archive.len()>MAX_ENTRIES{return Err(too_large())}
    // zip-rs keeps the final header for an exact name in the first header's
    // index slot. Use the actual central-directory order when two different
    // spellings also normalize to the same path (for example "./a" and "a").
    c.skip_many(entries.saturating_sub(archive.len() as u64) as u32);
    for i in 0..archive.len(){
        c.check()?;
        let file=archive.by_index_raw(i).map_err(|_|invalid())?;
        if file.is_symlink() || file.enclosed_name().is_none(){c.skip();continue}
        c.ordered_entry(file.name(),file.is_dir(),file.size(),file.central_header_start())?;
    }
    Ok(())
}
