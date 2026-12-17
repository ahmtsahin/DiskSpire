//! Relocate an undo vault only after an explicit user confirmation. The
//! per-account lock always lives beside history, even on a removable vault.
//! The old location stays authoritative until an atomic pointer switch.
use super::*;
use std::path::Component;

const POINTER:&str="vault-location-v1.txt";
const LOCK:&str="vault-location.lock";
const MARKER:&str=".diskspire-location";
const CUSTOM:&str="DiskSpire-Vault";
const MAGIC:&str="DiskSpire location 1";
const MAX_TEXT:u64=128*1024;
type Id=(u64,u64);
type ResultOf<T>=Result<T,String>;

fn blocked()->String{tr!(VaultMoveBlocked).into()}
fn offline()->String{tr!(VaultOffline).into()}
fn data(default:&Path)->ResultOf<&Path>{default.parent().ok_or_else(invalid)}

fn legal(path:&Path)->bool{
    #[cfg(windows)]
    if !matches!(path.components().next(),Some(Component::Prefix(p))
        if matches!(p.kind(),std::path::Prefix::Disk(_))){return false}
    path.is_absolute() && path.to_str().is_some_and(|s|!s.chars().any(|c|c.is_control()||
        matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))) &&
        path.components().all(|c|match c{
            Component::ParentDir=>false,
            #[cfg(windows)]
            Component::Normal(n)=>{
                let text=n.to_string_lossy();
                !text.contains(':') && !text.ends_with(['.',' '])
            }
            _=>true,
        })
}

fn contains(a:&Path,b:&Path)->bool{
    #[cfg(windows)]
    return a.components().zip(b.components()).all(|(x,y)|
        x.as_os_str().to_string_lossy().to_lowercase()==y.as_os_str().to_string_lossy().to_lowercase())
        && a.components().count()<=b.components().count();
    #[cfg(unix)]
    return b.starts_with(a);
}

fn overlaps(a:&Path,b:&Path)->bool{contains(a,b)||contains(b,a)}

pub(super) fn proposed(default:&Path,chosen:&Path)->PathBuf{
    if default.parent().is_some_and(|p|contains(p,chosen)&&contains(chosen,p)){
        default.to_owned()
    }else{chosen.join(CUSTOM)}
}

fn identity(path:&Path)->ResultOf<Id>{
    let (meta,id)=super::super::metadata_identity(path)?;
    if scan::is_link(&meta) || !(meta.is_dir()||meta.is_file()){return Err(invalid())}
    Ok(id)
}

fn absent(path:&Path)->bool{
    matches!(fs::symlink_metadata(path),Err(e) if e.kind()==io::ErrorKind::NotFound)
}

/// All mutations take this lock before resolving the current vault and
/// taking that vault's own lock. Inspecting the vault requires no writes.
pub(super) fn guard(default:&Path)->ResultOf<File>{
    let dir=data(default)?;
    safe_parents(dir)?;
    let mut maker=fs::DirBuilder::new();
    #[cfg(unix)]
    maker.mode(0o700);
    maker.recursive(true).create(dir).map_err(disk)?;
    safe_parents(dir)?;
    let path=dir.join(LOCK);
    if !absent(&path){regular(&path)?;identity(&path)?;}
    let file=file_options().write(true).create(true).truncate(false).open(&path).map_err(disk)?;
    if file.metadata().map_err(disk)?.len()!=0{return Err(invalid())}
    file.try_lock().map_err(|_|invalid())?;
    Ok(file)
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Location{
    dir:PathBuf,
    token:String,
}

fn read_text(path:&Path)->ResultOf<String>{
    let mut s=String::new();
    regular(path)?.take(MAX_TEXT+1).read_to_string(&mut s).map_err(disk)?;
    if s.len()as u64>MAX_TEXT{return Err(invalid())}
    Ok(s)
}

/// Read the saved spelling even if the device has gone offline. Never
/// resolve a damaged pointer to a fresh, apparently empty default vault.
fn read(default:&Path)->ResultOf<Option<Location>>{
    let parent=data(default)?;
    safe_parents(parent)?;
    let pointer=parent.join(POINTER);
    if absent(&pointer){return Ok(None)}
    let s=read_text(&pointer)?;
    let mut lines=s.lines();
    if lines.next()!=Some(MAGIC){return Err(invalid())}
    let token=lines.next().ok_or_else(invalid)?;
    let dir=PathBuf::from(lines.next().ok_or_else(invalid)?);
    if token.is_empty() || token.len()>128 || !token.bytes().all(|b|b.is_ascii_digit()||b==b'-')
        || lines.next().is_some() || !legal(&dir) ||
        (dir!=default && (dir.file_name()!=Some(CUSTOM.as_ref())||overlaps(default,&dir))){
        return Err(invalid())
    }
    Ok(Some(Location{dir,token:token.to_owned()}))
}

pub(super) fn configured(default:&Path)->ResultOf<PathBuf>{
    Ok(read(default)?.map_or_else(||default.to_owned(),|record|record.dir))
}
pub(super) fn disconnected(default:&Path)->Option<Location>{
    let record=read(default).ok()??;
    (record.dir!=default && resolve(default).is_err()).then_some(record)
}

pub(super) fn candidate(selected:&Path)->PathBuf{
    if selected.file_name().is_some_and(|s|s==CUSTOM){selected.to_owned()}
    else{selected.join(CUSTOM)}
}

pub(super) fn resolve(default:&Path)->ResultOf<PathBuf>{
    let Some(loc)=read(default)? else{
        // A missing pointer must not silently adopt a later generation.
        safe_parents(default)?;
        if !absent(&default.join(MARKER)){return Err(offline())}
        return Ok(default.to_owned())
    };
    if !crate::schedule::local_folder(&loc.dir) || check_dir(&loc.dir).is_err() ||
        read_text(&loc.dir.join(MARKER)).ok().as_deref()!=Some(&loc.token){
        return Err(offline())
    }
    Ok(loc.dir)
}

#[cfg(unix)]
fn sync(dir:&Path)->ResultOf<()>{File::open(dir).and_then(|f|f.sync_all()).map_err(disk)}
#[cfg(windows)]
fn sync(_: &Path)->ResultOf<()>{Ok(())}

/// Clean up only the exact files created by this move, never a directory tree.
struct Stage{
    path:PathBuf,
    id:Id,
    files:Vec<(PathBuf,Id)>,
    activated:bool,
    _previous_lock:Option<File>,
}
impl Stage{
    fn new(path:PathBuf,default:&Path)->ResultOf<Self>{
        let previous=if path==default&&!absent(&path){
            // Older versions can recreate just their empty default vault
            // and lock. Do not mix in, remove or adopt any other files.
            check_dir(&path)?;
            let held=lock(&path)?;
            for entry in fs::read_dir(&path).map_err(disk)?{
                let entry=entry.map_err(disk)?;
                if entry.file_name()!="vault.lock" || entry.metadata().map_err(disk)?.len()!=0{
                    return Err(blocked())
                }
                identity(&entry.path())?;
            }
            Some(held)
        }else{
            mkdir(&path).map_err(disk)?;
            None
        };
        let id=identity(&path)?;
        let stage=Self{path,id,files:vec![],activated:false,_previous_lock:previous};
        stage.check()?;
        Ok(stage)
    }
    fn check(&self)->ResultOf<()>{
        check_dir(&self.path)?;
        if identity(&self.path)?!=self.id{return Err(invalid())}
        Ok(())
    }
    fn create(&mut self,name:&std::ffi::OsStr)->ResultOf<File>{
        self.check()?;
        let path=self.path.join(name);
        let file=new_file(&path).map_err(disk)?;
        let id=identity(&path)?;
        self.files.push((path,id));
        Ok(file)
    }
    fn text(&mut self,name:&str,s:&str)->ResultOf<()>{
        let mut f=self.create(name.as_ref())?;
        f.write_all(s.as_bytes()).and_then(|_|f.sync_all()).map_err(disk)?;
        drop(f);
        if read_text(&self.path.join(name))?!=s{return Err(invalid())}
        Ok(())
    }
}
impl Drop for Stage{
    fn drop(&mut self){
        if self.activated || self.check().is_err(){return}
        for (path,id) in &self.files{
            if identity(path).ok()==Some(*id){let _=fs::remove_file(path);}
        }
        if self._previous_lock.is_none(){let _=fs::remove_dir(&self.path);}
    }
}

/// Publish only a pointer that still refers to the verified folder. Return
/// immediately after the atomic rename so the caller can disarm staging.
fn switch_to(default:&Path,target:&Path,token:&str,check:impl FnOnce()->ResultOf<()>)->ResultOf<()>{
    let parent=data(default)?;
    let pointer=parent.join(POINTER);
    let tmp=parent.join(format!(".vault-location-{}.tmp",unique()));
    let mut output=new_file(&tmp).map_err(disk)?;
    let value=format!("{MAGIC}\n{token}\n{}\n",target.display());
    let saved=output.write_all(value.as_bytes()).and_then(|_|output.sync_all());
    drop(output);
    let switch=||->ResultOf<()>{
        saved.map_err(disk)?;
        check()?;
        if read_text(&tmp)?!=value || read_text(&target.join(MARKER))?!=token {
            return Err(invalid())
        }
        if absent(&pointer){archive::publish(&tmp,&pointer)}
        else{fs::rename(&tmp,&pointer).map_err(disk)}
    };
    if let Err(e)=switch(){
        let _=fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}
fn activate(default:&Path,source:&Path,stage:&mut Stage,token:&str)->ResultOf<()>{
    sync(&stage.path)?;
    sync(data(&stage.path)?)?;
    switch_to(default,&stage.path,token,||{
        stage.check()?;
        if resolve(default)?!=source{return Err(invalid())}
        Ok(())
    })?;
    // A subsequent failure must never delete the newly active vault.
    stage.activated=true;
    sync(data(default)?)?;
    if resolve(default)?!=stage.path{return Err(offline())}
    Ok(())
}

/// Never reconnect to the wrong device just because Windows reused its
/// drive letter. This action only changes the account pointer after consent.
pub(super) fn recover(default:&Path,reviewed:&Location,selected:Option<&Path>)->ResultOf<()>{
    let _account=guard(default)?;
    let unchanged=||->ResultOf<()>{
        if reviewed.dir==default||read(default)?.as_ref()!=Some(reviewed){return Err(tr!(Recheck).into())}
        Ok(())
    };
    unchanged()?;
    if let Some(target)=selected{
        let matches=||{
            legal(target) && target.file_name().is_some_and(|s|s==CUSTOM)
                && !overlaps(default,target) && crate::schedule::local_folder(target)
                && check_dir(target).is_ok()
                && read_text(&target.join(MARKER)).ok().as_deref()==Some(&reviewed.token)
        };
        if !matches(){return Err(tr!(VaultMismatch).into())}
        if target==reviewed.dir{return Ok(())}
        if resolve(default).is_ok(){return Err(tr!(Recheck).into())}
        let id=identity(target)?;
        let _hold=lock(target)?;
        switch_to(default,target,&reviewed.token,||{
            unchanged()?;
            if !matches()||identity(target)?!=id||resolve(default).is_ok(){return Err(tr!(VaultMismatch).into())}
            Ok(())
        })?;
        sync(data(default)?)?;
        if resolve(default)?!=target{return Err(offline())}
        return Ok(())
    }

    // Explicit, separate confirmation for detaching a missing disk. Retain
    // the original pointer before switching. Never adopt or replace existing
    // local contents, and never write to the offline disk.
    if resolve(default).is_ok(){return Err(tr!(Recheck).into())}
    let parent=data(default)?;
    let mut stage=Stage::new(default.to_owned(),default)?;
    let token=unique();
    stage.text(MARKER,&token)?;
    stage.text(CONFIG,&format!("{DEFAULT_LIMIT}\n"))?;
    let previous=read_text(&parent.join(POINTER))?;
    let saved=parent.join(format!("vault-disconnected-{}.txt",unique()));
    let mut file=new_file(&saved).map_err(disk)?;
    file.write_all(previous.as_bytes()).and_then(|_|file.sync_all()).map_err(disk)?;
    drop(file);
    sync(&stage.path)?;
    sync(parent)?;
    switch_to(default,default,&token,||{
        unchanged()?;
        stage.check()?;
        if resolve(default).is_ok() || read_text(&saved)?!=previous || read_text(&parent.join(POINTER))?!=previous{
            return Err(tr!(Recheck).into())
        }
        Ok(())
    })?;
    stage.activated=true;
    sync(parent)?;
    if resolve(default)?!=default{return Err(offline())}
    Ok(())
}

pub(super) fn relocate(default:&Path,chosen:&Path,reviewed:&Path)->ResultOf<()>{
    let _account=guard(default)?;
    let source=resolve(default)?;
    if source!=reviewed{return Err(tr!(Recheck).into())}
    let target=proposed(default,chosen);
    if !legal(&target) || !crate::schedule::local_folder(chosen){return Err(blocked())}
    if source==target{return Ok(())}
    if overlaps(&source,&target) || (target!=default&&(overlaps(default,&target)||!absent(&target))){
        return Err(blocked())
    }
    let source_lock=lock(&source)?;
    let source_id=identity(&source)?;
    let panel=inventory(&source)?;
    if !panel.message.is_empty() || panel.used>panel.limit{return Err(blocked())}
    let mut metadata=Vec::new();
    let mut count=0;
    for file in fs::read_dir(&source).map_err(disk)?{
        let path=file.map_err(disk)?.path();
        match path.file_name().and_then(|s|s.to_str()){
            Some("vault.lock")|Some(CONFIG)|Some(MARKER)=>{
                if path.ends_with("vault.lock")&&fs::symlink_metadata(&path).map_err(disk)?.len()!=0{
                    return Err(blocked())
                }
                let id=identity(&path)?;
                metadata.push((path,id));
            }
            Some(_) if path.extension().is_some_and(|s|s=="dsv")=>count+=1,
            // Includes interrupted .new files. The vault UI lets the user
            // review those before moving. Never discard unknown files.
            _=>return Err(blocked()),
        }
    }
    if panel.entries.len()!=count || panel.entries.iter().any(|e|overlaps(&target,&e.original)){
        return Err(blocked())
    }
    let available=capacity(chosen).1;
    if panel.used.saturating_add(RESERVE)>available{return Err(full())}
    let mut stage=Stage::new(target,default)?;
    let token=unique();
    stage.text(MARKER,&token)?;
    stage.text(CONFIG,&format!("{}\n",panel.limit))?;
    let mut copies=Vec::with_capacity(panel.entries.len());
    for row in panel.entries{
        let original=Fresh{identity:identity(&row.path)?,row};
        if !original.unchanged(&source){return Err(invalid())}
        let mut input=archive::verified(&original.row)?.take(original.row.len);
        let name=original.row.path.file_name().ok_or_else(invalid)?;
        let mut output=stage.create(name)?;
        if io::copy(&mut input,&mut output).map_err(disk)?!=original.row.len{return Err(invalid())}
        output.sync_all().map_err(disk)?;
        drop(output);
        let mut copy=original.row.clone();
        copy.path=stage.path.join(name);
        // Verify bytes read back from disk, including the complete header.
        archive::verified(&copy)?;
        let duplicate=Fresh{identity:identity(&copy.path)?,row:copy};
        copies.push((original,duplicate));
    }
    if identity(&source)?!=source_id || !copies.iter().all(|(a,b)|a.unchanged(&source)&&b.unchanged(&stage.path)){
        return Err(invalid())
    }
    activate(default,&source,&mut stage,&token)?;

    // The target is active. If either medium changes, keep the old copies.
    let clean=||->ResultOf<()>{
        if identity(&source)?!=source_id{return Err(invalid())}
        for (a,b) in &copies{
            archive::verified(&a.row)?;
            archive::verified(&b.row)?;
            if !a.unchanged(&source)||!b.unchanged(&stage.path)||identity(&source)?!=source_id{
                return Err(invalid())
            }
            fs::remove_file(&a.row.path).map_err(disk)?;
        }
        drop(source_lock);
        for (path,id) in metadata{
            if identity(&source)?!=source_id || identity(&path)?!=id{return Err(invalid())}
            fs::remove_file(path).map_err(disk)?;
        }
        if identity(&source)?!=source_id{return Err(invalid())}
        fs::remove_dir(&source).map_err(disk)
    };
    clean().map_err(|_|tr!(VaultMoveRemains).into())
}

#[cfg(test)]
mod tests{
    use super::*;
    use sha2::{Digest,Sha256};

    struct Fixture{root:PathBuf,default:PathBuf,destination:PathBuf}
    impl Fixture{
        fn new()->Self{
            let root=crate::tests::fixture("vault-location");
            let destination=root.join("local disk");
            mkdir(&destination).unwrap();
            let default=root.join("prefs").join(FOLDER);
            Self{root,default,destination}
        }
        fn target(&self)->PathBuf{self.destination.join(CUSTOM)}
        fn transfer(&self)->ResultOf<()>{relocate(&self.default,&self.destination,&self.default)}
        fn reset(&self)->ResultOf<()>{relocate(&self.default,self.default.parent().unwrap(),&self.target())}
        fn copy(&self)->PathBuf{
            let _lock=lock(&self.default).unwrap();
            let copy=self.default.join("107-101-0.dsv");
            let original=self.root.join("Plan.txt");
            let mut bytes=format!("DiskSpire-Undo-1\t{}\t7\t1\t1\t{}\nF\t7\t0\t0\t\nexample",
                scan::now(),original.display()).into_bytes();
            bytes.extend(Sha256::digest(&bytes));
            fs::write(&copy,bytes).unwrap();
            copy
        }
    }
    impl Drop for Fixture{
        fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}
    }

    #[test]
    fn moves_verified_bytes_and_quota_back_from_another_folder(){
        let f=Fixture::new();
        assert_eq!(resolve(&f.default).unwrap(),f.default);
        assert!(absent(f.default.parent().unwrap()));
        let copy=f.copy();
        let body=fs::read(&copy).unwrap();
        set_limit(&f.default,10*GB).unwrap();
        f.transfer().unwrap();
        assert!(absent(&copy));
        assert_eq!(resolve(&f.default).unwrap(),f.target());
        let inventory=inventory(&f.target()).unwrap();
        assert_eq!(inventory.limit,10*GB);
        assert_eq!(inventory.entries.len(),1);
        assert_eq!(fs::read(&inventory.entries[0].path).unwrap(),body);
        // A previous app session left its old lock at the default path.
        drop(lock(&f.default).unwrap());
        f.reset().unwrap();
        assert!(absent(&f.target()));
        assert_eq!(resolve(&f.default).unwrap(),f.default);
        assert_eq!(fs::read(&copy).unwrap(),body);
        assert_eq!(super::inventory(&f.default).unwrap().limit,10*GB);
    }

    /// Optional real second filesystem. Use only a newly created private
    /// child, never adopt or clean up any pre-existing directory on it.
    #[test]
    fn move_to_second_volume_return_and_reuse_target(){
        let Some(parent)=std::env::var_os("DISKSPIRE_TEST_VOLUME").map(PathBuf::from) else{return};
        assert!(legal(&parent)&&crate::schedule::local_folder(&parent));
        let f=Fixture::new();
        let copy=f.copy();
        set_limit(&f.default,25*GB).unwrap();
        let bytes=fs::read(&copy).unwrap();
        assert_ne!(identity(&f.default).unwrap().0,identity(&parent).unwrap().0,
            "DISKSPIRE_TEST_VOLUME must be on another filesystem");
        let chosen=parent.join(format!("diskspire-migration-{}",unique()));
        mkdir(&chosen).unwrap();
        let target=chosen.join(CUSTOM);
        for _ in 0..2{
            relocate(&f.default,&chosen,&f.default).unwrap();
            assert!(absent(&copy));
            assert_eq!(resolve(&f.default).unwrap(),target);
            let moved=inventory(&target).unwrap();
            assert_eq!(moved.limit,25*GB);
            assert_eq!(moved.entries.len(),1);
            assert_eq!(fs::read(&moved.entries[0].path).unwrap(),bytes);
            relocate(&f.default,f.default.parent().unwrap(),&target).unwrap();
            assert!(absent(&target));
            assert_eq!(resolve(&f.default).unwrap(),f.default);
            assert_eq!(inventory(&f.default).unwrap().limit,25*GB);
            assert_eq!(fs::read(&copy).unwrap(),bytes);
        }
        fs::remove_dir(chosen).unwrap();
    }

    #[test]
    fn missing_or_replaced_drive_never_falls_back_to_empty_storage(){
        let f=Fixture::new();
        f.copy();
        f.transfer().unwrap();
        let detached=f.root.join("offline");
        fs::rename(f.target(),&detached).unwrap();
        assert_eq!(configured(&f.default).unwrap(),f.target());
        assert_eq!(resolve(&f.default),Err(offline()));
        assert!(f.reset().is_err());
        assert!(absent(&f.default));
        mkdir(&f.target()).unwrap();
        fs::write(f.target().join(MARKER),"other-drive").unwrap();
        assert_eq!(resolve(&f.default),Err(offline()));
        assert_eq!(inventory(&detached).unwrap().entries.len(),1);
    }

    #[test]
    fn busy_changed_or_interrupted_move_keeps_source(){
        let f=Fixture::new();
        let copy=f.copy();
        let lease=guard(&f.default).unwrap();
        assert!(f.transfer().is_err());
        drop(lease);
        assert!(relocate(&f.default,&f.destination,&f.target()).is_err());
        let pending=f.default.join("10-20-0.new");
        fs::write(&pending,b"unfinished").unwrap();
        assert!(f.transfer().is_err());
        assert_eq!(fs::read(&pending).unwrap(),b"unfinished");
        assert!(absent(&f.target()));
        fs::remove_file(pending).unwrap();
        let mut bytes=fs::read(&copy).unwrap();
        let last=bytes.len()-1;bytes[last]^=1;
        fs::write(&copy,&bytes).unwrap();
        assert!(f.transfer().is_err());
        assert_eq!(fs::read(copy).unwrap(),bytes);
        assert!(absent(&f.target()));
        assert_eq!(resolve(&f.default).unwrap(),f.default);
    }

    #[test]
    fn reconnect_only_accepts_the_reviewed_marker_and_preserves_existing_contents(){
        let f=Fixture::new();
        let copy=f.copy();
        let contents=fs::read(&copy).unwrap();
        set_limit(&f.default,10*GB).unwrap();
        f.transfer().unwrap();
        let relocated=f.root.join("new drive");
        fs::rename(&f.destination,&relocated).unwrap();
        let reviewed=disconnected(&f.default).unwrap();
        let target=relocated.join(CUSTOM);
        assert_eq!(candidate(&relocated),target);
        assert_eq!(candidate(&target),target);
        mkdir(&f.destination).unwrap();mkdir(&f.target()).unwrap();
        fs::write(f.target().join(MARKER),"000-000-0").unwrap();
        assert_eq!(recover(&f.default,&reviewed,Some(&f.target())),Err(tr!(VaultMismatch).into()));
        assert!(!f.target().join("vault.lock").exists());
        recover(&f.default,&reviewed,Some(&target)).unwrap();
        assert_eq!(resolve(&f.default).unwrap(),target);
        let panel=inventory(&target).unwrap();
        assert_eq!(panel.limit,10*GB);
        assert_eq!(fs::read(&panel.entries[0].path).unwrap(),contents);
        assert!(recover(&f.default,&reviewed,None).is_err());
        assert!(absent(&f.default));
    }

    #[test]
    fn replacing_an_offline_vault_requires_confirmation_and_preserves_the_old_location(){
        let f=Fixture::new();
        let copy=f.copy();
        let contents=fs::read(&copy).unwrap();
        f.transfer().unwrap();
        let parent=data(&f.default).unwrap();
        let previous=fs::read(parent.join(POINTER)).unwrap();
        let detached=f.root.join("detached");
        fs::rename(&f.destination,&detached).unwrap();
        let record=disconnected(&f.default).unwrap();
        let mut panel=Panel{offline:true,disconnected:Some(record.clone()),dir:f.target(),..Panel::default()};
        panel.choose_location(detached.clone());
        assert!(matches!(panel.prompt,Some(Prompt::Reconnect(_))));
        panel.action(Command::Back);
        panel.action(Command::Home);
        assert!(matches!(panel.prompt,Some(Prompt::NewLocal(_))));
        panel.action(Command::Back);
        assert!(!panel.busy());
        assert!(absent(&f.default));
        assert_eq!(fs::read(parent.join(POINTER)).unwrap(),previous);
        // A reattached disk invalidates a pending reset.
        fs::rename(&detached,&f.destination).unwrap();
        assert!(recover(&f.default,&record,None).is_err());
        fs::rename(&f.destination,&detached).unwrap();
        recover(&f.default,&record,None).unwrap();
        assert_eq!(resolve(&f.default).unwrap(),f.default);
        assert!(inventory(&f.default).unwrap().entries.is_empty());
        let previous_record=fs::read_dir(parent).unwrap().flatten()
            .find(|e|e.file_name().to_string_lossy().starts_with("vault-disconnected-")).unwrap();
        assert_eq!(fs::read(previous_record.path()).unwrap(),previous);
        let old_archive=detached.join(CUSTOM).join(copy.file_name().unwrap());
        assert_eq!(fs::read(&old_archive).unwrap(),contents);
        assert!(managed(&old_archive));
        assert!(recover(&f.default,&record,None).is_err());
    }

    #[test]
    fn missing_disk_never_overwrites_existing_local_data(){
        let f=Fixture::new();f.copy();f.transfer().unwrap();
        fs::rename(&f.destination,f.root.join("detached")).unwrap();
        let record=disconnected(&f.default).unwrap();
        mkdir(&f.default).unwrap();
        let existing=f.default.join("important.txt");
        fs::write(&existing,b"keep").unwrap();
        assert!(recover(&f.default,&record,None).is_err());
        assert_eq!(fs::read(&existing).unwrap(),b"keep");
        assert_eq!(disconnected(&f.default).unwrap(),record);
    }

    #[test]
    fn disconnected_panel_exposes_only_confirmed_recovery_paths(){
        use crate::{app::{Action,App,Dialog},draw::Art};
        let f=Fixture::new();f.copy();f.transfer().unwrap();
        let previous=f.default.parent().unwrap().join(POINTER);
        let saved=fs::read(&previous).unwrap();
        fs::rename(&f.destination,f.root.join("disconnected")).unwrap();
        let mut a=App::new();
        a.dialog=Dialog::Vault;
        a.vault=Panel{offline:true,dir:f.target(),disconnected:disconnected(&f.default),
            message:offline(),..Panel::default()};
        let mut art=Art::default();
        let draw=|a:&mut App,art:&mut Art|{
            art.begin(Art::fit(960,600));a.paint(art);
            for z in &a.zones{
                assert!(z.0>=0.&&z.1>=0.&&z.0+z.2<=art.w&&z.1+z.3<=art.h);
                assert_eq!(a.hit((z.0+z.2/2.,z.1+z.3/2.)),z.4);
            }
        };
        draw(&mut a,&mut art);
        for action in [Command::Home,Command::Move]{
            assert!(a.zones.iter().any(|z|z.4==Action::VaultCmd(action)));
        }
        assert!(!a.zones.iter().any(|z|z.4==Action::VaultCmd(Command::Confirm)));
        a.action(Action::VaultCmd(Command::Home));
        draw(&mut a,&mut art);
        assert!(a.zones.iter().any(|z|z.4==Action::VaultCmd(Command::Confirm)));
        a.action(Action::Cancel);
        assert!(!a.vault.busy());
        assert_eq!(a.dialog,Dialog::Vault);
        assert_eq!(fs::read(previous).unwrap(),saved);
        assert!(absent(&f.default));
    }

    #[test]
    fn existing_or_nested_destination_not_adopted(){
        let f=Fixture::new();
        let copy=f.copy();
        assert!(relocate(&f.default,&f.default,&f.default).is_err());
        mkdir(&f.target()).unwrap();
        let note=f.target().join("note.txt");
        fs::write(&note,b"unrelated").unwrap();
        assert!(f.transfer().is_err());
        assert_eq!(fs::read(note).unwrap(),b"unrelated");
        assert!(copy.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn indirect_target_and_substituted_pointer_are_rejected(){
        use std::os::unix::fs::symlink;
        let f=Fixture::new();
        let copy=f.copy();
        let link=f.root.join("alias");
        symlink(&f.destination,&link).unwrap();
        assert!(relocate(&f.default,&link,&f.default).is_err());
        let unrelated=f.root.join("unrelated");
        fs::write(&unrelated,b"text").unwrap();
        symlink(&unrelated,f.default.parent().unwrap().join(POINTER)).unwrap();
        assert!(f.transfer().is_err());
        assert_eq!(fs::read(unrelated).unwrap(),b"text");
        assert!(copy.is_file());
    }
}
