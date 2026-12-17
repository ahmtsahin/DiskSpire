//! The elevated helper supplies only session-keyed NTFS references and
//! logical lengths. Directory permissions, paths, signatures, hard-link
//! ownership, and all later actions belong to the ordinary user process.
use super::{directory, storage, Method, Progress, Tree};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    io::{self, Error, ErrorKind, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null_mut, sync::{Arc, OnceLock, atomic::Ordering::Relaxed}, time::Instant,
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW};

mod pipe;
mod reader;

const MAX: usize = 10_000_000;
const NTFS_ROOT: u64 = 5;
const MFT_MASK: u64 = (1 << 48) - 1;
const DIRECTORY: u32 = 0x10;
const SKIP: u32 = 0x40 | 0x400 | 0x1000 | 0x40000 | 0x400000;
const MULTIPLE: u64 = 1 << 63;
const MAGIC: &[u8; 8] = b"DSMFT002";
type Key = [u8;16];

fn invalid() -> Error { ErrorKind::InvalidData.into() }
fn active(p: &Progress) -> io::Result<()> {
    if p.cancel.load(Relaxed) { Err(ErrorKind::ConnectionAborted.into()) } else { Ok(()) }
}

fn volume(root: &Path) -> Option<(u8, u32)> {
    let path: Vec<u16> = root.as_os_str().encode_wide().collect();
    let [letter, 58, 92 | 47] = *path.as_slice() else { return None };
    let drive = u8::try_from(letter).ok()?.to_ascii_uppercase();
    if !drive.is_ascii_uppercase() { return None }
    let root16 = [drive as u16, 58, 92, 0];
    let mut serial = 0;
    let mut name = [0u16; 32];
    // SAFETY: local drive path is terminated, serial and name writable.
    // 3 = DRIVE_FIXED. Refuse remote devices, optical media and SUBST roots.
    unsafe {
        if GetDriveTypeW(root16.as_ptr()) != 3 || !storage::scope(root).0 ||
           GetVolumeInformationW(root16.as_ptr(), null_mut(), 0, &mut serial, null_mut(),
               null_mut(), name.as_mut_ptr(), name.len() as u32) == 0 { return None }
    }
    name.starts_with(&[78,84,70,83,0]).then_some((drive,serial))
}

pub fn eligible(root: &Path) -> bool { volume(root).is_some() }

fn blocked(name:&OsStr, attr:u32) -> bool {
    attr & SKIP != 0 || (attr & DIRECTORY != 0 &&
        (name.eq_ignore_ascii_case("$Recycle.Bin") || name.eq_ignore_ascii_case("System Volume Information")))
}

fn file_key(seed: Key, reference: u64) -> Key {
    let digest=Sha256::new().chain_update(seed).chain_update(reference.to_le_bytes()).finalize();
    digest[..16].try_into().unwrap()
}

struct Link { id:u64, next:u32, dir:bool, size:u64 }

#[derive(Default)]
struct Layout {
    root:Option<u64>,
    first:HashMap<u64,u32>,
    links:Vec<Link>,
}

impl Layout {
    fn insert(&mut self, id:u64, parent:u64, name:OsString, attr:u32,
              size:Option<u64>, multi:bool)->io::Result<()> {
        if id & MFT_MASK == NTFS_ROOT {
            if self.root.replace(id).is_some(){return Err(invalid())}
            return Ok(())
        }
        if self.links.len()>=MAX || id==parent || name.is_empty(){return Err(invalid())}
        let dir=attr & DIRECTORY!=0;
        if blocked(&name,attr) || (!dir && size.is_none()) {return Ok(())}
        let size=size.unwrap_or(0);
        if size>=MULTIPLE {return Err(invalid())}
        let next=self.first.insert(parent,self.links.len() as u32).unwrap_or(u32::MAX);
        self.links.push(Link{id,dir,next,size:size | if multi {MULTIPLE}else{0}});
        Ok(())
    }

    fn send(self, seed:Key, out:&mut dyn Write)->io::Result<()> {
        let root=self.root.ok_or_else(invalid)?;
        let mut dirs=HashSet::new();
        let mut links=HashSet::new();
        let mut stack=vec![root];
        let mut batch=Vec::with_capacity(4096);
        while let Some(parent)=stack.pop(){
            if !dirs.insert(parent){return Err(invalid())}
            let mut next=self.first.get(&parent).copied().unwrap_or(u32::MAX);
            while next!=u32::MAX {
                let link=&self.links[next as usize];
                next=link.next;
                if link.dir {
                    stack.push(link.id);
                } else if link.size&MULTIPLE==0 || links.insert(link.id) {
                    batch.push((file_key(seed,link.id),link.size));
                    if batch.len()==4096 { send_batch(out,&batch)?;batch.clear(); }
                }
            }
        }
        if !batch.is_empty(){send_batch(out,&batch)?;}
        out.write_all(&0u32.to_le_bytes())
    }
}

fn send_batch(out:&mut dyn Write,rows:&[(Key,u64)])->io::Result<()>{
    out.write_all(&(rows.len() as u32).to_le_bytes())?;
    for (key,value) in rows{
        out.write_all(key)?;
        out.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

pub fn helper(args:&[String])->io::Result<()>{
    let [_,letter,pid,nonce]=args else{return Err(invalid())};
    let [drive]=*letter.as_bytes() else{return Err(invalid())};
    if !drive.is_ascii_uppercase(){return Err(invalid())}
    pipe::send(drive,pid.parse().map_err(|_|invalid())?,nonce,|out|{
        let root=PathBuf::from(format!("{}:\\",drive as char));
        let identity=volume(&root).ok_or_else(invalid)?;
        let seed:Key=Sha256::digest(nonce.as_bytes())[..16].try_into().unwrap();
        let mut layout=Layout::default();
        out.write_all(MAGIC)?;
        out.write_all(&identity.1.to_le_bytes())?;
        out.write_all(&seed)?;
        out.flush()?;
        reader::enumerate(drive, |buf|{
            reader::parse(buf,|a,b,c,d,e,f|layout.insert(a,b,c,d,e,f))?;
            // A heartbeat also makes cancellation visible to the helper.
            out.write_all(&u32::MAX.to_le_bytes())?;
            out.flush()
        })?;
        if volume(&root)!=Some(identity){return Err(invalid())}
        layout.send(seed,out)
    })
}

fn number(reader:&mut dyn Read)->io::Result<u32>{
    let mut b=[0;4]; reader.read_exact(&mut b)?; Ok(u32::from_le_bytes(b))
}

#[derive(Default)]
struct Index {
    seed:Key,
    rows:HashMap<Key,u64>,
    total:u64,
}

impl Index{
    fn receive(input:&mut dyn Read,p:&Progress,seed:Key)->io::Result<Self>{
        let mut index=Self{seed,..Self::default()};
        loop {
            active(p)?;
            let n=number(input)?;
            if n==0{break}
            if n==u32::MAX{continue}
            if n>4096 || index.rows.len()+n as usize>MAX{return Err(invalid())}
            index.rows.try_reserve(n as usize).map_err(|_|invalid())?;
            for _ in 0..n{
                let mut key=[0;16];
                let mut value=[0;8];
                input.read_exact(&mut key)?;
                input.read_exact(&mut value)?;
                let packed=u64::from_le_bytes(value);
                if index.rows.insert(key,packed).is_some(){return Err(invalid())}
                index.total=index.total.checked_add(packed & !MULTIPLE).ok_or_else(invalid)?;
            }
        }
        Ok(index)
    }

    fn reconcile(&self,tree:&mut Tree,refs:&[(u64,Option<u64>)],p:&Progress)->io::Result<()>{
        if refs.len()!=tree.nodes.len(){return Err(invalid())}
        let mut matched=0;
        for (i,&(reference,allocation)) in refs.iter().enumerate().skip(1){
            if i%16384==0 {active(p)?}
            let node=&tree.nodes[i];
            if reference==0 || node.dir() || node.alias(){continue}
            let old=node.bytes;
            let Some(&v)=self.rows.get(&file_key(self.seed,reference)) else{continue};
            matched+=1;
            let bytes=v & !MULTIPLE;
            if old==bytes && v&MULTIPLE==0 {continue}
            // A second name (even in a non-listable directory) or stale
            // metadata must protect the file and every ancestor from cleanup.
            // Retain original signatures. They are never authority to move data.
            if old!=bytes {
                let s=&mut tree.space;
                s.paths=s.paths.saturating_sub(old).saturating_add(bytes);
                if let Some(allocated)=allocation{
                    s.slack=s.slack.saturating_sub(allocated.saturating_sub(old))
                        .saturating_add(allocated.saturating_sub(bytes));
                    s.savings=s.savings.saturating_sub(old.saturating_sub(allocated))
                        .saturating_add(bytes.saturating_sub(allocated));
                }else{
                    s.unknown=s.unknown.saturating_sub(old).saturating_add(bytes);
                }
            }
            let mut j=i;
            loop {
                let ancestor=&mut tree.nodes[j];
                if old==bytes && ancestor.guarded {break}
                ancestor.guarded=true;
                ancestor.bytes=ancestor.bytes.saturating_sub(old).saturating_add(bytes);
                if j==0 {break}
                j=ancestor.parent as usize;
            }
        }
        if matched==0 && tree.at(0).files!=0 {return Err(invalid())}
        tree.admin_bytes=Some(self.total);
        tree.method=Method::Mft;
        p.bytes.store(tree.at(0).bytes,Relaxed);
        Ok(())
    }
}

/// Names come from the ordinary scan and sizes from the index. Neither is of
/// use alone, so a failed index stops the scan at once. On a slow drive, its
/// error would otherwise stay hidden for minutes.
fn together<T:Send>(p:&Progress,visible:impl FnOnce()->T+Send,index:impl FnOnce()->io::Result<Index>)->io::Result<(Index,T)>{
    std::thread::scope(|s|{
        let worker=s.spawn(visible);
        let index=index();
        // Leave `cancel` alone. It tells the caller whether the user asked to
        // stop, which can still happen while the scan winds down.
        if index.is_err() {p.abort.store(true,Relaxed);}
        let visible=worker.join();
        Ok((index?,visible.map_err(|_|invalid())?))
    })
}

/// A full user-visible tree is needed for search, comparisons and reports.
/// Resolve names and read the index concurrently, only after UAC approval.
/// No privileged name, unreadable subtree or volume-wide total enters history.
pub fn scan(root:&Path,p:Arc<Progress>,threads:usize,started:&OnceLock<Instant>)->Result<Tree,String>{
    let identity=volume(root).ok_or(tr!(NtfsUnavailable))?;
    let result=pipe::receive(identity.0,&p,|input|{
        let mut magic=[0;8];
        input.read_exact(&mut magic)?;
        if &magic!=MAGIC || number(input)?!=identity.1{return Err(invalid())}
        let mut seed=[0;16];
        input.read_exact(&mut seed)?;
        started.get_or_init(Instant::now);
        together(&p,||directory::indexed(root,p.clone(),threads),||Index::receive(input,&p,seed))
    });
    let (index,visible)=result.map_err(|e|{
        if p.cancel.load(Relaxed){tr!(ScanStopped)}
        else if e.raw_os_error()==Some(1223) || e.kind()==ErrorKind::PermissionDenied{tr!(NtfsDenied)}
        else{tr!(NtfsFailed)}
    })?;
    let (mut tree,ids)=visible?;
    if volume(root)!=Some(identity){return Err(tr!(NtfsChanged).into())}
    index.reconcile(&mut tree,&ids,&p).map_err(|_|tr!(NtfsFailed))?;
    Ok(tree)
}

#[cfg(test)]
mod tests{
    use super::*;
    fn packet()->Vec<u8>{
        let mut layout=Layout::default();
        for (id,parent,name,dir,size,links) in [
            (5,5,"",true,None,false),
            (30,5,"Pictures",true,None,false),
            (31,5,"Archive",true,None,false),
            (32,5,"$RECYCLE.BIN",true,None,false),
            (33,32,"private.txt",false,Some(55),false),
            (34,30,"α🌅.jpg",false,Some(123),true),
            (34,31,"α🌅.jpg",false,Some(123),true),
            (35,30,"unknown",false,None,false),
            (36,30,"empty",false,Some(0),false),
            (37,31,"unlisted",false,Some(40),false),
        ]{
            layout.insert(id,parent,name.into(),if dir{16}else{0},size,links).unwrap()
        }
        let mut wire=Vec::new();
        layout.send([42;16],&mut wire).unwrap();
        wire
    }
    fn decode(mut data:&[u8])->io::Result<Index>{
        Index::receive(&mut data,&Progress::default(),[42;16])
    }
    #[test]
    fn anonymous_index_deduplicates_names_and_keeps_protected_totals_separate(){
        let b=packet();
        assert!(!b.windows(8).any(|s|s==b"Pictures"));
        let i=decode(&b).unwrap();
        assert_eq!(i.total,163);
        assert_eq!(i.rows.len(),3);
        assert_eq!(i.rows[&file_key(i.seed,34)],123|MULTIPLE);
        assert_eq!(i.rows[&file_key(i.seed,36)],0);
        let mut dir=super::super::Node::windows("root".into(),0,DIRECTORY,0,0,0,0);
        dir.start=1;
        dir.end=2;
        let f=super::super::Node::windows("known".into(),0,0,100,0,0,0);
        let mut tree=Tree{nodes:vec![dir,f],..Tree::default()};
        tree.space.paths=100;
        tree.space.charge(100,4096);
        tree.finish();
        i.reconcile(&mut tree,&[(0,None),(34,Some(4096))],&Progress::default()).unwrap();
        assert_eq!(tree.admin_bytes,Some(163));
        assert_eq!((tree.at(0).bytes,tree.at(0).files,tree.nodes.len()),(123,1,2));
        assert_eq!((tree.space.paths,tree.space.slack),(123,4096-123));
        assert!(tree.nodes.iter().all(|n|n.guarded));
        assert!(!tree.historical);
        assert_eq!(tree.method,Method::Mft);
    }

    #[test]
    fn malformed_or_cancelled_indexes_cannot_be_installed(){
        for name in ["C:","C:\\tmp","\\\\server\\share","\\\\.\\C:","X:\\..\\"]{
            assert!(!eligible(Path::new(name)));
        }
        let b=packet();
        for n in 0..b.len(){assert!(decode(&b[..n]).is_err());}
        assert!(decode(&4097u32.to_le_bytes()).is_err());
        let mut dup=b.clone();
        dup.copy_within(4..20,28);
        assert!(decode(&dup).is_err());
        let p=Progress::default();
        p.cancel.store(true,Relaxed);
        assert!(Index::receive(&mut b.as_slice(),&p,[42;16]).is_err());
    }

    #[test]
    fn a_failed_index_stops_the_folder_scan_and_keeps_its_own_error(){
        // The user stops never, before the failure, or while the folder scan
        // is still finishing because of it.
        for (before,late) in [(false,false),(true,false),(false,true)]{
            let p=Progress::default();
            let start=Instant::now();
            let slow=std::time::Duration::from_secs(5);
            let scan=||{
                while !p.stopped() && start.elapsed()<slow{
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                if late {p.cancel.store(true,Relaxed);}
            };
            let index=||{
                if before {p.cancel.store(true,Relaxed);}
                Err(ErrorKind::BrokenPipe.into())
            };
            assert_eq!(together(&p,scan,index).err().unwrap().kind(),ErrorKind::BrokenPipe);
            assert!(start.elapsed()<slow,"the folder scan ran to its end");
            // Only a stop request from the user is still visible afterwards.
            assert_eq!(p.cancel.load(Relaxed),before||late);
        }
        let (index,names)=together(&Progress::default(),||7,||Ok(Index{total:5,..Index::default()})).unwrap();
        assert_eq!((index.total,names),(5,7));
    }

    #[test]
    fn both_engines_keep_nested_tools_and_cleanup_in_the_normal_explorer() {
        use crate::{app::{Action,App,Dialog,insights::{Command,Content}},history,shell};
        use std::{fs,io::Write};
        let base=crate::tests::fixture("drive-tools");
        let root=base.join("input");
        let sub=root.join("photos");
        fs::create_dir_all(&sub).unwrap();
        if !eligible(root.ancestors().last().unwrap()){
            fs::remove_dir_all(base).unwrap();
            return
        }
        fs::write(root.join("one.bin"),b"identical").unwrap();
        fs::write(sub.join("two.bin"),b"identical").unwrap();
        let archive=root.join("album.zip");
        let mut writer=zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        writer.start_file("nested/a.txt",zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"example").unwrap();
        drop(writer.finish().unwrap());
        let expected=super::super::scan_with(&root,Default::default(),1).unwrap();
        for mode in [Method::Automatic,Method::Mft] {
            let (mut tree,ids)=directory::fixture_index(&root).unwrap();
            if mode==Method::Mft {
                let mut index=Index::default();
                for (n,&(id,_)) in tree.nodes.iter().zip(&ids) {
                    if !n.dir(){index.rows.insert(file_key(index.seed,id),n.bytes);}
                }
                index.total=tree.at(0).bytes+123_456;
                index.reconcile(&mut tree,&ids,&Progress::default()).unwrap();
            }
            assert_eq!(tree.method,mode);
            assert_eq!(tree.at(0).bytes,expected.at(0).bytes);
            let store=base.join("history");
            history::save(&store,&tree).unwrap().unwrap();
            let snaps=history::all(&store,&root).0;
            let snap=history::read(snaps.last().unwrap(),&root).unwrap();
            assert_eq!(snap.at(0).bytes,expected.at(0).bytes);
            assert!(snap.admin_bytes.is_none());
            let mut app=App::new();app.install(tree);
            assert_eq!(app.scan_mode(),mode);
            assert!(app.archive.is_none() && !app.live.historical);
            let live=app.live.clone();
            for action in [Action::Search,Action::Forecast,Action::Duplicates] {
                app.action(action);
                assert!(Arc::ptr_eq(&app.insights.as_ref().unwrap().tree,&live));
                if action==Action::Duplicates {
                    app.action(Action::Insight(Command::Verify));
                    let start=Instant::now();
                    while app.insights.as_ref().unwrap().pending(){
                        assert!(start.elapsed().as_secs()<10);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        app.advance(0.01);
                    }
                    assert_eq!(app.insights.as_ref().unwrap().ids().len(),2);
                    app.action(Action::Insight(Command::Similar));
                    assert!(matches!(app.insights.as_ref().unwrap().content,Content::Photos(_)));
                }
                app.action(Action::Cancel);
            }
            app.action(Action::SpaceReport);
            assert_eq!(app.dialog,Dialog::Space);
            app.action(Action::Cancel);
            let id=live.top(0).into_iter().find(|&i|live.path(i)==archive).unwrap();
            app.open_archive(id,true).unwrap();
            assert_eq!(app.tree().at(0).files,1);
            app.action(Action::Cancel);
            let i=app.ids.iter().position(|&i|live.path(i)==sub).unwrap();
            app.select(i);app.action(Action::Dive);
            assert_eq!(live.path(app.id()),sub.join("two.bin"));
            app.action(Action::Toggle);
            assert_eq!(app.cart,vec![app.id()]);
            let selected=shell::plan(&live,&app.cart).unwrap();
            shell::recheck(&selected).unwrap();
            fs::write(sub.join("two.bin"),b"changed").unwrap();
            assert!(shell::recheck(&selected).is_err());
            fs::write(sub.join("two.bin"),b"identical").unwrap();
        }
        fs::remove_dir_all(base).unwrap();
    }
}
