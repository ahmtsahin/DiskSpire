//! Each immutable .dsv contains a bounded UTF-8 header, a parent-first sequence
//! of metadata lines + raw file bytes, then SHA-256 of all preceding bytes.
//! Paths with controls are not eligible. No archive can contain links.
use super::*;
use crate::{duplicates::files::Checked,scan::Tree};
use sha2::{Digest,Sha256};
use std::io::{BufRead,BufReader,BufWriter,Seek,SeekFrom};

const MAGIC:&str="DiskSpire-Undo-1";
const MAX_LINE:usize=131_072;
const MAX_NODES:u32=1_000_000;
const BLOCK:usize=128*1024;

fn line(input:&mut impl BufRead)->Result<String,String>{
    let mut s=String::new();
    input.take(MAX_LINE as u64).read_line(&mut s).map_err(disk)?;
    if s.pop()!=Some('\n'){return Err(invalid())}
    Ok(s)
}
fn number<T:std::str::FromStr>(field:Option<&str>)->Result<T,String>{
    field.and_then(|s|s.parse().ok()).ok_or_else(invalid)
}
fn valid(path:&Path,absolute:bool)->bool{
    use std::path::Component;
    let Some(s)=path.to_str() else{return false};
    if path.is_absolute()!=absolute || s.chars().any(|c|c.is_control()||
        matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {return false}
    #[cfg(windows)]
    if absolute && !matches!(path.components().next(),Some(Component::Prefix(p))
        if matches!(p.kind(),std::path::Prefix::Disk(_))){return false}
    for c in path.components(){
        match c{
            Component::Normal(name)=>{
                let text=name.to_string_lossy();
                #[cfg(windows)]
                if text.contains(':') || text.ends_with(['.',' ']) {return false}
                if !absolute && (super::super::reserved_component(&text.to_ascii_lowercase()) ||
                    super::super::reserved_leaf(&text.to_ascii_lowercase())){return false}
            }
            Component::Prefix(_)|Component::RootDir if absolute=>{},
            _=>return false,
        }
    }
    !absolute || (!super::super::protected(path) && !managed(path) && path.file_name().is_some())
}

pub(super) fn entry(path:&Path)->Result<Entry,String>{
    let mut input=BufReader::new(regular(path)?);
    let len=input.get_ref().metadata().map_err(disk)?.len();
    if len<32 || len>LIMITS[LIMITS.len()-1]*GB {return Err(invalid())}
    let header=line(&mut input)?;
    let mut fields=header.splitn(6,'\t');
    if fields.next()!=Some(MAGIC){return Err(invalid())}
    let time=number(fields.next())?;
    let bytes=number(fields.next())?;
    let files=number(fields.next())?;
    let nodes=number(fields.next())?;
    let original=PathBuf::from(fields.next().ok_or_else(invalid)?);
    if !valid(&original,true) || nodes==0 || nodes>MAX_NODES || files>nodes || bytes>len-32{
        return Err(invalid())
    }
    let mut digest=[0;32];
    input.seek(SeekFrom::End(-32)).map_err(disk)?;
    input.read_exact(&mut digest).map_err(disk)?;
    Ok(Entry{path:path.to_owned(),original,time,bytes,files,nodes,len,digest})
}

fn stream(input:&mut impl Read,bytes:u64,out:&mut impl Write,buf:&mut [u8])->Result<[u8;32],String>{
    stream_while(input,bytes,out,buf,||true)
}
fn stream_while(input:&mut impl Read,bytes:u64,out:&mut impl Write,buf:&mut [u8],running:impl Fn()->bool)->Result<[u8;32],String>{
    let mut left=bytes;
    let mut hash=Sha256::new();
    while left>0{
        if !running(){return Err(invalid())}
        let n=left.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..n]).map_err(disk)?;
        out.write_all(&buf[..n]).map_err(disk)?;
        hash.update(&buf[..n]);
        left-=n as u64;
    }
    Ok(hash.finalize().into())
}

/// A staging file with an intact checksum but an unrecognized header may
/// be a complete backup written by a different version. Keep it intact.
pub(super) fn intact_bytes(path:&Path,len:u64)->Result<bool,String>{
    if len<32{return Ok(false)}
    let mut file=regular(path)?;
    let digest=stream(&mut file,len-32,&mut io::sink(),&mut vec![0;BLOCK])?;
    let mut footer=[0;32];
    file.read_exact(&mut footer).map_err(disk)?;
    Ok(digest==footer)
}
pub(super) fn verified(row:&Entry)->Result<File,String>{
    verified_while(row,||true)
}
pub(super) fn verified_while(row:&Entry,running:impl Fn()->bool)->Result<File,String>{
    if &entry(&row.path)?!=row{return Err(invalid())}
    let mut input=regular(&row.path)?;
    let digest=stream_while(&mut input,row.len-32,&mut io::sink(),&mut vec![0;BLOCK],running)?;
    let mut footer=[0;32];
    input.read_exact(&mut footer).map_err(disk)?;
    if digest!=row.digest || footer!=digest || input.metadata().map_err(disk)?.len()!=row.len{
        return Err(invalid())
    }
    input.rewind().map_err(disk)?;
    Ok(input)
}

// Authenticate the exact bytes used in the restore pass as well as the
// preflight. A changed payload cannot be published with a stale footer.
struct Body {source:io::Take<File>, hash:Sha256}
impl Read for Body{
    fn read(&mut self,buf:&mut [u8])->io::Result<usize>{
        let n=self.source.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

pub(super) struct Pending {pub path:PathBuf,pub len:u64}
impl Drop for Pending{
    fn drop(&mut self){let _=fs::remove_file(&self.path);}
}

struct Writer{out:BufWriter<File>,hash:Sha256,left:u64}
impl Write for Writer{
    fn write(&mut self,buf:&[u8])->io::Result<usize>{
        if buf.len() as u64>self.left{return Err(io::ErrorKind::StorageFull.into())}
        self.out.write_all(buf)?;
        self.left-=buf.len() as u64;
        self.hash.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self)->io::Result<()>{self.out.flush()}
}
impl Writer{
    fn record(&mut self,row:&str)->Result<(),String>{
        if row.len()>MAX_LINE {return Err(invalid())}
        self.write_all(row.as_bytes()).map_err(disk)
    }
}

/// Read the source through an identity-checked, no-follow handle. Revalidate
/// its metadata before and after each read, including zero-length files.
pub(super) fn pack(dir:&Path,item:&Item,left:u64)->Result<Pending,String>{
    let path=dir.join(format!("{}.new",unique()));
    let file=new_file(&path).map_err(disk)?;
    let mut pending=Pending{path,len:0};
    let mut out=Writer{out:BufWriter::with_capacity(BLOCK,file),hash:Sha256::new(),
        left:left.checked_sub(32).ok_or_else(full)?};
    let root=&item.path;
    let tree=if item.dir {
        scan::scan_with(root,Default::default(),1)?
    }else{
        let (node,_)=super::super::current(root)?;
        Tree{root:root.clone(),nodes:vec![node],..Tree::default()}
    };
    if tree.nodes.len()>MAX_NODES as usize || tree.at(0).bytes!=item.bytes ||
        tree.at(0).files!=item.count || scan::flags_unsafe(tree.at(0)) || !valid(root,true){
        return Err(tr!(Recheck).into())
    }
    let header=format!("{MAGIC}\t{}\t{}\t{}\t{}\t{}\n",scan::now(),item.bytes,item.count,tree.nodes.len(),root.display());
    out.record(&header)?;
    for (i,node) in tree.nodes.iter().enumerate(){
        let path=tree.path(i as u32);
        let relative=path.strip_prefix(root).map_err(|_|invalid())?;
        if !valid(relative,false) || scan::flags_unsafe(node){return Err(tr!(Unsafe).into())}
        let (fresh,stamp)=super::super::current(&path)?;
        if fresh.dir()!=node.dir() || (!node.dir()&&fresh.sig!=node.sig){return Err(tr!(Recheck).into())}
        let m=fs::symlink_metadata(&path).map_err(disk)?;
        let time=m.modified().ok().and_then(|v|v.duration_since(UNIX_EPOCH).ok())
            .map_or(0,|v|v.as_nanos().min(u64::MAX as u128) as u64);
        #[cfg(unix)]
        let mode=m.mode()&0o777;
        #[cfg(windows)]
        let mode=u32::from(m.permissions().readonly());
        let bytes=if node.dir(){0}else{node.bytes};
        out.record(&format!("{}\t{bytes}\t{time}\t{mode}\t{}\n",if node.dir(){"D"}else{"F"},relative.display()))?;
        if bytes!=0 {
            let mut source=Checked::open(&tree,i as u32).ok_or(tr!(Recheck))?;
            if source.linked{return Err(tr!(Unsafe).into())}
            io::copy(&mut (&mut source.handle).take(bytes),&mut out)
                .map_err(disk).and_then(|n|if n==bytes{Ok(())}else{Err(invalid())})?;
            if !source.current(&tree){return Err(tr!(Recheck).into())}
        }
        if super::super::current(&path)?.1!=stamp{return Err(tr!(Recheck).into())}
    }
    let expected:[u8;32]=out.hash.finalize().into();
    out.out.write_all(&expected).map_err(disk)?;
    out.out.flush().map_err(disk)?;
    out.out.get_ref().sync_all().map_err(disk)?;
    drop(out.out);
    let row=entry(&pending.path)?;
    if row.digest!=expected || row.original!=*root || row.bytes!=item.bytes{return Err(invalid())}
    verified(&row)?;
    pending.len=row.len;
    Ok(pending)
}

// Both publishing a backup and restoring a whole directory must be exclusive.
// std::fs::rename can replace another item that arrived since the initial check.
pub(super) fn publish(from:&Path,to:&Path)->Result<(),String>{
    #[cfg(windows)]
    let ok={
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        let (source,target)=(extended(from)?,extended(to)?);
        // SAFETY: the UTF-16 paths are terminated and live through the call.
        unsafe{MoveFileW(source.as_ptr(),target.as_ptr())!=0}
    };
    #[cfg(unix)]
    let ok={
        use std::{ffi::CString,os::unix::ffi::OsStrExt};
        let a=CString::new(from.as_os_str().as_bytes()).map_err(|_|invalid())?;
        let b=CString::new(to.as_os_str().as_bytes()).map_err(|_|invalid())?;
        // SAFETY: paths are absolute and NUL-terminated. Both OS flags fail
        // closed if an entry (even a broken symlink) exists at the target.
        #[cfg(target_os="linux")]
        let result=unsafe{libc::renameat2(libc::AT_FDCWD,a.as_ptr(),libc::AT_FDCWD,b.as_ptr(),libc::RENAME_NOREPLACE)};
        #[cfg(target_os="macos")]
        let result=unsafe{libc::renamex_np(a.as_ptr(),b.as_ptr(),libc::RENAME_EXCL)};
        result==0
    };
    if ok {Ok(())}else if fs::symlink_metadata(to).is_ok(){Err(tr!(VaultConflict).into())}else{Err(invalid())}
}

struct Stage(PathBuf,(u64,u64));
impl Stage{
    fn check(&self)->Result<(),String>{
        safe_parents(&self.0)?;
        let (meta,id)=super::super::metadata_identity(&self.0)?;
        if !meta.is_dir() || scan::is_link(&meta) || id!=self.1 {return Err(invalid())}
        Ok(())
    }
}
impl Drop for Stage{
    fn drop(&mut self){
        // Never recurse through a substituted staging directory. Successful
        // publication leaves an empty directory, which needs no recursion.
        if self.check().is_err(){return}
        if fs::remove_dir(&self.0).is_err(){
            let payload=self.0.join("payload");
            if let Ok(meta)=fs::symlink_metadata(&payload){
                if scan::is_link(&meta){return}
                if meta.is_dir(){let _=fs::remove_dir_all(payload);}
                else{let _=fs::remove_file(payload);}
            }
            let _=fs::remove_dir(&self.0);
        }
    }
}

fn metadata(path:&Path,nanos:u64,mode:u32)->Result<(),String>{
    if nanos!=0{
        let modified=UNIX_EPOCH.checked_add(std::time::Duration::from_nanos(nanos)).ok_or_else(invalid)?;
        let mut opts=OpenOptions::new();
        #[cfg(unix)]
        opts.read(true).custom_flags(libc::O_NOFOLLOW);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT,FILE_WRITE_ATTRIBUTES};
            opts.access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT);
        }
        opts.open(path).and_then(|f|f.set_modified(modified)).map_err(disk)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path,fs::Permissions::from_mode(mode&0o777)).map_err(disk)?;
    }
    #[cfg(windows)]
    if mode==1{
        let mut permissions=fs::metadata(path).map_err(disk)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path,permissions).map_err(disk)?;
    }
    Ok(())
}

pub(super) fn restore(row:&Entry,parent:&Path)->Result<(),String>{
    let body=Body{source:verified(row)?.take(row.len-32),hash:Sha256::new()};
    let mut reader=BufReader::with_capacity(BLOCK,body);
    let _header=line(&mut reader)?;
    let tmp=parent.join(format!(".diskspire-restore-{}",unique()));
    mkdir(&tmp).map_err(disk)?;
    let (_,identity)=super::super::metadata_identity(&tmp)?;
    let stage=Stage(tmp,identity);
    super::super::validate_path(&stage.0)?;
    let root=stage.0.join("payload");
    let mut dirs=Vec::new();
    let mut bytes=0u64;
    let mut files=0u32;
    let mut buf=vec![0;BLOCK];
    let mut is_dir=false;
    for i in 0..row.nodes{
        let record=line(&mut reader)?;
        let mut fields=record.splitn(5,'\t');
        let dir=match fields.next(){Some("D")=>true,Some("F")=>false,_=>return Err(invalid())};
        let len=number(fields.next())?;
        let time=number(fields.next())?;
        let mode=number(fields.next())?;
        let relative=Path::new(fields.next().ok_or_else(invalid)?);
        if (dir && len!=0) || !valid(relative,false) || relative.as_os_str().is_empty()!=(i==0){
            return Err(invalid())
        }
        let path=if i==0{is_dir=dir;root.clone()}else{root.join(relative)};
        if dir{
            mkdir(&path).map_err(disk)?;
            dirs.push((path,time,mode));
        }else{
            files+=1;
            bytes=bytes.checked_add(len).filter(|n|*n<=row.bytes).ok_or_else(invalid)?;
            let mut file=new_file(&path).map_err(disk)?;
            let expected=stream(&mut reader,len,&mut file,&mut buf)?;
            file.sync_all().map_err(disk)?;
            drop(file);
            let mut output=regular(&path)?;
            if stream(&mut output,len,&mut io::sink(),&mut buf)?!=expected ||
                output.metadata().map_err(disk)?.len()!=len {return Err(invalid())}
            drop(output);
            metadata(&path,time,mode)?;
        }
    }
    if bytes!=row.bytes || files!=row.files || !reader.fill_buf().map_err(disk)?.is_empty() ||
        (!is_dir && row.nodes!=1) || &entry(&row.path)?!=row {return Err(invalid())}
    let digest:[u8;32]=reader.into_inner().hash.finalize().into();
    if digest!=row.digest{return Err(invalid())}
    for (path,time,mode) in dirs.into_iter().rev(){metadata(&path,time,mode)?;}
    stage.check()?;
    super::super::validate_path(&stage.0)?;
    publish(&root,&row.original)
}
