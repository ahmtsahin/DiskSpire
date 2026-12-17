//! Both the interactive scanner and the OS-scheduled worker publish here.
//! Never read file contents or start a watcher in order to evaluate a rule.
use super::{base,lock,write_atomic,Config};
use crate::{history::{Saved,Volume},scan::{self,Tree}};
use std::{fs,io::{self,Read},path::{Component,Path,PathBuf}};

const FILE:&str="growth-v1.txt";
const LIMIT:usize=50;
const MAX_BYTES:u64=8*1024*1024;
const HEADER:&str="DiskSpire growth 1";

#[derive(Clone,Debug)]
pub struct Event {
    pub root:PathBuf,pub time:u64,pub before:u64,pub after:u64,pub read:bool,
    pub snapshots:[u64;2],
}
impl Event {
    pub fn delta(&self)->u64{self.after.saturating_sub(self.before)}
}
#[derive(Default,Clone)]
pub struct Log{
    pub events:Vec<Event>,pub enabled:bool,pub threshold:u64,pub page:usize,pub sample:bool,
    pub error:bool,
}
impl Log{
    pub const PAGE:usize=5;
    pub fn unread(&self)->usize{self.events.iter().filter(|e|!e.read).count()}
    pub fn demo()->Self{
        let at=scan::now();
        let mut events=Vec::new();
        for(i,(root,start,end))in [(tr!(Projects),42u64,58u64),(tr!(Games),140,180),(tr!(Videos),82,94)].into_iter().enumerate(){
            events.push(Event{root:root.into(),time:at.saturating_sub((1+i as u64*22)*3600),
                before:start*1_000_000_000,after:end*1_000_000_000,read:i!=0,snapshots:[0,0]});
        }
        Self{enabled:true,threshold:10_000_000_000,events,sample:true,..Self::default()}
    }
    pub fn open()->Self{
        let load=||->Result<Self,String>{
            let dir=base()?;
            let cfg=Config::read(&dir)?;
            let state=State::read(&dir).map_err(|e|e.to_string())?;
            Ok(Self{events:state.events,enabled:cfg.growth,threshold:cfg.threshold_mb as u64*1_000_000,..Self::default()})
        };
        load().unwrap_or_else(|_|Self{error:true,..Self::default()})
    }
    pub fn acknowledge(&mut self,clear:bool){
        if self.sample{return}
        let update=||->Result<(),String>{
            let dir=base()?;
            let _guard=lock(&dir,"growth.lock").map_err(|e|e.to_string())?;
            let mut state=State::read(&dir).map_err(|e|e.to_string())?;
            // A scheduled run may have posted a new alert since the list opened.
            state.events.retain_mut(|row|{
                if self.events.iter().any(|e|e.root==row.root && e.snapshots==row.snapshots){
                    row.read=true;
                    return !clear
                }
                true
            });
            state.save(&dir).map_err(|e|e.to_string())
        };
        if update().is_err(){self.error=true;}else{*self=Self::open();}
    }
}

/// Items that a scan could not read. One that can be read the next time adds
/// bytes that are not new, so it restarts the baseline. Links, online-only
/// files and whatever else every scan leaves out never counted at all.
#[derive(Debug,Default)]
struct Gaps{digest:u64,paths:Option<Vec<String>>}
impl Gaps{
    // A drive seen from another account can have any number of them. Compare
    // such a list by its digest only, which still recognizes an equal one.
    const PATHS:usize=2000;
    const BYTES:usize=400_000;

    fn new(unreadable:&[PathBuf])->Self{
        let digest=if unreadable.is_empty(){0}else{scan::digest(unreadable)};
        let paths=unreadable.iter().map(|p|p.to_str().filter(|s|!s.chars().any(char::is_control)).map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .filter(|v|v.len()<=Self::PATHS && v.iter().map(String::len).sum::<usize>()<=Self::BYTES);
        Self{digest,paths}
    }

    /// Read a list back from the log. Each of its paths is looked up on disk
    /// later, so a damaged or edited record must not lead out of the folder.
    /// Without its list, the baseline restarts unless nothing has changed.
    fn saved(digest:u64,list:Option<&str>)->Self{
        let paths=list.map(|s|s.split('\t').map(str::to_owned).collect::<Vec<_>>())
            .filter(|v|v.len()<=Self::PATHS && v.iter().all(|p|Self::below(Path::new(p))));
        Self{digest,paths}
    }
    /// Nothing but plain names, as `scan::below` writes them.
    fn below(path:&Path)->bool{
        path.components().next().is_some() && path.components().all(|c|match c{
            #[cfg(windows)]
            Component::Normal(name)=>scan::addressable(name),
            #[cfg(unix)]
            Component::Normal(_)=>true,
            _=>false,
        })
    }

    /// Whether no scan of this folder can find the item any more. Follow the
    /// path name by name, because a folder on the way can have become a link.
    /// Scans leave links out, and their targets are none of our business.
    fn gone(root:&Path,path:&str)->bool{
        let mut at=root.to_owned();
        for name in Path::new(path).components(){
            at.push(name);
            match fs::symlink_metadata(scan::exact(&at)){
                Ok(m) if scan::is_link(&m)=>return true,
                Ok(_)=>{},
                Err(e)=>return matches!(e.kind(),io::ErrorKind::NotFound|io::ErrorKind::NotADirectory),
            }
        }
        false
    }

    /// False if anything from this scan could count as growth in the next one.
    /// An item that is gone adds nothing, and neither does a new gap.
    fn stay_closed(&self,next:&Self,root:&Path)->bool{
        if self.digest==0 || self.digest==next.digest{return true}
        let Some(before)=&self.paths else{return false};
        let now:std::collections::HashSet<_>=next.paths.iter().flatten().collect();
        before.iter().all(|p|now.contains(p) || Self::gone(root,p))
    }
}

#[derive(Debug)]
struct Baseline {key:u64,volume:u64,total:u64,bytes:u64,time:u64,gaps:Gaps}
#[derive(Default)]
struct State{baselines:Vec<Baseline>,events:Vec<Event>}
fn invalid()->io::Error{io::Error::from(io::ErrorKind::InvalidData)}
fn number(s:Option<&str>)->io::Result<u64>{s.ok_or_else(invalid)?.parse().map_err(|_|invalid())}

impl State{
    fn read(dir:&Path)->io::Result<Self>{
        let mut state=Self::default();
        let path=dir.join(FILE);
        match fs::symlink_metadata(&path){
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(state),
            Ok(m) if m.is_file()&&!scan::is_link(&m)&&m.len()<=MAX_BYTES=>{},
            _=>return Err(invalid()),
        }
        let mut text=String::new();
        fs::File::open(path)?.take(MAX_BYTES+1).read_to_string(&mut text)?;
        let mut lines=text.lines();
        if lines.next()!=Some(HEADER){return Err(invalid())}
        for line in lines{
            let mut cols=line.splitn(8,'\t');
            match cols.next(){
                Some("B") if state.baselines.len()<super::MAX_FOLDERS=>{
                    let [key,volume,total,bytes,time]=[number(cols.next())?,number(cols.next())?,
                        number(cols.next())?,number(cols.next())?,number(cols.next())?];
                    let digest=cols.next().map(|s|number(Some(s))).transpose()?.unwrap_or(0);
                    // Earlier versions stored no paths and ignore this last column.
                    state.baselines.push(Baseline{key,volume,total,bytes,time,gaps:Gaps::saved(digest,cols.next())});
                }
                Some("A") if state.events.len()<LIMIT=>{
                    let time=number(cols.next())?;let before=number(cols.next())?;let after=number(cols.next())?;
                    let read=number(cols.next())?;
                    let snapshots=[number(cols.next())?,number(cols.next())?];
                    let root=PathBuf::from(cols.next().ok_or_else(invalid)?);
                    if read>1 || after<=before || !super::valid_path(&root) || snapshots[0]>=snapshots[1]
                        || snapshots[1]/1_000_000!=time{return Err(invalid())}
                    state.events.push(Event{time,before,after,read:read==1,root,snapshots});
                }
                _=>return Err(invalid()),
            }
        }
        Ok(state)
    }
    fn save(&self,dir:&Path)->io::Result<()>{
        use std::fmt::Write;
        let mut text=format!("{HEADER}\n");
        for b in &self.baselines {
            write!(text,"B\t{}\t{}\t{}\t{}\t{}\t{}",b.key,b.volume,b.total,b.bytes,b.time,b.gaps.digest).unwrap();
            for p in b.gaps.paths.iter().flatten(){write!(text,"\t{p}").unwrap();}
            text.push('\n');
        }
        for e in &self.events{
            writeln!(text,"A\t{}\t{}\t{}\t{}\t{}\t{}\t{}",e.time,e.before,e.after,e.read as u8,
                e.snapshots[0],e.snapshots[1],e.root.display()).unwrap();
        }
        if text.len()as u64>MAX_BYTES{return Err(invalid())}
        write_atomic(dir,FILE,&text)
    }
    fn update(&mut self,cfg:&Config,root:&Path,bytes:u64,volume:Option<Volume>,time:u64,gaps:Gaps)->Option<Event>{
        let key_for=|p:&Path|scan::digest(&(cfg.arm,p));
        self.baselines.retain(|b|cfg.folders.iter().any(|p|b.key==key_for(p)));
        let key=key_for(root);
        let prior=self.baselines.iter().position(|b|b.key==key).map(|i|self.baselines.swap_remove(i));
        if prior.as_ref().is_some_and(|b|time<=b.time){
            // A concurrent scan may have finished writing the newer baseline first.
            self.baselines.push(prior.unwrap());
            return None
        }
        // A measurement of unknown extent breaks the chain. It cannot manufacture
        // a jump when the missing part returns on the next scan.
        let v=volume?;
        let jump=prior.filter(|old|v.id==old.volume && v.total==old.total &&
            bytes.saturating_sub(old.bytes)>=cfg.threshold_mb as u64*1_000_000 &&
            old.gaps.stay_closed(&gaps,root));
        self.baselines.push(Baseline{key,volume:v.id,total:v.total,bytes,time,gaps});
        let old=jump?;
        let event=Event{time:time/1_000_000,root:root.to_owned(),before:old.bytes,after:bytes,read:false,
            snapshots:[old.time,time]};
        self.events.insert(0,event.clone());self.events.truncate(LIMIT);Some(event)
    }
}

pub(super) fn remove_baselines(dir:&Path,prior:&Config,next:&Config)->Result<(),String>{
    let _guard=lock(dir,"growth.lock").map_err(|_|tr!(AlertUnavailable))?;
    let mut state=State::read(dir).map_err(|_|tr!(AlertUnavailable))?;
    let old=state.baselines.len();
    state.baselines.retain(|b|next.folders.iter().any(|p|b.key==scan::digest(&(prior.arm,p.as_path()))));
    if old!=state.baselines.len(){state.save(dir).map_err(|_|tr!(AlertUnavailable))?;}
    Ok(())
}
fn same_root(a:&Path,b:&Path)->bool{
    #[cfg(windows)]
    return a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
    #[cfg(unix)]
    return a==b;
}

/// Run on the scan worker after successful publication. No file or lock is
/// created when disabled, on replay, or for roots outside the opt-in list.
pub(crate) fn record(dir:&Path,tree:&Tree,saved:Saved)->Result<Option<Event>,String>{
    if tree.sample||tree.historical{return Ok(None)}
    let cfg=Config::read(dir)?;
    if !cfg.growth{return Ok(None)}
    let Some(root)=cfg.folders.iter().find(|r|same_root(r,&tree.root)) else{return Ok(None)};
    let volume=if tree.at(0).skipped==tree.space.known_skips{
        saved.volume
    }else{None};
    let event={
        let _guard=lock(dir,"growth.lock").map_err(|_|tr!(AlertUnavailable))?;
        if Config::read(dir)?!=cfg{return Ok(None)}
        let mut state=State::read(dir).map_err(|_|tr!(AlertUnavailable))?;
        let next=state.update(&cfg,root,tree.at(0).bytes,volume,saved.id,Gaps::new(&tree.unreadable));
        state.save(dir).map_err(|_|tr!(AlertUnavailable))?;
        next
    };
    Ok(event)
}

pub(crate) fn deliver(dir:&Path,event:&Event){
    if Config::read(dir).is_ok_and(|cfg|cfg.growth && cfg.desktop &&
        cfg.folders.iter().any(|root|same_root(root,&event.root))){
        crate::notify::growth(&event.root,event.delta());
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::schedule::tests::Fixture;

    #[test]
    fn growth_is_reported_whatever_the_scans_always_leave_out(){
        let f=Fixture::new();
        let mut c=f.config();c.growth=true;c.threshold_mb=100;
        c.commit(&f.store,|_|Ok(())).unwrap();
        let junk=f.data.join("$recycle.bin");
        fs::create_dir(&junk).unwrap();
        let measure=|n:u64|{
            fs::File::create(f.data.join("file")).unwrap().set_len(n*100_000_000).unwrap();
            let t=if n%2==0{scan::scan_with(&f.data,Default::default(),2).unwrap()}
                else{scan::background::measure(&f.data,||false).unwrap().0};
            let saved=crate::history::save(&f.store.join("history"),&t).unwrap().unwrap();
            record(&f.store,&t,saved).unwrap().is_some()
        };
        assert!(!measure(0));
        assert!(measure(1),"unchanged exclusions must allow growth");
        fs::rename(&junk,f.data.join("System Volume Information")).unwrap();
        assert!(measure(2),"an item that never counted cannot hide growth");
        assert!(measure(3));
    }

    /// Nobody can list this folder until the returned guard is dropped.
    #[cfg(windows)]
    fn closed(path:&Path)->fs::File{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS,FILE_LIST_DIRECTORY};
        fs::OpenOptions::new().access_mode(FILE_LIST_DIRECTORY).share_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path).unwrap()
    }
    #[cfg(unix)]
    struct Closed(PathBuf);
    #[cfg(unix)]
    impl Closed{
        fn mode(&self,mode:u32)->io::Result<()>{
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.0,fs::Permissions::from_mode(mode))
        }
    }
    #[cfg(unix)]
    impl Drop for Closed{fn drop(&mut self){let _=self.mode(0o700);}}
    #[cfg(unix)]
    fn closed(path:&Path)->Closed{let c=Closed(path.to_owned());c.mode(0).unwrap();c}

    #[test]
    fn only_a_folder_that_can_be_read_again_restarts_the_baseline(){
        #[cfg(unix)]
        if unsafe{libc::geteuid()}==0{return} // root can list every folder
        let f=Fixture::new();
        let mut c=f.config();c.growth=true;c.threshold_mb=100;
        c.commit(&f.store,|_|Ok(())).unwrap();
        let measure=|size:u64|{
            let mut t=if size%2==0{scan::background::measure(&f.data,||false).unwrap().0}
                else{scan::scan_with(&f.data,Default::default(),2).unwrap()};
            // Pretend to grow by one threshold each time, without filling the disk.
            t.nodes[0].bytes=size*100_000_000;
            let saved=crate::history::save(&f.store.join("history"),&t).unwrap().unwrap();
            (t.unreadable.len(),record(&f.store,&t,saved).unwrap().is_some())
        };
        let folder=|name:&str|{let p=f.data.join(name);fs::create_dir(&p).unwrap();p};
        let (first,second)=(folder("first"),folder("second"));
        assert_eq!(measure(1),(0,false));
        // A folder closes, then another one. That can only lower the total.
        let mut held=vec![closed(&first)];
        assert_eq!(measure(2),(1,true));
        held.push(closed(&second));
        assert_eq!(measure(3),(2,true));
        // One of them is gone for good.
        held.remove(0);fs::remove_dir(&first).unwrap();
        assert_eq!(measure(4),(1,true));
        // The other opens. Its contents may have been there all along.
        held.clear();
        assert_eq!(measure(5),(0,false));
        assert_eq!(measure(6),(0,true));
    }

    #[test]
    fn unreadable_paths_survive_the_log_and_long_lists_fall_back_to_their_digest(){
        let f=Fixture::new();
        let c=f.config();
        let v=Volume{id:1,total:10_000_000_000,free:1_000_000_000};
        let list=|n:usize|(0..n).map(|i|PathBuf::from(format!("İç klasör {i}"))).collect::<Vec<_>>();
        for n in [0,3,Gaps::PATHS+1]{
            let mut state=State::default();
            state.update(&c,&f.data,5,Some(v),1,Gaps::new(&list(n)));
            state.save(&f.root).unwrap();
            let gaps=State::read(&f.root).unwrap().baselines.remove(0).gaps;
            assert_eq!(gaps.paths.map_or(0,|p|p.len()),if n==3{3}else{0});
            assert_eq!(gaps.digest,Gaps::new(&list(n)).digest);
        }
        // An equal long list still compares. A different one cannot be checked.
        let (long,other)=(list(Gaps::PATHS+1),list(Gaps::PATHS+2));
        assert!(Gaps::new(&long).stay_closed(&Gaps::new(&long),&f.data));
        assert!(!Gaps::new(&long).stay_closed(&Gaps::new(&other),&f.data));
        // An earlier record restarts once, unless nothing was left out.
        fs::write(f.root.join(FILE),format!("{HEADER}\nB\t1\t2\t3\t4\t5\t6\nB\t1\t2\t3\t4\t5\t0\n")).unwrap();
        let old=State::read(&f.root).unwrap().baselines;
        assert!(!old[0].gaps.stay_closed(&Gaps::default(),&f.data));
        assert!(old[1].gaps.stay_closed(&Gaps::default(),&f.data));
    }
    #[test]
    fn a_damaged_record_never_looks_outside_the_tracked_folder(){
        let f=Fixture::new();
        let outside=f.root.join("outside");
        let saved=|list:&str|{
            fs::write(f.root.join(FILE),format!("{HEADER}\nB\t1\t2\t3\t4\t5\t6\t{list}\n")).unwrap();
            State::read(&f.root).unwrap().baselines.remove(0).gaps
        };
        let absolute=outside.to_str().unwrap().to_owned();
        let mut bad=vec!["../outside","a/../../outside",absolute.as_str(),"/","",".","inside\t../outside"];
        if cfg!(windows){bad.extend([r"\\server\share\x",r"\\?\C:\x",r"C:x",r"\x","file:stream"]);}
        for list in bad{
            // Present or not, the place outside must make no difference.
            for present in [false,true]{
                if present{fs::create_dir(&outside).unwrap();}
                let gaps=saved(list);
                assert!(gaps.paths.is_none(),"{list:?}");
                assert!(!gaps.stay_closed(&Gaps::default(),&f.data),"{list:?}");
                if present{fs::remove_dir(&outside).unwrap();}
            }
        }
        assert!(saved(&vec!["x";Gaps::PATHS+1].join("\t")).paths.is_none());
        // Names that a scan can write keep working.
        for list in ["gone","İç klasör/b. ","a\tb"]{
            let gaps=saved(list);
            assert_eq!(gaps.paths.as_ref().unwrap().join("\t"),list);
            assert!(gaps.stay_closed(&Gaps::default(),&f.data),"{list:?}");
        }
        fs::create_dir(f.data.join("gone")).unwrap();
        assert!(!saved("gone").stay_closed(&Gaps::default(),&f.data));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_became_a_link_is_gone_and_its_target_is_not_visited(){
        let f=Fixture::new();
        let outside=f.root.join("outside");
        fs::create_dir_all(outside.join("child")).unwrap();
        std::os::unix::fs::symlink(&outside,f.data.join("folder")).unwrap();
        for path in ["folder","folder/child","folder/missing"]{assert!(Gaps::gone(&f.data,path),"{path}");}
        fs::create_dir(f.data.join("real")).unwrap();
        assert!(!Gaps::gone(&f.data,"real") && Gaps::gone(&f.data,"real/missing"));
    }
    #[test]
    fn growth_fix_keep_existing_folder_when_adding_another(){
        let f=Fixture::new();
        let mut e=super::super::Editor::default();
        e.draft.growth=true;e.draft.threshold_mb=100;
        e.add(f.data.clone()).unwrap();
        let save=|e:&mut super::super::Editor|e.save_at(&f.store,|_|panic!("manual")).unwrap();
        save(&mut e);
        let measure=|n:u64|{
            fs::File::create(f.data.join("file")).unwrap().set_len(n*100_000_000).unwrap();
            let t=scan::scan_with(&f.data,Default::default(),1).unwrap();
            let saved=crate::history::save(&f.store.join("history"),&t).unwrap().unwrap();
            record(&f.store,&t,saved).unwrap().is_some()
        };
        assert!(!measure(0));
        let other=f.root.join("other");fs::create_dir(&other).unwrap();
        e.add(other).unwrap();save(&mut e);
        assert!(measure(1),"adding a second folder lost the first baseline");
        e.draft.folders.remove(0);save(&mut e);
        e.add(f.data.clone()).unwrap();save(&mut e);
        assert!(!measure(2),"a removed folder must restart");
    }

    #[test]
    fn disabled_and_out_of_scope_produce_no_state(){
        let f=Fixture::new();
        let t=scan::scan_with(&f.data,Default::default(),1).unwrap();
        let saved=Saved{id:1,volume:None};
        assert!(record(&f.store,&t,saved).unwrap().is_none());
        assert!(!f.store.exists());
        let mut c=f.config();c.enabled=false;c.growth=true;c.folders=vec![f.root.clone()];
        c.commit(&f.store,|_|panic!("manual alerts must not register a task")).unwrap();
        assert!(record(&f.store,&t,saved).unwrap().is_none());
        assert!(!f.store.join(FILE).exists());
    }
    #[test]
    fn a_complete_same_volume_measurement_is_required_and_only_the_delta_counts(){
        let f=Fixture::new();let mut c=f.config();c.growth=true;c.threshold_mb=100;
        let mut state=State::default();let v=Volume{id:123,total:10_000_000_000,free:1_000_000_000};
        let mb=1_000_000;
        let mut update=|c:&Config,bytes,volume,time|state.update(c,&f.data,bytes,volume,time,Gaps::default());
        assert!(update(&c,50*mb,Some(v),0).is_none());
        assert!(update(&c,149*mb,Some(v),1).is_none());
        assert_eq!(update(&c,249*mb,Some(v),2).unwrap().delta(),100*mb);
        assert!(update(&c,249*mb,Some(v),3).is_none());
        assert!(update(&c,1,None,4).is_none());
        assert!(update(&c,500*mb,Some(v),5).is_none());
        assert!(update(&c,900*mb,Some(Volume{id:124,..v}),6).is_none());
        c.arm=7;
        assert!(update(&c,1500*mb,Some(v),7).is_none());
        state.save(&f.root).unwrap();
        let saved=State::read(&f.root).unwrap();
        assert_eq!(saved.events.len(),1);assert_eq!(saved.events[0].root,f.data);
    }
}
