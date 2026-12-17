use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base=crate::tests::fixture("history");
        fs::create_dir(base.join("source")).unwrap();
        Self(base)
    }
    fn root(&self)->PathBuf {self.0.join("source")}
    fn base(&self)->PathBuf {self.0.join("history")}
    fn scan(&self)->Tree {scan_with(&self.root(),Default::default(),1).unwrap()}
    fn records(&self)->Vec<Snap> {list(&self.base(),&self.root())}
}
impl Drop for Fixture {
    fn drop(&mut self) {fs::remove_dir_all(&self.0).unwrap();}
}

#[test]
fn a_listing_that_breaks_off_is_read_again_and_never_passes_for_complete() {
    use std::{cell::Cell,iter::repeat_with};
    let error=||io::Error::from_raw_os_error(5);
    // Windows repeats the error for as long as the same listing is asked.
    let calls=Cell::new(0);
    let attempt=|good:usize|(0..good).map(Ok).chain(repeat_with(move||Err(error())).take(1000));
    let sometimes=||->io::Result<Box<dyn Iterator<Item=io::Result<usize>>>>{
        calls.set(calls.get()+1);
        Ok(if calls.get()<3 {Box::new(attempt(4))}else{Box::new((0..9).map(Ok))})
    };
    assert_eq!(whole(sometimes),((0..9).collect(),true));
    assert_eq!(calls.get(),3);
    // A permanent error keeps the longest attempt, and the gap is reported.
    calls.set(0);
    let never=||{calls.set(calls.get()+1);Ok(attempt([2,7,5][calls.get()-1]))};
    assert_eq!(whole(never),((0..7).collect(),false));
    assert_eq!(calls.get(),3);
    let closed=||->io::Result<std::vec::IntoIter<io::Result<u8>>>{Err(error())};
    assert_eq!(whole(closed),(vec![],false));
    // A folder without history is not an error.
    let f=Fixture::new();
    let (snaps,complete)=listed(&f.base(),&f.root());
    assert!(snaps.is_empty() && complete);
}

#[test]
fn old_new_and_damaged_snapshots() {
    let f=Fixture::new();
    fs::write(f.root().join("Örnek.txt"),b"1234").unwrap();
    let t=f.scan();
    let original=t.at(1).sig;
    save(&f.base(),&t).unwrap();
    assert_eq!(t.at(1).sig,original);
    let s=f.records().pop().unwrap();
    let (a,complete)=read_for_comparison(&s,&f.root()).unwrap();
    assert!(a.historical && complete);
    assert_eq!(a.at(1).name,"Örnek.txt");
    assert_eq!(a.at(1).bytes,4);
    assert!(read_for_comparison(&s,&f.base()).is_none());
    let mut data=fs::read(&s.file).unwrap();
    let trailer=data.len()-24-VOLUME_LEN-SUMMARY_LEN;
    assert_eq!(&data[trailer..trailer+4],b"IDX1");
    data[trailer+8]^=0x40;
    fs::write(&s.file,&data).unwrap();
    assert!(read(&s,&f.root()).is_none());
    data[trailer+8]^=0x40;
    data[22]^=0x40;
    fs::write(&s.file,&data).unwrap();
    assert!(read(&s,&f.root()).is_none() && total(&s,&f.root()).is_none());
    data[22]^=0x40;
    fs::write(&s.file,&data[..trailer+1]).unwrap();
    assert!(read(&s,&f.root()).is_none());
    fs::write(&s.file,&data[..trailer]).unwrap();
    let (legacy,complete)=read_for_comparison(&s,&f.root()).unwrap();
    assert!(complete);
    assert_eq!(legacy.at(1).sig,0);
    assert_eq!(total(&s,&f.root()),Some(4));
    fs::write(&s.file,&data[..trailer-1]).unwrap();
    assert!(read(&s,&f.root()).is_none() && total(&s,&f.root()).is_none());
}

#[test]
fn disk_readings_are_scoped_checked_and_optional() {
    let f=Fixture::new();
    fs::write(f.root().join("small"),b"abc").unwrap();
    save(&f.base(),&f.scan()).unwrap();
    let s=f.records().pop().unwrap();
    let v=volume(&s,&f.root()).unwrap();
    assert_eq!(summary(&s,&f.root()),Some((3,Some(v))));
    assert_eq!(v.total,crate::shell::capacity(&f.root()).0);
    assert!(v.total>3 && v.free<=v.total);
    assert_eq!(volume(&s,&f.base()),None);
    assert_eq!(volume(&Snap{time:s.time-1,..s.clone()},&f.root()),None);
    assert_eq!(Volume::at(&f.root(),(0,0)),None);
    assert_eq!(Volume::at(&f.root(),(1,2)),None);

    let mut data=fs::read(&s.file).unwrap();
    let at=data.len()-VOLUME_LEN-8-SUMMARY_LEN;
    assert_eq!(&data[at..at+4],b"VOL1");
    data[at+28]^=1;
    fs::write(&s.file,&data).unwrap();
    assert_eq!(volume(&s,&f.root()),None);
    assert!(read(&s,&f.root()).is_none());

    // Recreate the previous indexed, checksummed format (no VOL1 block).
    data.truncate(at);
    let prefix=48+2*u32::from_le_bytes(data[16..20].try_into().unwrap()) as usize;
    let check=digest(data.as_slice());
    data.extend(check.to_le_bytes());
    let len=(data.len()+SUMMARY_LEN) as u64;
    let summary=digest(&(&data[..prefix],len));
    data.extend(summary.to_le_bytes());
    data.extend(SUMMARY);
    fs::write(&s.file,&data).unwrap();
    assert_eq!(volume(&s,&f.root()),None);
    assert_eq!(total(&s,&f.root()),Some(3));
    assert_eq!(super::summary(&s,&f.root()),Some((3,None)));
    assert!(read_for_comparison(&s,&f.root()).unwrap().1);
}

#[test]
fn dates_reject_different_volumes_and_recheck_the_selected_files() {
    use crate::{app::App,dates::{Command,Picker}};
    let f=Fixture::new();
    // Exercise the long-record path where the tail is read separately.
    for i in 0..20 {fs::write(f.root().join(format!("photo-{i}.jpg")),b"small").unwrap();}
    let tree=f.scan();
    for _ in 0..3 {save(&f.base(),&tree).unwrap();}
    let mut picker=Picker::new(&App::new(),f.root(),false);
    picker.load(&f.base());
    assert!(picker.ready() && picker.pair().is_some());
    let snap=f.records().pop().unwrap();
    let mut other=volume(&snap,&f.root()).unwrap();
    other.id^=1;
    let mut data=fs::read(&snap.file).unwrap();
    assert!(data.len()>560);
    let summary_at=data.len()-SUMMARY_LEN;
    let footer=data[summary_at..].to_vec();
    data.truncate(summary_at-8-VOLUME_LEN);
    other.write(&mut data,&f.root(),snap.time);
    data.extend(digest(data.as_slice()).to_le_bytes());
    data.extend(footer);
    fs::write(&snap.file,data).unwrap();
    assert!(read_for_comparison(&snap,&f.root()).is_some());
    assert_eq!(summary(&snap,&f.root()),Some((100,Some(other))));
    assert!(picker.pair().is_none(),"changed volume accepted after opening picker");
    picker.load(&f.base());
    assert_eq!(picker.message,tr!(CompareVolume));
    assert!(!picker.ready() && picker.pair().is_none());
    picker.edit(Command::Choose(1,1));
    assert!(picker.message.is_empty() && picker.ready() && picker.pair().is_some());
    picker.edit(Command::Choose(1,2));
    assert_eq!(picker.message,tr!(CompareVolume));
    assert!(!picker.ready());
}

#[test]
fn forecast_reopens_daily_volume_records_without_using_folder_growth(){
    use crate::forecast::{Forecast,Reason};
    let f=Fixture::new();
    let root=f.root();
    let tree=f.scan();
    save(&f.base(),&tree).unwrap();
    let snap=f.records().pop().unwrap();
    let data=fs::read(&snap.file).unwrap();
    let offset=data.len()-VOLUME_LEN-8-SUMMARY_LEN;
    let at=now();
    let total=1_000_000_000_000;
    let free=20_000_000_000;
    let step=400_000_000;
    // Controlled volume readings in a disposable history bucket. The
    // selected folder is empty and identical at every measurement.
    for i in 1..=4 {
        let t=at-i*DAY;
        let mut bytes=data[..offset].to_vec();
        Volume::at(&root,(total,free+step*i)).unwrap().write(&mut bytes,&root,t);
        bytes.extend(digest(bytes.as_slice()).to_le_bytes());
        bytes.extend(&data[data.len()-SUMMARY_LEN..]);
        let file=snap.file.with_file_name(format!("{t}.dsc"));
        fs::write(&file,bytes).unwrap();
        let s=Snap{file,time:t};
        assert_eq!(read_for_comparison(&s,&root).unwrap().0.at(0).bytes,0);
    }
    let mut list=f.records();
    list.retain(|s|s.time<at-DAY/2);
    let prediction=Forecast::load(&root,&list,(total,free),||false);
    assert_eq!(prediction.reason,Reason::Ready);
    assert!((prediction.eta_days.unwrap()-50.).abs()<0.1);
    assert!(prediction.projected[1].unwrap().abs_diff(8_000_000_000)<100_000);
    assert_eq!(prediction.projected[2],Some(0));
    assert_eq!(Forecast::load(&root,&list,(total,free),||true).reason,Reason::Insufficient);
}

#[test]
fn recorded_count_disambiguates_hidden_zero_size_items() {
    let f=Fixture::new();
    let mut t=f.scan();
    let mut n=t.at(0).clone();
    n.start=0;
    n.end=0;
    for i in 0..MAX {
        n.name=format!("dir-{i}").into();
        t.nodes.push(n.clone());
    }
    t.nodes[0].end=1+MAX as u32;
    save(&f.base(),&t).unwrap();
    let s=f.records().pop().unwrap();
    assert!(read_for_comparison(&s,&f.root()).unwrap().1);
    let bytes=fs::read(&s.file).unwrap();
    assert_eq!(total(&s,&f.root()),Some(0));
    fs::write(&s.file,&bytes[..bytes.len()-16-8*MAX-VOLUME_LEN-SUMMARY_LEN]).unwrap();
    assert!(!read_for_comparison(&s,&f.root()).unwrap().1);
    save_with_count(&f.base(),&t,MAX+1).unwrap();
    let incomplete=f.records().pop().unwrap();
    let (tree,complete)=read_for_comparison(&incomplete,&f.root()).unwrap();
    assert!(!complete);
    assert!(tree.nodes.iter().all(|n|n.sig==0));
    assert!(save_with_count(&f.base(),&t,MAX-1).is_err());
    let mut partial=f.scan();
    partial.nodes[0].skipped=1;
    save(&f.base(),&partial).unwrap();
    assert!(!read_for_comparison(&f.records().pop().unwrap(),&f.root()).unwrap().1);
}

#[test]
fn snapshot_ids_follow_renames_and_ignore_normal_signatures() {
    let f=Fixture::new();
    fs::write(f.root().join("archive.part"),b"x").unwrap();
    save(&f.base(),&f.scan()).unwrap();
    fs::rename(f.root().join("archive.part"),f.root().join("archive.iso")).unwrap();
    save(&f.base(),&f.scan()).unwrap();
    let snapshots=f.records();
    assert_eq!(snapshots.len(),2);
    let a=read(&snapshots[0],&f.root()).unwrap();
    let b=read(&snapshots[1],&f.root()).unwrap();
    assert_eq!(a.at(1).name,"archive.part");
    assert_eq!(b.at(1).name,"archive.iso");
    assert_eq!(a.at(1).sig,b.at(1).sig);
}

#[test]
fn collision_safe_publish_and_scoped_pruning() {
    let f=Fixture::new();
    let dir=bucket(&f.base(),&f.root());
    fs::create_dir_all(&dir).unwrap();
    let t=now();
    let mut prefix=Vec::from(*b"DSC1");
    prefix.extend(digest(&f.root()).to_le_bytes());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(||publish(&dir,t,&prefix).unwrap());
        }
    });
    let files=f.records();
    assert_eq!(files.len(),4);
    assert!(files.iter().all(|s|s.time==t));
    assert_ne!(files[0].file,files[1].file);
    assert_eq!(full_stamp(t).len(),19);
    fs::write(dir.join("1.dsc"),&prefix).unwrap();
    fs::write(dir.join("2.dsc"),b"unrelated data").unwrap();
    fs::write(dir.join("other.dsc"),&prefix).unwrap();
    prune(&dir,t,&prefix);
    assert!(!dir.join("1.dsc").exists());
    assert!(dir.join("2.dsc").exists() && dir.join("other.dsc").exists());
    assert_eq!(f.records().len(),4);
}

#[cfg(unix)]
#[test]
fn unix_history_preserves_native_names_and_private_permissions() {
    use std::os::unix::{ffi::OsStringExt,fs::PermissionsExt};
    let f=Fixture::new();
    let names = [
        OsString::from_vec(b"archive-\xff".to_vec()),
        OsString::from_vec(b"archive-\xfe".to_vec()),
        OsString::from(r"disk\name"),
        OsString::from("valid-🎁"),
    ];
    for name in &names[2..] {fs::write(f.root().join(name),b"1234").unwrap();}
    let mut tree=f.scan();
    // Not all Unix volumes accept arbitrary bytes in on-disk filenames.
    // Use real metadata with raw native names to exercise the history codec.
    let meta=fs::metadata(f.root().join(&names[2])).unwrap();
    for name in &names[..2] {
        tree.nodes.push(Node::new(name.clone(),0,&meta));
        tree.nodes[0].end+=1;
        tree.nodes[0].files+=1;
        tree.nodes[0].bytes+=meta.len();
    }
    save(&f.base(),&tree).unwrap();
    let s=f.records().pop().unwrap();
    assert_eq!(fs::metadata(&s.file).unwrap().permissions().mode()&0o077,0);
    let (past,complete)=read_for_comparison(&s,&f.root()).unwrap();
    assert!(complete);
    assert_eq!(past.at(0).bytes,16);
    for name in &names {
        let id=past.at(0).children().find(|&id|past.at(id).name==*name).unwrap();
        assert_eq!(past.path(id),f.root().join(name));
    }
    // Both invalid names would display as archive-�. They must never be
    // eligible for cleanup by a user who cannot distinguish them.
    for child in tree.at(0).children().filter(|&id|tree.at(id).name.to_str().is_none()) {
        assert!(flags_unsafe(tree.at(child)));
    }
    assert!(decode_name(&[0xdc2f],true).is_none());
    assert!(decode_name(&[0xdc00],true).is_none());
}

#[cfg(unix)]
#[test]
fn unix_history_rejects_replaced_snapshot_links() {
    use std::os::unix::fs::symlink;
    let f=Fixture::new();
    save(&f.base(),&f.scan()).unwrap();
    let s=f.records().pop().unwrap();
    let elsewhere=f.0.join("elsewhere");
    fs::rename(&s.file,&elsewhere).unwrap();
    symlink(&elsewhere,&s.file).unwrap();
    assert!(read(&s,&f.root()).is_none());
    assert!(total(&s,&f.root()).is_none());
    assert!(volume(&s,&f.root()).is_none());
    assert!(f.records().is_empty());
}
