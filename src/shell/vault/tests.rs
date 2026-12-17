//! These fixtures live in independent temporary directories. Do not call any
//! trash provider or read or write the user's vault from these tests.
use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self{
        let f=Self(crate::tests::fixture("undo"));
        mkdir(&f.work()).unwrap();
        f
    }
    fn work(&self)->PathBuf{self.0.join("work")}
    fn vault(&self)->PathBuf{self.0.join("safe")}
    fn plan(&self)->Vec<Item>{
        let t=scan::scan_with(&self.work(),Default::default(),1).unwrap();
        super::super::plan(&t,&t.top(0)).unwrap()
    }
    fn backup(&self)->Vec<Entry>{
        let vault=self.vault();
        let _lock=lock(&vault).unwrap();
        backup(&vault,&self.plan(),&[]).unwrap();
        inventory(&vault).unwrap().entries
    }
}
impl Drop for Fixture{
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}
#[test]
fn temporary_writes_are_visible_and_repair_recovers_finished_archives_only(){
    let f=Fixture::new();
    let dir=f.vault();
    fs::write(f.work().join("first"),b"protected").unwrap();
    let row=f.backup().pop().unwrap();
    let complete=dir.join("42-1234567-1.new");
    fs::rename(&row.path,&complete).unwrap();
    let partial=dir.join("42-1234568-2.new");
    fs::write(&partial,b"DiskSpire-Undo-1\t").unwrap();
    let other=dir.join("keep.new");fs::write(&other,b"other").unwrap();
    let mut v=inventory(&dir).unwrap();
    assert_eq!(v.pending_count(),2);
    assert_eq!(v.pending_bytes()+5,v.used);
    v.action(Command::Repair);
    assert!(matches!(v.prompt,Some(Prompt::Interrupted)));
    v.action(Command::Back);
    assert!(partial.exists()&&complete.exists());
    let held=lock(&dir).unwrap();
    assert!(management::repair(&dir,&v.pending).is_err());
    drop(held);
    management::repair(&dir,&v.pending).unwrap();
    let recovered=inventory(&dir).unwrap();
    assert_eq!(recovered.entries.len(),1);
    assert_eq!(recovered.pending_count(),0);
    assert_eq!(recovered.entries[0].digest,row.digest);
    assert_eq!(fs::read(other).unwrap(),b"other");
    assert_eq!(fs::read(f.work().join("first")).unwrap(),b"protected");
}
#[test]
fn interrupted_cleanup_rejects_replaced_files_and_purge_skips_unreviewed_copies(){
    let f=Fixture::new();let dir=f.vault();
    let source=f.work().join("hello");
    fs::write(&source,b"first").unwrap();
    f.backup();
    let partial=dir.join("11-22-0.new");
    fs::write(&partial,b"unfinished").unwrap();
    let mut old=inventory(&dir).unwrap();
    fs::rename(&partial,dir.join("unrelated")).unwrap();
    fs::write(&partial,b"other file").unwrap();
    assert!(management::repair(&dir,&old.pending).is_err());
    old.action(Command::Empty);
    assert!(matches!(old.prompt,Some(Prompt::All)));
    old.action(Command::Back);
    assert!(old.entries[0].path.exists());
    let current=f.backup();
    assert_eq!(current.len(),2);
    management::purge(&dir,&old.entries).unwrap();
    let left=inventory(&dir).unwrap();
    assert_eq!(left.entries.len(),1);
    assert_ne!(left.entries[0].path,old.entries[0].path);
    assert_eq!(fs::read(&partial).unwrap(),b"other file");
    assert_eq!(fs::read(source).unwrap(),b"first");
}
#[test]
fn backup_estimate_matches_serialized_length_and_accounts_for_volume(){
    use std::sync::Arc;
    let f=Fixture::new();
    let folder=f.work().join("jobs");fs::create_dir(&folder).unwrap();
    fs::write(folder.join("data.txt"),[1u8;1234]).unwrap();
    fs::write(f.work().join("second"),b"second").unwrap();
    let tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
    let token=Arc::new(());
    let m=management::measure(&tree,&tree.top(0),Arc::downgrade(&token)).unwrap();
    let backups=f.backup();
    assert_eq!(m.required,backups.iter().map(|b|b.len).sum::<u64>());
    assert_eq!(m.allocated,Some(tree.space.allocated));
    let mut estimate=management::Estimate::new(&f.vault(),&tree,GB,0,1240);
    assert_eq!(estimate.same,Some(true));
    estimate.finish(m);
    let unit=estimate.unit.unwrap();
    let cost=backups.iter().map(|b|b.len.div_ceil(unit)*unit).sum::<u64>();
    assert_eq!(estimate.net,Some(tree.space.allocated as i128-cost as i128));
    let mut other=management::Estimate{same:Some(false),available:Some(100),..Default::default()};
    other.finish(management::measure(&tree,&tree.top(0),Arc::downgrade(&token)).unwrap());
    assert_eq!(other.net,Some(tree.space.allocated as i128));assert!(other.blocked);
}
#[test]
fn long_paths_have_pages_and_do_not_disable_restore_or_clear_the_cart(){
    use crate::{app::{App,Action,Dialog},draw::{Art,H,W}};
    let f=Fixture::new();fs::write(f.work().join("ok"),b"ok").unwrap();f.backup();
    let mut a=App::new();a.install(scan::scan_with(&f.work(),Default::default(),1).unwrap());
    let mut art=Art::default();
    let draw=|a:&mut App,art:&mut Art|{art.begin((W,H,1.));a.paint(art);};
    a.action(Action::Toggle);
    a.action(Action::Vault);
    assert_eq!(a.dialog,Dialog::Vault);
    assert_eq!(a.cart,vec![1]);
    a.action(Action::Cancel);
    a.action(Action::Review);
    a.action(Action::Vault);
    assert!(a.vault.from_review);
    a.action(Action::Cancel);
    assert_eq!(a.dialog,Dialog::Review);
    assert_eq!(a.cart,vec![1]);
    a.action(Action::Cancel);a.action(Action::Toggle);
    a.dialog=Dialog::Vault;a.vault=inventory(&f.vault()).unwrap();
    a.vault.entries[0].original=f.work().join("build-outputs/shared-resources/".repeat(36)).join("example.txt");
    a.action(Action::VaultCmd(Command::Choose(0)));draw(&mut a,&mut art);
    for action in [Command::Path(1),Command::Restore,Command::Remove]{
        assert!(a.zones.iter().any(|z|z.4==Action::VaultCmd(action)));
    }
    crate::input::key(&mut a,39);
    assert_eq!(a.vault.path_page,1);
    a.action(Action::VaultCmd(Command::Remove));draw(&mut a,&mut art);
    assert!(a.zones.iter().any(|z|z.4==Action::VaultCmd(Command::Confirm)));
    a.action(Action::Cancel);assert!(a.vault.prompt.is_none());
    assert!(a.vault.entries[0].path.exists());
}

#[test]
fn rejected_preflight_never_reaches_dispatch(){
    let f=Fixture::new();
    let source=f.work().join("first");
    fs::write(&source,b"first").unwrap();
    let items=f.plan();
    fs::write(&source,b"changed").unwrap();
    let result=dispatch_with(&f.vault(),&items,&[],||panic!("called after failed verification"));
    assert!(matches!(result,Err(Failure::Before(_))));
    assert!(inventory(&f.vault()).unwrap().entries.is_empty());
}

#[test]
fn review_only_checks_selected_branches_and_binds_the_exact_cart(){
    use std::sync::Arc;
    for method in [scan::Method::Standard,scan::Method::Automatic,scan::Method::Mft]{
        let f=Fixture::new();
        let picked=f.work().join("picked");
        fs::create_dir(&picked).unwrap();
        let file=picked.join("child.bin");
        fs::write(&file,[7u8;1235]).unwrap();
        let other=f.work().join("untouched");
        fs::write(&other,b"before").unwrap();
        let mut tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
        tree.method=method;
        if method==scan::Method::Mft{tree.admin_bytes=Some(u64::MAX);}
        let root=tree.top(0).into_iter().find(|&id|tree.path(id)==picked).unwrap();
        let sibling=tree.top(0).into_iter().find(|&id|tree.path(id)==other).unwrap();
        fs::remove_file(&other).unwrap();
        let token=Arc::new(());
        let mut panel=inventory(&f.vault()).unwrap();
        let m=management::measure_review(&panel.dir,&[],&tree,&[root],Arc::downgrade(&token)).unwrap();
        panel.estimate=management::Estimate::new(&panel.dir,&tree,panel.limit,panel.used,tree.at(root).bytes);
        panel.estimate.finish(m);
        let space=scan::scan_with(&picked,Default::default(),1).unwrap().space;
        assert_eq!(panel.reviewed_space(),Some((space.allocated,space.savings,space.slack)));
        assert!(panel.confirmation(&tree,&[sibling]).is_err());
        assert!(panel.confirmation(&tree,&[root,sibling]).is_err());
        let items=panel.confirmation(&tree,&[root]).unwrap();
        assert_eq!(items,super::super::plan(&tree,&[root]).unwrap());
        super::super::recheck(&items).unwrap();
        let reviewed=panel.take_review();
        assert_eq!(reviewed.approved,items);
        assert!(panel.reviewed_space().is_none() && panel.confirmation(&tree,&[root]).is_err());
        fs::write(&file,b"changed after confirmation").unwrap();
        let result=dispatch_with(&reviewed.dir,&items,&reviewed.expired,||panic!("unexpected trash"));
        assert!(matches!(result,Err(Failure::Before(_))));
        assert!(inventory(&reviewed.dir).unwrap().entries.is_empty());
        assert_eq!(fs::read(file).unwrap(),b"changed after confirmation");
    }
}

#[test]
fn review_rejects_stale_directory_entries_signatures_and_outside_hardlinks(){
    use std::sync::Arc;
    let f=Fixture::new();
    let picked=f.work().join("picked");
    fs::create_dir(&picked).unwrap();
    let file=picked.join("payload");
    fs::write(&file,b"original").unwrap();
    let fresh=||scan::scan_with(&f.work(),Default::default(),1).unwrap();
    let token=Arc::new(());
    let check=|t:&scan::Tree|management::measure(t,&[1],Arc::downgrade(&token)).is_ok();
    let mut tree=fresh();
    assert!(check(&tree));
    tree.nodes[2].sig^=1;
    assert!(!check(&tree));
    let tree=fresh();
    let extra=picked.join("new-empty-file");
    fs::write(&extra,b"").unwrap();
    assert!(!check(&tree));
    fs::remove_file(extra).unwrap();
    let tree=fresh();
    // An external name never occurs in the selected directory's listing.
    match fs::hard_link(&file,f.0.join("external")){
        Ok(())=>{
            // Another scan would not help, so do not ask for one.
            #[cfg(windows)]
            assert!(management::measure(&tree,&[1],Arc::downgrade(&token)).err().unwrap().starts_with(tr!(HardWarning)));
            assert!(!check(&tree));
        }
        Err(e) if matches!(e.kind(),io::ErrorKind::PermissionDenied|io::ErrorKind::Unsupported)=>{},
        Err(e)=>panic!("{e}"),
    }
    assert!(management::measure(&tree,&[u32::MAX],Arc::downgrade(&token)).is_err());
}

#[test]
fn review_names_the_file_that_another_program_keeps_to_itself(){
    let f=Fixture::new();
    let folder=f.work().join("project");
    fs::create_dir(&folder).unwrap();
    let file=folder.join("mail.pst");
    fs::write(&file,b"mailbox").unwrap();
    fs::write(folder.join("notes.txt"),b"notes").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if unsafe{libc::geteuid()}==0{return} // root can read everything
        fs::set_permissions(&file,fs::Permissions::from_mode(0)).unwrap();
    }
    let tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
    let live=std::sync::Arc::new(());
    let review=||management::measure_review(&f.vault(),&[],&tree,&[1],std::sync::Arc::downgrade(&live));
    #[cfg(windows)]
    let held={
        use std::os::windows::fs::OpenOptionsExt;
        OpenOptions::new().read(true).share_mode(0).open(&file).unwrap()
    };
    let reason=review().err().unwrap();
    let name=Path::new("project").join("mail.pst");
    assert!(reason.contains(name.to_str().unwrap()) && !reason.contains(tr!(Recheck)),"{reason}");
    #[cfg(windows)]
    {
        drop(held);
        assert!(review().is_ok());
    }
}

#[test]
fn review_rejects_a_selected_child_replaced_by_a_link(){
    let f=Fixture::new();
    let picked=f.work().join("picked");
    fs::create_dir(&picked).unwrap();
    let file=picked.join("payload");
    let other=f.0.join("external");
    fs::write(&file,b"original").unwrap();
    fs::write(&other,b"original").unwrap();
    let tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
    fs::remove_file(&file).unwrap();
    #[cfg(windows)] let link=std::os::windows::fs::symlink_file(&other,&file);
    #[cfg(unix)] let link=std::os::unix::fs::symlink(&other,&file);
    if let Err(e)=link{
        if matches!(e.kind(),io::ErrorKind::PermissionDenied|io::ErrorKind::Unsupported) || e.raw_os_error()==Some(1314){return}
        panic!("{e}")
    }
    let token=std::sync::Arc::new(());
    assert!(management::measure(&tree,&[1],std::sync::Arc::downgrade(&token)).is_err());
    assert_eq!(fs::read(other).unwrap(),b"original");
}

#[test]
fn cancelled_retries_dont_consume_quota_or_remove_previous_copies(){
    let f=Fixture::new();
    let dir=f.vault();
    fs::write(f.work().join("first"),b"first").unwrap();
    fs::write(f.work().join("second"),b"second").unwrap();
    let previous=f.backup();
    let used=inventory(&dir).unwrap().used;
    for _ in 0..2{
        let result=dispatch_with(&dir,&f.plan(),&[],||{
            assert_eq!(inventory(&dir).unwrap().entries.len(),4);
            Err(Failure::After("cancel".to_owned()))
        });
        assert!(matches!(result,Err(Failure::After(s)) if s=="cancel"));
        let panel=inventory(&dir).unwrap();
        assert_eq!(panel.entries,previous);
        assert_eq!(panel.used,used);
    }
}

#[test]
fn a_request_that_was_never_sent_keeps_the_scan_and_leaves_no_copies(){
    let f=Fixture::new();
    fs::write(f.work().join("first"),b"first").unwrap();
    let result=dispatch_with(&f.vault(),&f.plan(),&[],||Err(Failure::Before("refused".to_owned())));
    assert!(matches!(result,Err(Failure::Before(s)) if s=="refused"));
    assert!(inventory(&f.vault()).unwrap().entries.is_empty());
    assert_eq!(fs::read(f.work().join("first")).unwrap(),b"first");
}

#[test]
fn partial_dispatch_or_uncertain_copy_keeps_whole_batch(){
    for moved in [true,false]{
        let f=Fixture::new();
        let dir=f.vault();
        let first=f.work().join("first");
        fs::write(&first,b"first").unwrap();
        fs::write(f.work().join("second"),b"second").unwrap();
        let result=dispatch_with(&dir,&f.plan(),&[],||{
            if moved{
                fs::rename(&first,f.0.join("moved")).unwrap();
            }else{
                // A substituted archive is uncertain even with identical bytes.
                let p=inventory(&dir).unwrap().entries.remove(0).path;
                let saved=f.0.join("newly-published");
                fs::rename(&p,&saved).unwrap();
                fs::copy(saved,p).unwrap();
            }
            Err(Failure::After("partial".to_owned()))
        });
        assert!(matches!(result,Err(Failure::After(_))));
        assert_eq!(inventory(&dir).unwrap().entries.len(),2);
    }
}

#[test]
fn restores_verified_tree_and_never_overwrites_a_replacement(){
    let f=Fixture::new();
    let folder=f.work().join("Örnek klasör");
    let file=folder.join("nest/data.bin");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file,vec![42u8;255_000]).unwrap();
    fs::write(folder.join("empty"),[]).unwrap();
    fs::create_dir(folder.join("blank")).unwrap();
    let entries=f.backup();
    assert_eq!(entries.len(),1);
    let row=&entries[0];
    assert_eq!((row.files,row.bytes),(2,255_000));
    let vault=f.vault();
    assert!(restore(&vault,row).is_err());
    fs::rename(&folder,f.0.join("moved")).unwrap();
    assert_eq!(restore(&vault,row).unwrap(),f.work());
    assert_eq!(fs::read(&file).unwrap(),vec![42u8;255_000]);
    assert!(folder.join("blank").is_dir());
    assert_eq!(fs::metadata(folder.join("empty")).unwrap().len(),0);
    fs::write(&file,b"new version").unwrap();
    assert!(restore(&vault,row).is_err());
    assert_eq!(fs::read(&file).unwrap(),b"new version");
}

#[cfg(windows)]
#[test]
fn nested_windows_restore_survives_long_staging_and_destination_paths(){
    use std::os::windows::ffi::OsStrExt;
    for wanted in [218,321]{
        let f=Fixture::new();
        let mut parent=f.work();
        while parent.as_os_str().encode_wide().count()<wanted{
            let left=wanted-parent.as_os_str().encode_wide().count();
            parent.push("r".repeat(left.saturating_sub(1).clamp(1,63)));
        }
        fs::create_dir_all(&parent).unwrap();
        let item=parent.join("Örnek");
        let nested=item.join("docs").join("note.txt");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        fs::write(&nested,b"original").unwrap();
        let tree=scan::scan_with(&parent,Default::default(),1).unwrap();
        let plan=super::super::plan(&tree,&tree.top(0)).unwrap();
        let dir=f.vault();
        dispatch_with(&dir,&plan,&[],||{
            fs::rename(&item,f.0.join("simulated-move")).unwrap();
            Ok(())
        }).unwrap();
        let row=inventory(&dir).unwrap().entries.remove(0);
        assert!(parent.join(format!(".diskspire-restore-{}",unique())).join("payload")
            .as_os_str().encode_wide().count()>260);
        assert_eq!(restore(&dir,&row).unwrap(),parent);
        assert_eq!(fs::read(&nested).unwrap(),b"original");
        fs::write(&nested,b"new work").unwrap();
        assert_eq!(restore(&dir,&row),Err(tr!(VaultConflict).into()));
        assert_eq!(fs::read(&nested).unwrap(),b"new work");
        assert!(archive::verified(&row).is_ok());
    }
}

#[cfg(windows)]
#[test]
fn native_vault_paths_accept_only_absolute_drive_paths(){
    let path=extended(Path::new("C:/A/Örnek/file.txt")).unwrap();
    assert_eq!(String::from_utf16(&path[..path.len()-1]).unwrap(),r"\\?\C:\A\Örnek\file.txt");
    for path in [r"..\file",r"\\network\share\file",r"C:relative",r"C:\a\..\b",r"C:\a:stream"]{
        assert!(extended(Path::new(path)).is_err());
    }
}

#[test]
fn different_content_fails_a_fresh_verification(){
    use std::io::{Seek,SeekFrom};
    let f=Fixture::new();
    let original=f.work().join("file");
    fs::write(&original,b"original").unwrap();
    let row=f.backup().pop().unwrap();
    fs::rename(&original,f.0.join("moved")).unwrap();
    let mut copy=OpenOptions::new().write(true).open(&row.path).unwrap();
    copy.seek(SeekFrom::End(-33)).unwrap();
    copy.write_all(b"X").unwrap();
    drop(copy);
    let row=inventory(&f.vault()).unwrap().entries.pop().unwrap();
    assert!(restore(&f.vault(),&row).is_err());
    assert!(!original.exists());
    assert!(row.path.exists());
}

#[test]
fn vault_quota_is_persistent_and_aborts_before_trash(){
    let f=Fixture::new();
    let dir=f.vault();
    let original=f.work().join("file");
    fs::write(&original,b"one").unwrap();
    assert_eq!(inventory(&dir).unwrap().limit,DEFAULT_LIMIT);
    set_limit(&dir,GB).unwrap();
    assert_eq!(inventory(&dir).unwrap().limit,GB);
    assert!(set_limit(&dir,123).is_err());
    let item=f.plan().remove(0);
    assert!(archive::pack(&dir,&item,25).is_err());
    assert_eq!(inventory(&dir).unwrap().used,0);
    assert_eq!(fs::read(original).unwrap(),b"one");
}

#[test]
fn first_copy_is_preserved_if_the_original_changes(){
    let f=Fixture::new();
    let original=f.work().join("file");
    fs::write(&original,b"one").unwrap();
    let row=f.backup().pop().unwrap();
    let before=f.plan();
    fs::write(&original,b"longer").unwrap();
    assert!(backup(&f.vault(),&before,&[]).is_err());
    assert_eq!(fs::read(&original).unwrap(),b"longer");
    fs::rename(&original,f.0.join("moved")).unwrap();
    restore(&f.vault(),&row).unwrap();
    assert_eq!(fs::read(original).unwrap(),b"one");
}

// Shift only the fixture's timestamp and reseal its digest. No system clock changes.
fn set_backup_time(row:&Entry,time:u64){
    use sha2::{Digest,Sha256};
    let bytes=fs::read(&row.path).unwrap();
    let original=String::from_utf8(bytes[..bytes.len()-32].to_vec()).unwrap();
    let mut body=original.replacen(&row.time.to_string(),&time.to_string(),1).into_bytes();
    body.extend(Sha256::digest(&body));
    fs::write(&row.path,body).unwrap();
}

fn review_at(f:&Fixture,now:u64)->Reviewed{
    let mut p=inventory(&f.vault()).unwrap();
    let tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
    let live=std::sync::Arc::new(());
    let m=management::measure_review(&p.dir,&p.expired_at(now),&tree,&tree.top(0),
        std::sync::Arc::downgrade(&live)).unwrap();
    p.estimate=management::Estimate::new(&p.dir,&tree,p.limit,p.used,tree.at(0).bytes);
    p.estimate.finish(m);
    assert!(p.ready());
    let shown=p.estimate.expiring();
    let reviewed=p.take_review();
    assert!(!p.ready());
    assert_eq!(reviewed.expired.iter().map(|r|r.row.len).sum::<u64>(),shown);
    reviewed
}

#[test]
fn crossing_expiry_after_review_does_not_authorize_another_deletion(){
    for include_older in [false,true]{
        let f=Fixture::new();
        fs::write(f.work().join("recent"),b"recent").unwrap();
        if include_older{fs::write(f.work().join("old"),b"old").unwrap();}
        let rows=f.backup();
        let now=scan::now();
        for row in &rows{
            let age=if row.original.ends_with("recent"){DAYS*scan::DAY+1}else{(DAYS+1)*scan::DAY};
            set_backup_time(row,now-age);
        }
        // The recent copy is exactly 30 days old at review, older at confirmation.
        let reviewed=review_at(&f,now-1);
        assert_eq!(reviewed.expired.len(),usize::from(include_older));
        assert_eq!(inventory(&f.vault()).unwrap().expired_at(now).len(),rows.len());
        dispatch_with(&reviewed.dir,&f.plan(),&reviewed.expired,||Ok(())).unwrap();
        for row in &rows{
            assert_eq!(row.path.exists(),row.original.ends_with("recent"));
        }
        assert_eq!(review_at(&f,now).expired.len(),1);
    }
}

#[test]
fn replacing_or_corrupting_an_approved_backup_stops_the_whole_prune(){
    for replace in [true,false]{
        let f=Fixture::new();
        for name in ["one","two"]{fs::write(f.work().join(name),b"data").unwrap();}
        for row in f.backup(){set_backup_time(&row,scan::now()-(DAYS+1)*scan::DAY);}
        let review=review_at(&f,scan::now());
        assert_eq!(review.expired.len(),2);
        let path=&review.expired[1].row.path;
        if replace{
            let saved=f.0.join("saved");
            fs::rename(path,&saved).unwrap();
            fs::copy(saved,path).unwrap();
        }else{
            // Same header, length and stored digest, different contents.
            let mut data=fs::read(path).unwrap();
            let end=data.len()-33;
            data[end]^=1;
            fs::write(path,data).unwrap();
        }
        let result=dispatch_with(&review.dir,&f.plan(),&review.expired,||panic!("unexpected trash"));
        assert!(matches!(result,Err(Failure::Before(_))));
        assert!(review.expired.iter().all(|f|f.row.path.exists()));
        assert_eq!(inventory(&review.dir).unwrap().entries.len(),2);
    }
}

#[test]
fn expired_verified_copies_are_only_pruned_at_next_backup(){
    let f=Fixture::new();
    fs::write(f.work().join("first.txt"),b"first").unwrap();
    let pending=f.backup().pop().unwrap();
    set_backup_time(&pending,scan::now().saturating_sub(31*scan::DAY));
    let mut bytes=fs::read(&pending.path).unwrap();
    let dir=f.vault();
    assert!(inventory(&dir).unwrap().entries[0].expired());
    set_limit(&dir,GB).unwrap();
    assert!(pending.path.exists());
    // Never auto-prune a damaged file with a valid-looking old header.
    *bytes.last_mut().unwrap()^=1;
    let corrupt=dir.join("broken.dsv");
    fs::write(&corrupt,&bytes).unwrap();
    // Simulate a full quota without allocating a gigabyte. Only the valid
    // expired entry can make room. The review must leave both copies intact.
    let panel=inventory(&dir).unwrap();
    let tree=scan::scan_with(&f.work(),Default::default(),1).unwrap();
    let token=std::sync::Arc::new(());
    let snapshot=management::measure_review(&dir,&panel.entries,&tree,&tree.top(0),
        std::sync::Arc::downgrade(&token)).unwrap();
    assert_eq!(snapshot.expiry.quota,pending.len);
    let mut estimate=management::Estimate::new(&dir,&tree,panel.used,panel.used,tree.at(0).bytes);
    assert!(estimate.blocked);
    estimate.finish(snapshot);
    assert_eq!(estimate.expiring(),pending.len);
    assert_eq!(estimate.available,Some(pending.len));
    assert!(!estimate.blocked);
    assert!(pending.path.exists());
    assert_eq!(fs::read(&corrupt).unwrap(),bytes);
    drop(token);
    assert!(verified_expiry(&dir,&panel.entries,||false).is_none());
    assert!(pending.path.exists());
    dispatch_with(&dir,&f.plan(),&estimate.expiry.verified,||Ok(())).unwrap();
    assert!(!pending.path.exists());
    assert_eq!(fs::read(corrupt).unwrap(),bytes);
}

#[test]
fn panel_pages_copies_and_always_requires_review(){
    use crate::{app::{App,Action::VaultCmd,Dialog},draw::{Art,H,W}};
    let f=Fixture::new();
    for i in 0..PAGE+1{
        fs::write(f.work().join(format!("test{i}")),b"file").unwrap();
    }
    f.backup();
    let mut a=App::new();
    a.dialog=Dialog::Vault;
    a.vault=inventory(&f.vault()).unwrap();
    let mut art=Art::default();
    let draw=|a:&mut App,art:&mut Art|{
        art.begin((W,H,1.));
        a.paint(art);
        for z in &a.zones{
            assert!(z.0>=0.&&z.1>=0.&&z.0+z.2<=W&&z.1+z.3<=H);
            assert_eq!(a.hit((z.0+z.2/2.,z.1+z.3/2.)),z.4);
        }
    };
    draw(&mut a,&mut art);
    assert!(!a.zones.iter().any(|z|z.4==VaultCmd(Command::Restore)));
    for gb in LIMITS{
        assert!(a.zones.iter().any(|z|z.4==VaultCmd(Command::Limit(gb))));
    }
    a.action(VaultCmd(Command::Page(1)));
    draw(&mut a,&mut art);
    assert!(a.zones.iter().any(|z|z.4==VaultCmd(Command::Choose(PAGE))));
    a.action(VaultCmd(Command::Choose(PAGE)));
    draw(&mut a,&mut art);
    assert_eq!(a.vault.selected,Some(PAGE));
    assert!(a.zones.iter().any(|z|z.4==VaultCmd(Command::Restore)));
    a.action(VaultCmd(Command::Back));
    assert!(!a.vault.busy());
    assert_eq!(a.vault.selected,None);
}

#[test]
fn publication_is_exclusive_after_a_last_moment_conflict(){
    let f=Fixture::new();
    let src=f.work().join("copy");
    let dst=f.work().join("destination");
    fs::write(&src,b"copy").unwrap();
    fs::write(&dst,b"late").unwrap();
    assert!(archive::publish(&src,&dst).is_err());
    assert_eq!(fs::read(&dst).unwrap(),b"late");
    assert_eq!(fs::read(&src).unwrap(),b"copy");
}

#[cfg(unix)]
#[test]
fn refuses_a_replaced_parent_and_a_linked_vault(){
    use std::os::unix::fs::symlink;
    let f=Fixture::new();
    fs::write(f.work().join("file"),b"private").unwrap();
    let entry=f.backup().pop().unwrap();
    fs::rename(f.work(),f.0.join("moved")).unwrap();
    let target=f.0.join("different");
    mkdir(&target).unwrap();
    symlink(&target,f.work()).unwrap();
    assert!(restore(&f.vault(),&entry).is_err());
    assert!(!target.join("file").exists());
    fs::rename(f.vault(),f.0.join("storage")).unwrap();
    symlink(f.0.join("storage"),f.vault()).unwrap();
    assert!(lock(&f.vault()).is_err());
}
