//! Vault maintenance requires a separate confirmation, an exclusive vault
//! lock and a fresh match against the records the user actually reviewed.
use super::*;
use crate::shell;
use std::sync::{Arc,Weak};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command {
    Page(i32), Limit(u64), Choose(usize), Restore, Back, Path(usize),
    Move, Home, Remove, Empty, Repair, Confirm, Open,
}

#[derive(Clone,Debug)]
pub enum Prompt {
    One, All, Interrupted, Move{parent:PathBuf,destination:PathBuf},
    Reconnect(PathBuf), NewLocal(PathBuf),
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Partial {
    path:PathBuf,identity:(u64,u64),modified:SystemTime,pub(super) len:u64,
}

impl Partial{
    pub(super) fn read(path:&Path)->Result<Self,String>{
        // Only files created by unique() are maintenance candidates. Leave
        // unrelated files, symlinks, multi-link files and unknown names alone.
        let mut parts=path.file_stem().and_then(|s|s.to_str()).ok_or_else(invalid)?.split('-');
        if !path.extension().is_some_and(|s|s=="new") || !(0..3).all(|_|parts.next()
            .is_some_and(|s|s.bytes().all(|v|v.is_ascii_digit())&&s.parse::<u128>().is_ok()))||parts.next().is_some(){
            return Err(invalid())
        }
        let (m,identity)=super::super::metadata_identity(path)?;
        if !m.is_file()||scan::is_link(&m){return Err(invalid())}
        regular(path)?;
        Ok(Self{path:path.to_owned(),identity,modified:m.modified().map_err(disk)?,len:m.len()})
    }
}

pub(super) fn repair(dir:&Path,rows:&[Partial])->Result<(),String>{
    let _guard=lock(dir)?;
    for item in rows{
        if item.path.parent()!=Some(dir)||Partial::read(&item.path)?!=*item{return Err(invalid())}
        let mut header=[0u8;17];
        let count=regular(&item.path)?.read(&mut header).map_err(disk)?;
        let bytes=&header[..count];
        let magic=b"DiskSpire-Undo-1\t";
        let possible=bytes.starts_with(magic)||magic.starts_with(bytes);
        // A complete, synced archive can be left behind between the write
        // and publish steps. Recover it as a new entry, never overwrite.
        let recover=if possible{
            match archive::entry(&item.path){
                Ok(row)=>archive::verified(&row).is_ok(),
                Err(_)=>false,
            }
        }else{false};
        if Partial::read(&item.path)?!=*item{return Err(invalid())}
        if recover{
            archive::publish(&item.path,&dir.join(format!("{}.dsv",unique())))?;
        }else{
            // A whole archive with a valid SHA-256 but an unrecognized header
            // may belong to a newer version. Never discard such a backup.
            if archive::intact_bytes(&item.path,item.len)?{return Err(invalid())}
            if Partial::read(&item.path)?!=*item{return Err(invalid())}
            fs::remove_file(&item.path).map_err(disk)?;
        }
    }
    Ok(())
}

pub(super) fn purge(dir:&Path,rows:&[Entry])->Result<(),String>{
    let _guard=lock(dir)?;
    let mut verified=Vec::new();
    for row in rows{
        if row.path.parent()!=Some(dir)||!row.path.extension().is_some_and(|s|s=="dsv"){return Err(invalid())}
        let (_,identity)=super::super::metadata_identity(&row.path)?;
        archive::verified(row)?;
        let file=Fresh{row:row.clone(),identity};
        if !file.unchanged(dir){return Err(invalid())}
        verified.push(file);
    }
    for f in verified{
        if !f.unchanged(dir)||archive::entry(&f.row.path)?!=f.row{return Err(invalid())}
        fs::remove_file(f.row.path).map_err(disk)?;
    }
    Ok(())
}

#[cfg(windows)]
fn allocation_unit(path:&Path)->Option<u64>{
    use windows_sys::Win32::Storage::FileSystem::{GetVolumePathNameW,GetDiskFreeSpaceW};
    let path=extended(path).ok()?;
    let mut mount=[0u16;32768];
    let (mut sectors,mut bytes,mut free,mut total)=(0,0,0,0);
    // SAFETY: path is terminated, both the mount buffer and output values
    // are writable for the duration of these synchronous volume queries.
    unsafe{
        if GetVolumePathNameW(path.as_ptr(),mount.as_mut_ptr(),mount.len()as u32)==0
            || GetDiskFreeSpaceW(mount.as_ptr(),&mut sectors,&mut bytes,&mut free,&mut total)==0{return None}
    }
    Some(u64::from(sectors)*u64::from(bytes)).filter(|n|*n!=0)
}
#[cfg(unix)]
fn allocation_unit(path:&Path)->Option<u64>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let path=CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buf=std::mem::MaybeUninit::uninit();
    // SAFETY: buffer is initialized on success, path is NUL terminated.
    let stat=unsafe{
        if libc::statvfs(path.as_ptr(),buf.as_mut_ptr())!=0{return None}
        buf.assume_init()
    };
    Some(stat.f_frsize as u64).filter(|n|*n!=0)
}

#[derive(Default,Debug)]
pub(super) struct Selection{
    ids:Vec<scan::Id>,
    roots:Vec<Item>,
    approved:Vec<Item>,
    space:Option<(u64,u64,u64)>,
}

#[derive(Default,Debug)]
pub struct Estimate{
    pub required:u64,pub available:Option<u64>,pub same:Option<bool>,pub net:Option<i128>,
    pub lower_bound:bool,pub blocked:bool,pub(super) expiry:Expiry,
    pub(super) unit:Option<u64>,pub(super) disk_free:Option<u64>,
    pub(super) limit:u64,pub(super) used:u64,
    pub(super) selection:Selection,
}
impl Estimate{
    pub fn expiring(&self)->u64{self.expiry.quota}
    pub(super) fn new(dir:&Path,tree:&scan::Tree,limit:u64,used:u64,logical:u64)->Self{
        let at=dir.ancestors().find(|p|p.is_dir());
        let target=at.and_then(|p|history::Volume::at(p,capacity(p)));
        let source=history::Volume::at(&tree.root,capacity(&tree.root));
        let same=source.zip(target).map(|(a,b)|a.id==b.id);
        let available=target.map(|t|t.free.saturating_sub(RESERVE).min(limit.saturating_sub(used)));
        // A missing capacity must never look like an unlimited quota.
        Self{required:logical,available,same,net:None,lower_bound:true,unit:at.and_then(allocation_unit),
            limit,used,expiry:Expiry::default(),disk_free:target.map(|t|t.free),
            blocked:available.is_none_or(|v|logical>v),selection:Selection::default()}
    }
    pub(super) fn finish(&mut self,measurement:Measurement){
        self.required=measurement.required;
        self.lower_bound=false;
        self.expiry=measurement.expiry;
        self.selection=measurement.selection;
        let quota=self.limit.saturating_sub(self.used.saturating_sub(self.expiry.quota));
        let free=self.disk_free.map(|n|n.saturating_add(self.expiry.allocated).saturating_sub(RESERVE));
        self.available=free.map(|n|n.min(quota));
        // The quota counts serialized bytes, whereas each .dsv consumes
        // whole allocation units. Never claim unused cluster tails as savings.
        let cost=self.unit.and_then(|unit|measurement.copies.iter().try_fold(0u64,|sum,&len|
            sum.checked_add(len.div_ceil(unit).checked_mul(unit)?)));
        self.net=self.same.zip(measurement.allocated).and_then(|(same,bytes)|
            Some(i128::from(bytes)+if same{i128::from(self.expiry.allocated)-i128::from(cost?)}else{0}));
        self.blocked=free.zip(cost).is_some_and(|(free,need)|free<need);
        self.blocked|=self.available.is_none_or(|v|self.required>v);
    }
}

pub(super) struct Measurement{
    pub(super) required:u64,pub(super) allocated:Option<u64>,pub(super) copies:Vec<u64>,
    pub(super) expiry:Expiry,
    selection:Selection,
}
pub(super) struct Reader{rx:Receiver<Result<Measurement,String>>,_live:Arc<()>}

fn changed()->String{tr!(Recheck).into()}
/// Name the item that stops a cleanup. "Contents changed" would only send the
/// user into another scan with the same outcome.
fn shown(path:&Path)->String{
    const MAX:usize=90;
    let text=path.display().to_string();
    match text.chars().count().checked_sub(MAX){
        Some(extra) if extra>0=>std::iter::once('…').chain(text.chars().skip(extra)).collect(),
        _=>text,
    }
}
fn unreadable(path:&Path)->String{msg!(VaultLocked,shown(path))}

// Check every direct name, including additions the original tree cannot
// enumerate. Check the directory's own signature with Tree::finish's fold.
// Each child's metadata is independently checked when visiting that child.
fn directory_matches(tree:&scan::Tree,id:scan::Id,path:&Path,mut sig:u64,live:&Weak<()>)->Option<()>{
    let node=tree.at(id);
    let mut names=std::collections::HashSet::new();
    names.try_reserve(node.children().len()).ok()?;
    for child in node.children(){
        let n=tree.nodes.get(child as usize)?;
        if n.parent!=id || !names.insert(n.name.as_os_str()){return None}
        sig=sig.wrapping_add(scan::digest(&(n.sig,&n.name,n.bytes,n.files)));
    }
    if sig!=node.sig{return None}
    for entry in fs::read_dir(path).ok()?{
        if live.strong_count()==0 || !names.remove(entry.ok()?.file_name().as_os_str()){return None}
    }
    names.is_empty().then_some(())
}

// Visit only selected branches. Their allocation is not stored per file
// in the main tree. Do not retain millions of paths or read file contents.
// An error holds the reason for the user. Nobody reads it after a cancellation.
pub(super) fn measure(tree:&scan::Tree,cart:&[scan::Id],live:Weak<()>)->Result<Measurement,String>{
    if live.strong_count()==0{return Err(changed())}
    let add=|sum:u64,n:u64|sum.checked_add(n).ok_or_else(changed);
    let roots=shell::roots(tree,cart)?;
    let mut approved=Vec::with_capacity(cart.len());
    let mut allocated=0u64;
    let mut savings=0u64;
    let mut slack=0u64;
    let mut required=0u64;
    let mut copies=Vec::with_capacity(cart.len());
    let mut known=true;
    for (&root,original) in cart.iter().zip(&roots){
        #[cfg(windows)]
        let mut members=0u64;
        let start=required;
        let path=tree.path(root);
        let mut todo=vec![root];
        let mut nodes=0;
        let item=tree.at(root);
        while let Some(id)=todo.pop(){
            if live.strong_count()==0{return Err(changed())}
            let node=tree.at(id);
            let name=tree.path(id);
            let relative=name.strip_prefix(&path).map_err(|_|changed())?;
            let (m,_identity)=shell::validate_path(&name).and_then(|_|shell::metadata_identity(&name))
                .map_err(|e|format!("{e}  {}",shown(&name)))?;
            if m.is_dir()!=node.dir() || scan::is_link(&m) || scan::flags_unsafe(node){return Err(changed())}
            let fresh=scan::Node::new(node.name.clone(),node.parent,&m);
            if scan::flags_unsafe(&fresh) || fresh.attr!=node.attr{return Err(changed())}
            #[cfg(windows)]
            if id!=root{members=members.wrapping_add(shell::member_stamp(relative,_identity,&m));}
            let time=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok())
                .map_or(0,|t|t.as_nanos().min(u64::MAX as u128)as u64);
            #[cfg(unix)] let mode=m.mode()&0o777;
            #[cfg(windows)] let mode=u32::from(m.permissions().readonly());
            if node.dir(){
                directory_matches(tree,id,&name,fresh.sig,&live).ok_or_else(changed)?;
            }else{
                if !m.is_file() || m.len()!=node.bytes || fresh.sig!=node.sig{return Err(changed())}
                let details=name.parent().and_then(|dir|scan::storage::details(dir,&node.name,&m))
                    .ok_or_else(||unreadable(&name))?;
                if details.link.is_some() || details.logical!=node.bytes{return Err(changed())}
                // Verify backup read permission without reading the data. Another
                // program can keep a file to itself for as long as it runs.
                let readable=file_options().open(&name).and_then(|f|f.metadata()).map_err(|_|unreadable(&name))?;
                if !readable.is_file() || scan::is_link(&readable) ||
                    scan::Node::new(node.name.clone(),node.parent,&readable).sig!=node.sig{return Err(changed())}
                if let Some(b)=details.allocation{
                    allocated=add(allocated,b)?;
                    savings=add(savings,node.bytes.saturating_sub(b))?;
                    slack=add(slack,b.saturating_sub(node.bytes))?;
                }else{known=false;}
            }
            let bytes=if node.dir(){0}else{node.bytes};
            let meta=format!("F\t{bytes}\t{time}\t{mode}\t{}\n",relative.display()).len();
            required=add(add(required,bytes)?,meta as u64)?;
            nodes+=1;
            todo.extend(node.children());
        }
        let header=format!("DiskSpire-Undo-1\t{}\t{}\t{}\t{nodes}\t{}\n",
            scan::now(),item.bytes,item.files,path.display());
        required=add(required,header.len()as u64+32)?;
        copies.push(required-start);
        approved.push(original.clone());
        #[cfg(windows)]
        {approved.last_mut().unwrap().signature=original.signature.wrapping_add(members);}
    }
    let selection=Selection{ids:cart.to_vec(),roots,approved,space:known.then_some((allocated,savings,slack))};
    Ok(Measurement{required,allocated:known.then_some(allocated),copies,expiry:Expiry::default(),selection})
}

pub(super) fn measure_review(dir:&Path,entries:&[Entry],tree:&scan::Tree,cart:&[scan::Id],live:Weak<()>)->Result<Measurement,String>{
    let mut result=measure(tree,cart,live.clone())?;
    result.expiry=verified_expiry(dir,entries,||live.strong_count()!=0).ok_or_else(changed)?;
    if result.selection.roots!=shell::roots(tree,cart)?{return Err(changed())}
    Ok(result)
}

enum Work{
    Restore(Entry),Delete(Vec<Entry>),Repair(Vec<Partial>),Move(PathBuf),
    Recover(location::Location,Option<PathBuf>),
}
impl Work{
    fn run(self,reviewed:&Path)->Result<Option<PathBuf>,String>{
        let default=default_dir().ok_or_else(invalid)?;
        if let Work::Move(parent)=self{
            location::relocate(&default,&parent,reviewed)?;
            return Ok(None)
        }
        if let Work::Recover(record,path)=self{
            location::recover(&default,&record,path.as_deref())?;
            return Ok(None)
        }
        let _hold=location::guard(&default)?;
        let dir=location::resolve(&default)?;
        if dir!=reviewed{return Err(tr!(Recheck).into())}
        match self{
            Work::Restore(row)=>{restore(&dir,&row)?;Ok(Some(row.original))}
            Work::Delete(rows)=>purge(&dir,&rows).map(|_|None),
            Work::Repair(rows)=>repair(&dir,&rows).map(|_|None),
            Work::Move(_)|Work::Recover(..)=>unreachable!(),
        }
    }
}

#[derive(Default)]
pub struct Panel {
    pub entries:Vec<Entry>,pub page:usize,pub used:u64,pub limit:u64,pub message:String,
    pub selected:Option<usize>,pub path_page:usize,pub prompt:Option<Prompt>,
    pub dir:PathBuf,pub offline:bool,pub from_review:bool,
    pub(super) disconnected:Option<location::Location>,
    pub estimate:Estimate,pub(super) pending:Vec<Partial>,
    pub(super) result:Option<Receiver<Result<Option<PathBuf>,String>>>,
    pub(super) reader:Option<Reader>,
}
impl Panel{
    pub fn open(&mut self){
        if self.busy(){return}
        let from_review=self.from_review;
        refresh_location();
        *self=match active().and_then(|d|inventory(&d)){
            Ok(p)=>p,
            Err(e)=>Self{message:e,limit:DEFAULT_LIMIT,offline:true,
                dir:default_dir().and_then(|p|location::configured(&p).ok()).unwrap_or_default(),..Self::default()},
        };
        if self.offline{
            self.disconnected=default_dir().and_then(|p|location::disconnected(&p));
        }
        self.from_review=from_review;
    }
    pub fn review(&mut self,tree:&Arc<scan::Tree>,ids:&[scan::Id]){
        if self.busy(){self.estimate.blocked=true;return}
        self.from_review=false;self.open();
        if self.offline{self.estimate.blocked=true;return}
        if ids.is_empty() || ids.len()>200 || ids.iter().any(|&id|id==0 || id as usize>=tree.nodes.len()){
            self.estimate.blocked=true;self.message=tr!(Recheck).into();return
        }
        let logical=ids.iter().fold(0u64,|sum,&id|sum.saturating_add(tree.at(id).bytes));
        self.estimate=Estimate::new(&self.dir,tree,self.limit,self.used,logical);
        let (tx,rx)=mpsc::channel();
        let live=Arc::new(());let weak=Arc::downgrade(&live);
        let tree=tree.clone();let cart=ids.to_vec();
        let expired=self.expired_at(scan::now());
        let dir=self.dir.clone();
        let lang=crate::lang::current();
        let _=std::thread::Builder::new().name("vault-estimate".into()).spawn(move||{
            crate::lang::set(lang);
            let _=tx.send(measure_review(&dir,&expired,&tree,&cart,weak));
        });
        self.reader=Some(Reader{rx,_live:live});
    }
    pub fn measuring(&self)->bool{self.reader.is_some()}
    pub fn ready(&self)->bool{
        !self.measuring() && !self.busy() && !self.estimate.blocked && !self.offline &&
            !self.estimate.selection.approved.is_empty()
    }
    pub fn reviewed_space(&self)->Option<(u64,u64,u64)>{
        if self.ready(){self.estimate.selection.space}else{None}
    }
    pub fn confirmation(&self,tree:&scan::Tree,cart:&[scan::Id])->Result<Vec<Item>,String>{
        let selection=&self.estimate.selection;
        if !self.ready() || selection.ids!=cart || selection.roots!=shell::roots(tree,cart)?{
            return Err(tr!(Recheck).into())
        }
        Ok(selection.approved.clone())
    }
    pub(super) fn expired_at(&self,now:u64)->Vec<Entry>{
        self.entries.iter().filter(|e|e.expired_at(now)).cloned().collect()
    }
    pub fn take_review(&mut self)->Reviewed{
        let approved=if self.ready(){std::mem::take(&mut self.estimate.selection.approved)}else{Vec::new()};
        self.estimate.blocked=true;
        Reviewed{dir:self.dir.clone(),expired:std::mem::take(&mut self.estimate.expiry).verified,approved}
    }
    pub fn poll_estimate(&mut self){
        let Some(reader)=&self.reader else{return};
        let result=match reader.rx.try_recv(){
            Err(TryRecvError::Empty)=>return,
            Err(TryRecvError::Disconnected)=>Err(changed()),
            Ok(result)=>result,
        };
        match result{
            Ok(m)=>self.estimate.finish(m),
            Err(reason)=>{self.estimate.blocked=true;self.message=reason;}
        }
        self.reader=None;
    }
    pub fn pending_count(&self)->usize{self.pending.len()}
    pub fn pending_bytes(&self)->u64{self.pending.iter().map(|p|p.len).sum()}
    pub fn custom(&self)->bool{default_dir().is_some_and(|p|self.dir!=p)}
    pub fn can_reconnect(&self)->bool{self.offline&&self.disconnected.is_some()}
    pub fn busy(&self)->bool{self.result.is_some()}
    pub fn cancel(&mut self)->bool{
        if self.busy(){return false}
        if self.prompt.is_some()||self.selected.is_some(){self.action(Command::Back);return false}
        true
    }
    pub fn choose_location(&mut self,chosen:PathBuf){
        if self.busy()||self.selected.is_some()||self.prompt.is_some(){return}
        if self.offline{
            if self.can_reconnect(){
                self.path_page=0;
                self.prompt=Some(Prompt::Reconnect(location::candidate(&chosen)));
            }
            return
        }
        if let Some(default)=default_dir(){
            let destination=location::proposed(&default,&chosen);
            if destination!=self.dir{
                self.message.clear();self.path_page=0;
                self.prompt=Some(Prompt::Move{parent:chosen,destination});
            }
        }
    }
    fn start(&mut self,work:Work){
        let (tx,rx)=mpsc::channel();
        let lang=crate::lang::current();
        let reviewed=self.dir.clone();
        let _=std::thread::Builder::new().name("vault-management".into()).spawn(move||{
            crate::lang::set(lang);
            let _=tx.send(work.run(&reviewed));
        });
        self.message.clear();
        self.result=Some(rx);
    }
    pub fn action(&mut self,cmd:Command){
        use Command::*;
        if self.busy(){return}
        if let Path(page)=cmd{self.path_page=page;return}
        if cmd==Back{
            self.path_page=0;self.message.clear();
            if self.prompt.take().is_none(){self.selected=None;}
            return
        }
        if self.prompt.is_some(){
            if cmd!=Confirm{return}
            match self.prompt.clone().unwrap(){
                Prompt::One=>if let Some(row)=self.selected.and_then(|i|self.entries.get(i)){
                    self.start(Work::Delete(vec![row.clone()]));
                }
                Prompt::All=>self.start(Work::Delete(self.entries.clone())),
                Prompt::Interrupted=>self.start(Work::Repair(self.pending.clone())),
                Prompt::Move{parent,..}=>self.start(Work::Move(parent)),
                Prompt::Reconnect(path)=>if let Some(record)=self.disconnected.clone(){
                    self.start(Work::Recover(record,Some(path)));
                },
                Prompt::NewLocal(_)=>if let Some(record)=self.disconnected.clone(){
                    self.start(Work::Recover(record,None));
                },
            }
            return
        }
        if self.offline{
            if cmd==Home && self.can_reconnect(){
                self.path_page=0;
                self.prompt=default_dir().map(Prompt::NewLocal);
            }
            return
        }
        if let Some(i)=self.selected{
            if i>=self.entries.len(){return}
            match cmd{
                Restore=>self.start(Work::Restore(self.entries[i].clone())),
                Remove=>{self.path_page=0;self.prompt=Some(Prompt::One);}
                _=>{}
            }
            return
        }
        self.message.clear();self.path_page=0;
        match cmd {
            Limit(gb) if LIMITS.contains(&gb)=>{
                let saved=(||{
                    let default=default_dir().ok_or_else(invalid)?;
                    let _hold=location::guard(&default)?;
                    if active()?!=self.dir{return Err(tr!(Recheck).into())}
                    set_limit(&self.dir,gb*GB)
                })();
                self.open();
                if let Err(e)=saved {self.message=e;}
            }
            Page(step)=>{
                let last=self.entries.len().saturating_sub(1)/PAGE;
                self.page=self.page.saturating_add_signed(step as isize).min(last);
            }
            Choose(i) if i<self.entries.len()=>self.selected=Some(i),
            Empty if !self.entries.is_empty()=>self.prompt=Some(Prompt::All),
            Repair if !self.pending.is_empty()=>self.prompt=Some(Prompt::Interrupted),
            Home=>if let Some(d)=default_dir(){if let Some(p)=d.parent(){self.choose_location(p.to_owned());}},
            Open if self.dir.is_dir()=>super::super::open_folder(&self.dir),
            _=>{}
        }
    }
    pub fn poll(&mut self)->Option<PathBuf>{
        let result=match self.result.as_ref()?.try_recv(){
            Err(TryRecvError::Empty)=>return None,
            Err(TryRecvError::Disconnected)=>Err(invalid()),
            Ok(v)=>v,
        };
        self.result=None;
        match result{
            Ok(Some(path))=>{*self=Self::default();Some(path)}
            Ok(None)=>{self.open();if self.message.is_empty(){self.message=tr!(VaultFinished).into();}None}
            Err(e)=>{
                if self.prompt.is_some(){self.open();}
                self.message=e;None
            }
        }
    }
}

#[cfg(test)]
#[test]
fn a_failed_review_shows_its_reason_and_long_paths_keep_their_end(){
    let (tx,rx)=mpsc::channel();
    let mut panel=Panel{reader:Some(Reader{rx,_live:Arc::new(())}),..Panel::default()};
    panel.poll_estimate();
    assert!(panel.measuring());
    tx.send(Err("locked".to_owned())).ok().unwrap();
    panel.poll_estimate();
    assert!(panel.estimate.blocked && !panel.measuring());
    assert_eq!(panel.message,"locked");
    assert_eq!(shown(Path::new("short")),"short");
    let long=shown(Path::new(&format!("{}/İz.txt","ö".repeat(200))));
    assert!(long.starts_with('…') && long.ends_with("ö/İz.txt") && long.chars().count()==91);
}
