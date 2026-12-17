use super::*;
use crate::{app::{Action,App},draw::Art};
use std::{fs,io::{Cursor,Write},path::PathBuf};

struct Fixture(PathBuf);
impl Fixture{
    fn new()->Self{Self(crate::tests::fixture("archive-view"))}
    fn source(&self,name:&str,bytes:&[u8])->Tree{
        fs::write(self.0.join(name),bytes).unwrap();
        scan::scan_with(&self.0,Default::default(),1).unwrap()
    }
    fn view(&self,name:&str,bytes:&[u8])->Tree{
        let scan=self.source(name,bytes);
        let id=scan.top(0).into_iter().find(|&i|scan.at(i).name==name).unwrap();
        let tree=read(&scan,id,&Progress::default()).unwrap();
        assert_eq!(tree.space.allocated,bytes.len() as u64);
        assert!(tree.historical&&tree.nodes.iter().all(|n|n.guarded));
        assert_eq!(fs::read(self.0.join(name)).unwrap(),bytes);
        tree
    }
}
impl Drop for Fixture{
    fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
}

fn zip_bytes()->Vec<u8>{
    let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt=zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name,len) in [("Docs/folder/page.txt",100),("misc/info",5),("Docs/other",10),("../escape",888)]{
        zip.start_file(name,opt).unwrap();
        zip.write_all(&vec![1;len]).unwrap();
    }
    zip.add_symlink("jump","../escape",opt).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn zip_navigation_never_extracts_and_restores_the_original_selection(){
    let f=Fixture::new();
    let mut app=App::new();
    app.install(f.source("Travel.zip",&zip_bytes()));
    let source=app.live.clone();
    app.open_archive(1,true).unwrap();
    let root=app.tree().at(0);
    assert_eq!((root.bytes,root.files,root.skipped),(115,3,2));
    assert_eq!(app.tree().at(app.id()).title(),"Docs");
    assert_eq!(app.tree().at(app.id()).bytes,110);
    app.action(Action::Dive);app.action(Action::Dive);
    assert_eq!(app.tree().at(app.id()).title(),"page.txt");
    assert!(crate::shell::plan(app.tree(),&[app.id()]).is_err());
    for act in [Action::Toggle,Action::History(0),Action::Live,Action::Preview,Action::Reveal,
        Action::AlertTrack,Action::Refresh,Action::Clip,Action::Review,Action::Confirm,Action::Duplicates]{
        app.action(act);
    }
    assert!(app.cart.is_empty()&&app.monitor.is_none()&&app.movie.is_none()&&!app.busy());
    let mut ui=Art::default();
    for (w,h) in [(960,600),(1920,1080),(3440,1440)]{
        ui.begin(Art::fit(w,h));app.paint(&mut ui);
        assert!(app.zones.iter().any(|z|z.4==Action::Cancel));
        assert!(!app.zones.iter().any(|z|matches!(z.4,Action::Toggle|Action::Reveal|Action::Review|Action::Live)));
    }
    app.action(Action::Parent);
    assert_eq!(app.tree().at(app.folder).title(),"Docs");
    app.action(Action::Cancel);
    assert!(app.archive.is_none()&&std::sync::Arc::ptr_eq(&source,&app.live));
    assert_eq!(app.tree().at(app.id()).title(),"Travel.zip");
    assert_eq!(fs::read_dir(&f.0).unwrap().count(),1);
}

#[test]
fn enter_reads_in_the_background_and_cancel_cannot_swap_trees_later(){
    let f=Fixture::new();
    let mut app=App::new();
    app.install(f.source("Travel.zip",&zip_bytes()));
    app.action(Action::Dive);
    assert!(app.busy());
    app.action(Action::Cancel);
    assert!(app.archive.is_none()&&!app.busy());
    app.action(Action::Archive);
    let start=Instant::now();
    while app.busy(){
        app.advance(0.01);
        assert!(start.elapsed()<std::time::Duration::from_secs(8));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.archive.is_some(),"{}",app.message);
    assert_eq!(app.tree().at(0).files,3);
    app.action(Action::Parent);
    assert!(app.archive.is_none());
    assert_eq!(app.tree().at(0).files,1);
}

#[test]
fn changed_source_and_cancelled_reads_fail_closed(){
    let f=Fixture::new();
    let tree=f.source("app.jar",&zip_bytes());
    let progress=Progress::default();progress.cancel.store(true,Relaxed);
    assert!(read(&tree,1,&progress).is_err());
    fs::write(f.0.join("app.jar"),b"replaced").unwrap();
    assert!(read(&tree,1,&Progress::default()).is_err());
    assert!(read(&tree,10000,&Progress::default()).is_err());
}

fn tar_bytes()->Vec<u8>{
    let mut data=vec![0;2048];
    data[..10].copy_from_slice(b"./A/b.json");
    data[124..136].copy_from_slice(b"00000000003\0");
    data[148..156].fill(b' ');
    data[156]=b'0';data[257..263].copy_from_slice(b"ustar\0");
    let sum=data[..512].iter().map(|&v|v as u64).sum::<u64>();
    data[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    data[512..515].copy_from_slice(b"abc");
    data
}
#[test]
fn tar_plain_and_streamed_list_the_same_logical_contents(){
    let f=Fixture::new();
    let plain=tar_bytes();
    let mut gz=flate2::write::GzEncoder::new(Vec::new(),Default::default());
    gz.write_all(&plain).unwrap();
    for (file,data) in [("x.tar",plain),("x.tar.gz",gz.finish().unwrap())]{
        let t=f.view(file,&data);
        assert_eq!((t.at(0).bytes,t.at(0).files),(3,1));
        assert_eq!(t.at(2).title(),"b.json");
    }
}
#[test]
fn repeated_paths_have_the_same_last_file_in_zip_tar_and_gzip(){
    // ZipWriter rejects duplicate names. Write two names of equal length,
    // then rename the second in both header copies, leaving payloads intact.
    let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt=zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut tar=Vec::new();
    for (name,len) in [("draft.txt",100_000usize),("other.txt",200_000)]{
        zip.start_file(name,opt).unwrap();
        zip.write_all(&vec![1;len]).unwrap();
        let mut h=[0;512];
        h[..9].copy_from_slice(b"draft.txt");
        h[124..136].copy_from_slice(format!("{len:011o}\0").as_bytes());
        h[148..156].fill(b' ');h[156]=b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        let sum=h.iter().map(|&v|v as u64).sum::<u64>();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        tar.extend(h);tar.resize(tar.len()+len,1);tar.resize(tar.len().next_multiple_of(512),0);
    }
    let mut zip=zip.finish().unwrap().into_inner();
    let names=zip.windows(9).enumerate().filter_map(|(i,b)|(b==b"other.txt").then_some(i)).collect::<Vec<_>>();
    assert_eq!(names.len(),2);
    for i in names{zip[i..i+9].copy_from_slice(b"draft.txt");}
    tar.resize(tar.len()+1024,0);
    let mut gz=flate2::write::GzEncoder::new(Vec::new(),Default::default());
    gz.write_all(&tar).unwrap();
    let f=Fixture::new();
    for (name,data) in [("x.zip",zip),("x.tar",tar),("x.tar.gz",gz.finish().unwrap())]{
        let scan=f.source(name,&data);
        let id=scan.top(0).into_iter().find(|&i|scan.at(i).name==name).unwrap();
        let progress=Progress::default();
        let t=read(&scan,id,&progress).unwrap();
        assert_eq!((t.at(0).files,t.at(0).bytes,t.at(0).skipped),(1,200_000,1),"{name}");
        assert_eq!((progress.files.load(Relaxed),progress.bytes.load(Relaxed),progress.skipped.load(Relaxed)),
            (1,200_000,1),"{name}");
        assert_eq!((t.nodes.len(),t.at(1).bytes,t.at(1).files),(2,200_000,1));
        assert_eq!(t.at(1).title(),"draft.txt");
        assert_eq!(fs::read(f.0.join(name)).unwrap(),data);
    }
}

#[test]
fn zip_normalized_aliases_use_central_directory_order(){
    // zip-rs can return the final duplicate in the first index slot.
    let progress=Progress::default();
    let mut c=Catalog::new(&progress);
    c.skip_many(1);
    c.ordered_entry("draft.txt",false,200_000,300).unwrap();
    c.ordered_entry("./draft.txt",false,150_000,200).unwrap();
    let t=c.finish(OsStr::new("x.zip"),1).unwrap();
    assert_eq!((t.at(0).files,t.at(0).bytes,t.at(0).skipped),(1,200_000,2));
    assert_eq!((progress.files.load(Relaxed),progress.bytes.load(Relaxed),progress.skipped.load(Relaxed)),
        (1,200_000,2));
}

#[test]
fn normalized_replacements_keep_the_last_entry_even_when_it_is_empty(){
    let progress=Progress::default();
    let mut c=Catalog::new(&progress);
    c.entry("Docs/draft.txt",false,100).unwrap();
    c.entry("./Docs//draft.txt",false,15).unwrap();
    c.entry(r"Docs\draft.txt",false,0).unwrap();
    c.entry("Docs/draft.txt",true,0).unwrap(); // conflicting directory
    c.entry("Docs/../draft.txt",false,999).unwrap();
    c.entry("Docs/other",false,9).unwrap();
    let t=c.finish(OsStr::new("x.tar"),1).unwrap();
    assert_eq!((t.at(0).files,t.at(0).bytes,t.at(0).skipped),(2,9,4));
    assert_eq!((t.at(1).files,t.at(1).bytes),(2,9));
    assert_eq!((t.at(2).files,t.at(2).bytes),(1,0));
    assert_eq!((progress.files.load(Relaxed),progress.bytes.load(Relaxed)),(2,9));
}
#[test]
fn seven_z_header_lists_an_empty_file(){
    // Signature, valid start/header CRCs, no streams, one UTF-16 filename.
    let bytes=[55,122,188,175,39,28,0,4,46,84,137,85,0,0,0,0,0,0,0,0,34,0,0,0,0,0,0,0,
        200,197,232,81,1,5,1,14,1,128,15,1,128,17,21,0,101,0,109,0,112,0,116,0,121,0,
        46,0,116,0,120,0,116,0,0,0,0,0];
    let t=Fixture::new().view("empty.7z",&bytes);
    assert_eq!(t.at(1).title(),"empty.txt");
    assert_eq!((t.at(0).files,t.at(0).bytes),(1,0));
}

#[test]
fn iso_9660_nested_listing_rejects_directory_cycles(){
    const S:usize=2048;
    let mut data=vec![0;23*S];
    data[16*S..16*S+7].copy_from_slice(b"\x01CD001\x01");
    data[17*S..17*S+7].copy_from_slice(b"\xffCD001\x01");
    data[16*S+128..16*S+132].copy_from_slice(&[0,8,8,0]);
    let mut row=|at:usize,block:u32,name:&[u8],dir:bool,bytes:u32|{
        let n=(33+name.len()).next_multiple_of(2);
        data[at]=n as u8;data[at+25]=if dir{2}else{0};
        data[at+2..at+6].copy_from_slice(&block.to_le_bytes());
        data[at+6..at+10].copy_from_slice(&block.to_be_bytes());
        data[at+10..at+14].copy_from_slice(&bytes.to_le_bytes());
        data[at+14..at+18].copy_from_slice(&bytes.to_be_bytes());
        data[at+32]=name.len() as u8;
        data[at+33..at+33+name.len()].copy_from_slice(name);
        n
    };
    row(16*S+156,19,&[0],true,S as u32);
    row(19*S,20,b"DOCS",true,S as u32);
    let at=row(20*S,21,b"FILE.TXT;1",false,432);
    row(20*S+at,19,b"LOOP",true,S as u32);
    let t=Fixture::new().view("data.iso",&data);
    assert_eq!((t.at(0).files,t.at(0).bytes,t.at(0).skipped),(1,432,1));
    assert_eq!(t.at(1).title(),"DOCS");
    assert_eq!(t.at(2).title(),"FILE.TXT");
}

#[test]
fn malformed_headers_limits_and_unsafe_names_are_not_plots(){
    let f=Fixture::new();
    for name in ["bad.tar","bad.7z","bad.iso","bad.zip","bad.tgz"]{
        let t=f.source(name,&[0x41;100]);
        let id=t.top(0).into_iter().find(|&id|t.at(id).name==name).unwrap();
        assert!(read(&t,id,&Progress::default()).is_err());
    }
    let progress=Progress::default();
    let mut c=Catalog::new(&progress);
    for path in ["/absolute",r"..\drive",r"C:\boot","bad\nname","escape/../../home","embedded\0null"]{
        c.entry(path,false,1).unwrap();
    }
    assert_eq!(c.skipped,6);
    c.entry("full",false,u64::MAX).unwrap();
    c.entry("overflow",false,1).unwrap();
    assert!(c.finish(OsStr::new("x.tar"),1).is_err());
}
