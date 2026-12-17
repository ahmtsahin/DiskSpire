//! Read-only visual comparisons. A match is a suggestion for side-by-side
//! review, never a byte match or a reason to stage a file for cleanup.
use super::{files::Checked, Progress};
use crate::scan::{Id, Tree};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, Rgb, RgbImage};
use std::{
    collections::{HashMap, HashSet},
    io::BufReader,
    path::Path,
    sync::{atomic::Ordering::Relaxed, mpsc, Arc, Mutex},
};

pub const ROWS: usize = 4;
const MAX_INPUT: u64 = 64 * 1024 * 1024;
const MAX_DECODED: u64 = 192 * 1024 * 1024;
const MAX_PHOTOS: usize = 50_000;
const MAX_PAIRS: usize = 500;
const MAX_BUCKET: usize = 96;

// Repeatedly switching modes must never launch many large decoders at once.
static DECODE: Mutex<()> = Mutex::new(());

#[derive(Debug)]
pub struct Pair {
    pub ids: [Id; 2],
    pub sizes: [(u32, u32); 2],
    pub score: u16, // tenths of a percent, not a probability
}
impl Pair {
    pub fn larger(&self) -> Option<usize> {
        let [a,b]=self.sizes.map(|(w,h)| u64::from(w)*u64::from(h));
        (a != b).then_some(usize::from(b > a))
    }
}

#[derive(Default)]
pub struct Matches {
    pub pairs: Vec<Pair>,
    /// Successfully decoded local images, independent of how many matched.
    pub examined: usize,
    pub skipped: usize,
    pub limited: bool,
}

struct Signature {
    id: Id,
    size: (u32, u32),
    edges: u128,
    colors: [u8; 243],
}

fn thumbnail(tree: &Tree, id: Id, progress: &Progress) -> Option<((u32,u32),RgbImage)> {
    let _guard=DECODE.lock().ok()?;
    if progress.cancel.load(Relaxed) || tree.at(id).bytes>MAX_INPUT {return None}
    let mut file=Checked::open(tree,id)?;
    let mut reader=ImageReader::new(BufReader::new(&mut file.handle)).with_guessed_format().ok()?;
    let mut limits=Limits::default();
    limits.max_image_width=Some(16_384);
    limits.max_image_height=Some(16_384);
    limits.max_alloc=Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder=reader.into_decoder().ok()?;
    let (w,h)=decoder.dimensions();
    if w==0 || h==0 || u64::from(w)*u64::from(h)>48_000_000 || decoder.total_bytes()>MAX_DECODED{return None}
    let rotation=decoder.orientation().ok()?;
    let image=DynamicImage::from_decoder(decoder).ok()?;
    if progress.cancel.load(Relaxed)|| !file.current(tree){return None}
    // Transform only the reduced image, not a second full-size allocation.
    let swap=rotation.to_exif()>=5;
    let mut small=if swap{image.thumbnail(240,384)}else{image.thumbnail(384,240)};
    drop(image);
    small.apply_orientation(rotation);
    let dims=if swap{(h,w)}else{(w,h)};
    let mut rgba=small.into_rgba8();
    // Alpha-zero pixels can contain irrelevant RGB data. Composite against
    // the same neutral background for the fingerprint and the preview.
    for pixel in rgba.pixels_mut(){
        let alpha=u16::from(pixel[3]);
        for v in &mut pixel.0[..3]{
            *v=((u16::from(*v)*alpha+32*(255-alpha)+127)/255) as u8;
        }
    }
    Some((dims,DynamicImage::ImageRgba8(rgba).into_rgb8()))
}

impl Signature {
    fn new(id: Id, size: (u32,u32), src: &RgbImage) -> Self {
        let rgb=image::imageops::resize(src,9,9,image::imageops::FilterType::Triangle);
        let gray=image::imageops::grayscale(&rgb);
        let mut edges=0u128;
        for y in 0..8 {
            for x in 0..8 {
                let v=u16::from(gray.get_pixel(x,y)[0]);
                for neighbor in [(x+1,y),(x,y+1)]{
                    let other=u16::from(gray.get_pixel(neighbor.0,neighbor.1)[0]);
                    edges=(edges<<1)|u128::from(other>v+2);
                }
            }
        }
        Self{id,size,edges,colors:rgb.into_raw().try_into().unwrap()}
    }

    fn compare(&self,other:&Self)->Option<Pair>{
        let bits=(self.edges ^ other.edges).count_ones();
        if bits>7{return None}
        let a=u64::from(self.size.0)*u64::from(other.size.1);
        let b=u64::from(self.size.1)*u64::from(other.size.0);
        if a.abs_diff(b)*20>a.max(b){return None}
        // A flat sky and a black frame can have identical dHashes.
        let error=self.colors.iter().zip(&other.colors)
            .map(|(a,b)|u32::from(a.abs_diff(*b))).sum::<u32>();
        if error>16*243{return None}
        let score=1000-(bits*5+(error*4+121)/243) as u16;
        let (first,second)=if self.id<other.id{(self,other)}else{(other,self)};
        Some(Pair{ids:[first.id,second.id],sizes:[first.size,second.size],score})
    }
}

fn candidate(tree:&Tree,id:Id)->bool{
    let n=tree.at(id);
    !n.dir() && Path::new(&n.name).extension().and_then(|s|s.to_str()).is_some_and(|ext|
        ["jpg","jpeg","jpe","jfif","png","webp","bmp","gif","tif","tiff"].iter().any(|e|ext.eq_ignore_ascii_case(e)))
}

fn rank(p:&Pair)->(std::cmp::Reverse<u16>,[Id;2]){(std::cmp::Reverse(p.score),p.ids)}

fn find(tree:&Tree,progress:&Progress)->Option<Matches>{
    if tree.sample || tree.historical{return None}
    let mut report=Matches::default();
    let mut ids=Vec::new();
    for i in 1..tree.nodes.len(){
        if progress.cancel.load(Relaxed){return None}
        if candidate(tree,i as Id){
            if ids.len()<MAX_PHOTOS {ids.push(i as Id)}
            else{report.limited=true;report.skipped+=1;}
        }
    }
    progress.total.store(ids.len(),Relaxed);
    let mut signatures=Vec::<Signature>::new();
    let mut bands=HashMap::<(u8,u16),Vec<usize>>::new();
    let mut compared=HashSet::new();
    for (i,id) in ids.into_iter().enumerate(){
        if progress.cancel.load(Relaxed){return None}
        let thumb=thumbnail(tree,id,progress);
        progress.done.store(i+1,Relaxed);
        let Some((size,image))=thumb else{report.skipped+=1;continue};
        let sig=Signature::new(id,size,&image);
        compared.clear();
        // <=7 changed bits across eight 16-bit bands leaves at least one
        // intact band. Limit dense buckets, e.g. thousands of black frames.
        for band in 0..8 {
            let key=(band,(sig.edges >> (16*band)) as u16);
            let bucket=bands.entry(key).or_default();
            for &j in bucket.iter(){
                if compared.insert(j){
                    if let Some(pair)=sig.compare(&signatures[j]){report.pairs.push(pair);}
                }
            }
            if bucket.len()<MAX_BUCKET {bucket.push(signatures.len())}
            else {report.limited=true;}
        }
        signatures.push(sig);
        if report.pairs.len()>2*MAX_PAIRS{
            report.pairs.select_nth_unstable_by_key(MAX_PAIRS,rank);
            report.pairs.truncate(MAX_PAIRS);report.limited=true;
        }
    }
    report.examined=signatures.len();
    report.pairs.sort_unstable_by_key(rank);
    if report.pairs.len()>MAX_PAIRS{report.pairs.truncate(MAX_PAIRS);report.limited=true}
    Some(report)
}

enum Reply {
    Found(Matches),
    Preview([Id;2],[Option<RgbImage>;2]),
}

struct Worker {
    progress:Arc<Progress>,
    updates:mpsc::Receiver<Reply>,
    select:mpsc::Sender<[Id;2]>,
}

impl Worker {
    fn start(tree:Arc<Tree>)->Self{
        let progress=Arc::new(Progress::default());
        let work=progress.clone();
        let (select,requests)=mpsc::channel::<[Id;2]>();
        let (send,updates)=mpsc::channel();
        let _=std::thread::Builder::new().name("photo-comparison".into()).spawn(move||{
            let Some(found)=find(&tree,&work) else{return};
            if send.send(Reply::Found(found)).is_err(){return}
            // Keep only the selected pair of thumbnails. Reopen using the
            // original scan's identity checks, and skip stale selections.
            while let Ok(ids)=requests.recv(){
                if work.cancel.load(Relaxed){return}
                let latest=requests.try_iter().last().unwrap_or(ids);
                let previews=latest.map(|id|thumbnail(&tree,id,&work).map(|p|p.1));
                if send.send(Reply::Preview(latest,previews)).is_err(){break}
            }
        });
        Self{progress,updates,select}
    }
}
impl Drop for Worker{
    fn drop(&mut self){self.progress.cancel.store(true,Relaxed);}
}

#[derive(Default)]
pub struct Gallery {
    pub report:Option<Matches>,
    pub index:usize,
    pub previews:[Option<RgbImage>;2],
    pub waiting:bool,
    pub failed:bool,
    worker:Option<Worker>,
}
impl Gallery{
    /// Two synthetic landscape variants with real, independently computed
    /// fingerprints. The demo never opens a file from the user's scan.
    pub fn demo()->(Arc<Tree>,Self){
        let mut tree=crate::scan::demo();
        tree.nodes.truncate(3);
        tree.nodes[0].end=3;tree.nodes[0].files=2;tree.nodes[0].bytes=5_900_000;
        for (i,(name,bytes)) in [("Dusk.jpg",5_200_000),("Dusk-small.jpg",700_000)].into_iter().enumerate(){
            let n=&mut tree.nodes[i+1];
            n.name=name.into();n.bytes=bytes;n.files=1;n.attr=0;n.start=0;n.end=0;n.cache=0;
        }
        let scene=landscape();
        let mut reduced=image::imageops::resize(&scene,180,120,image::imageops::FilterType::Triangle);
        for p in reduced.pixels_mut(){p[2]=p[2].saturating_add(5);}
        let a=Signature::new(1,(3600,2400),&scene);
        let b=Signature::new(2,(1200,800),&reduced);
        let report=Matches{pairs:a.compare(&b).into_iter().collect(),examined:2,..Matches::default()};
        (Arc::new(tree),Self{report:Some(report),previews:[Some(scene),Some(reduced)],..Self::default()})
    }
    pub fn scan(tree:Arc<Tree>)->Self{
        Self{worker:Some(Worker::start(tree)),..Self::default()}
    }
    pub fn pending(&self)->bool{self.waiting||self.progress().is_some()}
    pub fn progress(&self)->Option<(usize,usize)>{
        if self.report.is_some(){return None}
        let p=&self.worker.as_ref()?.progress;
        Some((p.done.load(Relaxed),p.total.load(Relaxed)))
    }
    pub fn current(&self)->Option<&Pair>{self.report.as_ref()?.pairs.get(self.index)}
    pub fn choose(&mut self,index:usize){
        let Some(pair)=self.report.as_ref().and_then(|r|r.pairs.get(index)) else{return};
        if let Some(worker)=&self.worker {
            self.waiting=worker.select.send(pair.ids).is_ok();
            self.previews=[None,None];
        }else if self.failed{return}
        self.index=index;
    }
    pub fn poll(&mut self)->bool{
        let Some(worker)=&self.worker else{return false};
        match worker.updates.try_recv(){
            Ok(Reply::Found(report))=>{
                self.report=Some(report);self.choose(0);true
            }
            Ok(Reply::Preview(ids,previews))=>{
                if self.current().is_some_and(|p|p.ids==ids){self.previews=previews;self.waiting=false;}
                false
            }
            Err(mpsc::TryRecvError::Disconnected)=>{
                self.worker=None;self.waiting=false;self.failed=true;false
            }
            Err(mpsc::TryRecvError::Empty)=>false
        }
    }
}

/// The large copy is shown at its own size, where one sample per pixel would
/// leave stairs on every ridge and make it look worse than the small one.
fn landscape()->RgbImage{
    const GRID:u32=3;
    RgbImage::from_fn(360,240,|x,y|{
        let mut sum=[0f32;3];
        for i in 0..GRID*GRID{
            let shift=|n:u32|(n as f32+0.5)/GRID as f32-0.5;
            let rgb=scenery(x as f32+shift(i%GRID),y as f32+shift(i/GRID));
            for (total,v) in sum.iter_mut().zip(rgb){*total+=v;}
        }
        Rgb(sum.map(|v|(v/(GRID*GRID) as f32).round() as u8))
    })
}
fn scenery(x:f32,y:f32)->[f32;3]{
    let blend=|a:[f32;3],b:[f32;3],t:f32|std::array::from_fn(|i|a[i]+(b[i]-a[i])*t.clamp(0.,1.));
    let warm=[255.,152.,104.];
    let mut rgb=blend([46.,33.,119.],warm,y/116.);
    let radius=(x-235.).hypot(y-96.);
    rgb=blend(rgb,[255.,231.,156.],(55.-radius)/70.);
    if radius<25.{rgb=[255.,240.,181.]}
    let noise=|t:f32| 4.*(t*0.14).sin()+2.*(t*0.33).sin()+0.8*(t*2.9).sin();
    if y>110.+15.*(x*0.033).sin()+noise(x/2.){rgb=[186.,88.,123.]}
    if y>134.-0.33*(x-212.).abs()+noise(x){rgb=[94.,58.,116.]}
    if y>142.-0.43*(x-112.).abs()+noise(x-61.){rgb=[44.,33.,86.]}
    if y>148.{
        let wake=noise(y*3.+x*0.065);
        rgb=blend([228.,112.,132.],[54.,54.,123.],(y-148.+wake)/92.);
        rgb=blend(rgb,[255.,212.,142.],(28.+wake*6.-(x-235.).abs())/38.);
    }
    if y>212.-0.48*(x-196.).abs()+noise(x){rgb=[27.,20.,61.]}
    rgb
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{app::{Action,App,insights::{Command,Content}},draw::{Art,W,H},scan};
    use std::{fs,path::PathBuf,time::{Instant,Duration}};

    struct Fixture(PathBuf);
    impl Drop for Fixture{
        fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}
    }

    fn check(a:&mut App){
        a.action(Action::Insight(Command::Verify));
        let start=Instant::now();
        while a.insights.as_ref().unwrap().pending(){
            assert!(start.elapsed()<Duration::from_secs(12));
            std::thread::sleep(Duration::from_millis(5));a.advance(0.01);
        }
    }

    fn gallery(a:&App)->&Gallery{
        let Content::Photos(g)=&a.insights.as_ref().unwrap().content else{panic!()};
        g
    }

    #[test]
    fn jpe_is_a_jpeg_extension_and_unreadable_files_do_not_count_as_examined(){
        let f=Fixture(crate::tests::fixture("jpe"));
        let first=f.0.join("original.jpe");
        let second=f.0.join("copy.JpE");
        let compare=||{
            let tree=scan::scan_with(&f.0,Default::default(),1).unwrap();
            find(&tree,&Progress::default()).unwrap()
        };
        fs::write(f.0.join("readme.txt"),b"ignored").unwrap();
        assert_eq!(compare().examined,0);
        fs::write(&first,b"not a JPEG").unwrap();
        let broken=compare();
        assert_eq!((broken.examined,broken.skipped),(0,1));
        landscape().save_with_format(&first,image::ImageFormat::Jpeg).unwrap();
        let single=compare();
        assert_eq!((single.examined,single.pairs.len()),(1,0));
        fs::copy(first,second).unwrap();
        let pair=compare();
        assert_eq!((pair.examined,pair.pairs.len(),pair.pairs[0].score),(2,1,1000));
    }

    #[test]
    fn recheck_refreshes_changed_and_new_files_remaps_cart_and_locates_the_new_photo(){
        let f=Fixture(crate::tests::fixture("photo-rescan"));
        let source=f.0.join("original.png");
        let stale=f.0.join("changed.txt");
        let unchanged=f.0.join("keep.txt");
        fs::write(&source,b"broken").unwrap();
        fs::write(&stale,b"old").unwrap();
        fs::write(&unchanged,b"unchanged").unwrap();
        let mut a=App::new();
        a.install(scan::scan_with(&f.0,Default::default(),1).unwrap());
        for path in [&unchanged,&stale]{
            let i=a.ids.iter().position(|&id|a.live.path(id)==*path).unwrap();
            a.action(Action::Choose(i));a.action(Action::Toggle);
        }
        assert_eq!(a.cart.len(),2);
        a.action(Action::Duplicates);
        a.action(Action::Insight(Command::Similar));
        check(&mut a);
        assert_eq!(gallery(&a).report.as_ref().unwrap().examined,0);

        fs::write(&stale,b"new contents").unwrap();
        landscape().save(&source).unwrap();
        let nested=f.0.join("pictures-dir");
        fs::create_dir(&nested).unwrap();
        let added=nested.join("added.png");
        fs::copy(&source,&added).unwrap();
        check(&mut a);
        assert!(a.snaps.is_empty() && a.series.is_empty());
        let panel=a.insights.as_ref().unwrap();
        assert!(Arc::ptr_eq(&panel.tree,&a.live) && panel.cart_changed);
        assert_eq!(a.cart.len(),1);
        assert_eq!(a.live.path(a.cart[0]),unchanged);
        assert!(gallery(&a).previews.iter().all(Option::is_some));
        let i=panel.ids().iter().position(|&id|panel.tree.path(id)==added).unwrap();
        a.action(Action::Insight(Command::Pick(i)));
        a.action(Action::Dive);
        assert!(a.insights.is_none());
        assert_eq!(a.live.path(a.folder),nested);
        assert_eq!(a.live.path(a.id()),added);
        assert_eq!(a.message,tr!(PhotoCartChanged));
    }

    #[test]
    fn recheck_can_be_cancelled_and_a_failed_scan_keeps_the_explorer_intact(){
        let f=Fixture(crate::tests::fixture("photo-cancel"));
        let album=f.0.join("album");
        fs::create_dir(&album).unwrap();
        fs::write(album.join("note"),b"read only").unwrap();
        let mut a=App::new();
        a.install(scan::scan_with(&album,Default::default(),1).unwrap());
        let original=a.live.clone();
        a.action(Action::Duplicates);
        a.action(Action::Insight(Command::Similar));
        check(&mut a);
        fs::rename(&album,f.0.join("renamed")).unwrap();
        check(&mut a);
        assert!(gallery(&a).failed);
        assert!(Arc::ptr_eq(&a.live,&original));
        fs::create_dir(&album).unwrap();
        a.action(Action::Insight(Command::Verify));
        assert!(a.insights.as_ref().unwrap().rescanning());
        a.action(Action::Cancel);
        a.advance(0.02);
        assert!(a.insights.is_none() && Arc::ptr_eq(&a.live,&original));
    }

    #[test]
    fn resized_and_reencoded_photo_is_ranked_and_previews_are_rechecked(){
        let f=Fixture(crate::tests::fixture("similar-photos"));
        let source=f.0.join("original.png");
        let other=f.0.join("smaller.JPG");
        let scene=landscape();
        scene.save(&source).unwrap();
        image::imageops::resize(&scene,180,120,image::imageops::FilterType::Triangle)
            .save_with_format(&other,image::ImageFormat::Jpeg).unwrap();
        RgbImage::from_pixel(100,50,Rgb([10,190,20])).save(f.0.join("green.bmp")).unwrap();
        fs::write(f.0.join("broken.png"),b"not an image").unwrap();
        fs::write(f.0.join("log.txt"),b"ignored").unwrap();
        let tree=scan::scan_with(&f.0,Default::default(),1).unwrap();
        let progress=Progress::default();
        let report=find(&tree,&progress).unwrap();
        assert_eq!(report.skipped,1);
        assert_eq!(progress.done.load(Relaxed),4);
        assert_eq!(report.pairs.len(),1);
        let pair=&report.pairs[0];
        let keep=pair.larger().unwrap();
        assert_eq!(tree.path(pair.ids[keep]),source);
        let smaller=pair.ids[1-keep];
        assert_eq!(tree.path(smaller),other);
        assert!(thumbnail(&tree,smaller,&progress).is_some());
        fs::write(other,b"replaced").unwrap();
        assert!(thumbnail(&tree,smaller,&progress).is_none());
        progress.cancel.store(true,Relaxed);
        assert!(find(&tree,&progress).is_none());
    }

    #[test]
    fn color_and_aspect_ratio_reject_false_matches_even_with_identical_edges(){
        let flat=|id,w,c|Signature::new(id,(w,75),&RgbImage::from_pixel(60,40,Rgb(c)));
        let a=flat(1,100,[240,0,0]);
        let b=flat(2,100,[0,240,0]);
        let c=flat(3,120,[240,0,0]);
        assert_eq!(a.edges,b.edges);
        assert!(a.compare(&b).is_none() && a.compare(&c).is_none());
        assert_eq!(a.compare(&a).unwrap().larger(),None);
    }

    #[test]
    fn sample_photos_never_leave_the_example_tree_or_stage_cleanups(){
        let mut a=App::new();
        a.action(Action::Duplicates);
        a.action(Action::Insight(Command::Similar));
        let p=a.insights.as_ref().unwrap();
        assert!(p.tree.sample);
        assert_eq!(p.ids().len(),2);
        assert!(!p.pending());
        let mut art=Art::default();
        art.begin((W,H,1.));a.paint(&mut art);
        assert!(art.fresh.iter().any(|patch|patch.w==360 && patch.h==720));
        assert!(art.fresh.iter().any(|patch|patch.w==180 && patch.h==360));
        a.action(Action::Insight(Command::Pick(1)));
        for action in [Action::Toggle,Action::Confirm,Action::Dive,Action::Reveal,Action::Review]{
            a.action(action);
        }
        assert!(a.cart.is_empty() && a.insights.is_some());
    }

    #[test]
    fn real_photos_require_explicit_verification_and_publish_a_single_pair(){
        let f=Fixture(crate::tests::fixture("photo-worker"));
        let original=f.0.join("dusk.png");
        let copy=f.0.join("copy.png");
        landscape().save(&original).unwrap();
        fs::copy(&original,&copy).unwrap();
        let mut a=App::new();
        a.install(scan::scan_with(&f.0,Default::default(),1).unwrap());
        a.action(Action::Duplicates);
        a.action(Action::Insight(Command::Similar));
        let panel=a.insights.as_ref().unwrap();
        assert!(panel.ids().is_empty() && !panel.pending());
        check(&mut a);
        let g=gallery(&a);
        assert_eq!(g.current().unwrap().score,1000);
        assert!(g.previews.iter().all(Option::is_some));
        a.action(Action::Cancel);
        assert!(a.insights.is_none() && a.cart.is_empty());
        assert_eq!(fs::read(original).unwrap(),fs::read(copy).unwrap());
    }
}

