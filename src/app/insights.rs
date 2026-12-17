//! Read-only views over the current scan. Their IDs never enter the explorer's
//! cleanup actions. Closing a view also drops its worker and all pending results.
use super::*;
use crate::{
    city::{self,Growth}, duplicates::{Group,Report,Scan,photos::{self,Gallery}}, forecast::{Forecast,HORIZONS},
    search::{Filter,Search},
};

pub const WIDTH:f32=498.;
pub const PARCELS:usize=49;
pub const ROWS:usize=6;
pub const GROUPS:usize=4;
pub const MEMBERS:usize=3;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command {
    Filter(Filter), Verify, Similar, Group(usize), Pick(usize), Building(Id),
    Step(i32), Page(i32), Members(i32), Horizon(usize),
}

pub struct Copies {
    pub task:Option<Scan>,pub report:Option<Report>,pub group:usize,pub extra:u64,
    pub failed:bool,
}
impl Copies {
    fn new(report:Option<Report>)->Self {
        let extra=report.as_ref().map_or(0,|r|r.groups.iter().fold(0u64,|sum,g|sum.saturating_add(g.redundant_bytes())));
        Self {task:None,report,group:0,extra,failed:false}
    }
    fn scan(tree:&Arc<Tree>)->Self{
        Self{task:Some(Scan::start(tree)),..Self::new(None)}
    }
}
pub struct Projection {
    pub data:Option<Forecast>,pub horizon:usize,pub filled:f32,
    pub load:Option<crate::forecast::Loader>,
}
pub enum Content { Find(Search), Copies(Copies), Photos(Gallery), Future(Projection) }
pub struct Panel {
    pub tree:Arc<Tree>,pub content:Content,
    pub selected:usize,pub since:f32,
    saved:(Camera,Pt,f32,bool,bool),
    refresh:Option<ComparisonRefresh>,
    pub cart_changed:bool,
}

// A repeat comparison needs current directory entries. Keep the old scan
// usable until a complete replacement is ready; this job publishes no
// history, alerts or cleanup actions.
struct ComparisonRefresh {
    progress:Arc<Progress>,
    result:Receiver<Result<FreshView,String>>,
}
struct FreshView {
    tree:Arc<Tree>,cap:(u64,u64),folder:Id,selected:Option<Id>,cart:Vec<Id>,
}

impl Drop for ComparisonRefresh {
    fn drop(&mut self){self.progress.cancel.store(true,Ordering::Relaxed);}
}

impl ComparisonRefresh {
    fn start(old:Arc<Tree>,threads:usize,folder:Id,selected:Id,cart:Vec<Id>)->Self{
        let progress=Arc::new(Progress::default());
        let worker=progress.clone();
        let (send,result)=mpsc::channel();
        let language=crate::lang::current();
        let _=std::thread::Builder::new().name("comparison-rescan".into()).spawn(move||{
            crate::lang::set(language);
            // A comparison refresh never silently asks for elevated access.
            let mode=if old.method==Method::Mft{Method::Automatic}else{old.method};
            let scan=crate::scan_session::run(&old.root,worker,threads,mode)
                .map(|tree|FreshView::remap(&old,tree,folder,selected,&cart));
            let _=send.send(scan);
        });
        Self{progress,result}
    }
}

impl FreshView {
    fn remap(old:&Tree,tree:Tree,folder:Id,selected:Id,cart:&[Id])->Self{
        use std::{collections::HashMap,ffi::OsStr};
        // IDs are private to each scan. Follow just the requested paths,
        // looking through a large directory at most once for the whole cart.
        let mut wanted:HashMap<Id,HashMap<&OsStr,Id>>=HashMap::new();
        for mut id in cart.iter().copied().chain([folder,selected]){
            while id!=0{
                let n=old.at(id);
                if wanted.entry(n.parent).or_default().insert(n.name.as_os_str(),id).is_some(){break}
                id=n.parent;
            }
        }
        let mut remapped=HashMap::new();
        let mut stack=vec![(0,0)];
        while let Some((before,after))=stack.pop(){
            let Some(names)=wanted.get(&before) else{continue};
            for id in tree.at(after).children(){
                let node=tree.at(id);
                let Some(&prior)=names.get(node.name.as_os_str()) else{continue};
                if old.at(prior).dir()!=node.dir(){continue}
                remapped.insert(prior,id);
                if node.dir(){stack.push((prior,id));}
            }
        }
        let cart=cart.iter().filter_map(|&prior|{
            let id=*remapped.get(&prior)?;
            let (a,b)=(old.at(prior),tree.at(id));
            (a.sig==b.sig && a.bytes==b.bytes && a.files==b.files &&
                shell::allowed(&tree,id)).then_some(id)
        }).collect();
        let cap=shell::capacity(&tree.root);
        Self{tree:Arc::new(tree),cap,folder:remapped.get(&folder).copied().unwrap_or(0),
            selected:remapped.get(&selected).copied(),cart}
    }
}

// Separate, explicitly marked sample. Never infer content equality from the
// metadata of the ordinary sample city, or expose example paths to the shell.
fn demo_copies()->(Arc<Tree>,Report) {
    let mut tree=Tree{sample:true,..Default::default()};
    let demo=demo();
    tree.root=demo.root;
    let mut root=demo.nodes[0].clone();
    root.start=1;root.end=5;root.bytes=0;root.files=0;
    tree.nodes.push(root.clone());
    for folder in ["Studio","Archive","USB","Projects"]{
        let mut dir=root.clone();
        dir.name=folder.into();tree.nodes.push(dir);
    }
    let sets=[("release-v2.zip",3_840_000_000,4),("studio.mov",2_320_000_000,3),
        ("night.exr",1_170_000_000,3),("city.blend",920_000_000,2),
        ("backup.db",480_000_000,2),("cover.psd",72_000_000,3)];
    let mut groups=sets.into_iter().map(|(_,bytes,_)|Group{ids:vec![],bytes}).collect::<Vec<_>>();
    for i in 1..=4 {
        tree.nodes[i].start=tree.nodes.len()as Id;
        for (j,&(name,bytes,count)) in sets.iter().enumerate(){
            if i>count {continue}
            groups[j].ids.push(tree.nodes.len()as Id);
            let mut n=root.clone();
            n.parent=i as Id;n.start=0;n.end=0;n.attr=0;n.cache=0;n.name=name.into();
            n.bytes=bytes;n.files=1;n.modified=now().saturating_sub(i as u64*DAY);
            tree.nodes.push(n);
            for idx in [0,i] {tree.nodes[idx].files+=1;tree.nodes[idx].bytes+=bytes;}
        }
        tree.nodes[i].end=tree.nodes.len()as Id;
    }
    (Arc::new(tree),Report{groups,skipped:0})
}

fn shifted(value:usize,by:i32,len:usize)->usize {
    value.saturating_add_signed(by as isize).min(len.saturating_sub(1))
}

impl Panel {
    pub fn ids(&self)->&[Id] {
        match &self.content {
            Content::Find(f)=>&f.result.ids,
            Content::Copies(c)=>c.report.as_ref().and_then(|r|r.groups.get(c.group))
                .map_or(&[],|g|g.ids.as_slice()),
            Content::Photos(c)=>c.current().map_or(&[],|pair|pair.ids.as_slice()),
            Content::Future(_)=>&[],
        }
    }
    pub fn selected_id(&self)->Option<Id>{self.ids().get(self.selected).copied()}
    pub fn page(&self)->usize { self.selected/LIMIT*LIMIT }
    pub fn visible(&self)->&[Id] {
        let ids=self.ids();let start=self.page().min(ids.len());
        &ids[start..ids.len().min(start+LIMIT)]
    }
    pub fn pending(&self)->bool {
        if self.refresh.is_some(){return true}
        match &self.content {
            Content::Find(f)=>f.pending,
            Content::Copies(c)=>c.task.is_some(),
            Content::Photos(c)=>c.pending(),
            Content::Future(p)=>p.load.is_some(),
        }
    }
    pub fn rescanning(&self)->bool {self.refresh.is_some()}
    fn zoom(&self)->f32 {
        match self.content {Content::Copies(_)|Content::Photos(_)=>20.,Content::Future(_)=>8.5,Content::Find(_)=>16.}
    }
    fn tick(&mut self,dt:f32,time:f32,calm:bool)->bool {
        let mut refocus=false;
        match &mut self.content {
            Content::Find(f)=>refocus=f.poll(),
            Content::Photos(c)=>refocus=c.poll(),
            Content::Copies(c)=>{
                if let Some(report)=c.task.as_mut().and_then(Scan::poll) {
                    *c=Copies::new(Some(report));refocus=true;
                }
            }
            Content::Future(p)=>{
                if let Some(rx)=&p.load {
                    match rx.rx.try_recv(){
                        Ok(data)=>{p.data=Some(data);p.load=None;}
                        Err(mpsc::TryRecvError::Disconnected)=>p.load=None,
                        Err(mpsc::TryRecvError::Empty)=>{}
                    }
                }
                if let Some(f)=&p.data {
                    let growth=f.growth(HORIZONS[p.horizon]as f64);
                    let goal=(growth as f64/f.free.max(1)as f64*PARCELS as f64)as f32;
                    if calm || (goal-p.filled).abs()<0.001 {p.filled=goal}
                    else {approach(&mut p.filled,goal,4.,dt)}
                }
            }
        }
        if refocus {self.selected=0;self.since=time;}
        refocus
    }
    pub fn draw(&self,scene:&mut World,cam:Camera,view:Pt,time:f32,hour:f32,flat:f32,hide:bool) {
        let ids=self.visible();
        let selected=self.selected_id().unwrap_or(0);
        let mut map=Map{tree:&self.tree,items:ids,selection:selected,hover:None,
            baseline:self.ids().first().map_or(1,|&k|self.tree.at(k).bytes),
            removed:&[],revived:&[],since:0.,preview:None,time,cam,view,
            rise:time-self.since,mood:mood::at(hour),low:flat,shift:0.18};
        match &self.content {
            Content::Future(p)=>{
                // Empty lots are capacity, never invented file records.
                let ids=[0;PARCELS];
                let mut entering=[None;PARCELS];let mut heights=[0.;PARCELS];
                for i in 0..PARCELS {
                    let fraction=(p.filled-i as f32).clamp(0.,1.);
                    if fraction>0. {
                        entering[i]=Some(if i>=39{Class::Cache}else{Class::File});
                        heights[i]=fraction*12.;
                    }
                }
                map.items=&ids;
                scene.draw_capacity(map,Growth{heights:&heights,entering:&entering,vacant:1.,..Default::default()});
            }
            Content::Copies(_)|Content::Photos(_)=>{
                if matches!(self.content,Content::Photos(_)){
                    map.baseline=ids.iter().map(|&id|self.tree.at(id).bytes).max().unwrap_or(1);
                }
                let highlights=[2i8;LIMIT];
                scene.draw_growth(map,Growth{emphasis:Some(&highlights[..ids.len()]),signs:Some(&[]),..Default::default()});
            }
            Content::Find(_)=>{
                let highlights=[1i8;LIMIT];
                scene.draw_growth(map,Growth{emphasis:Some(&highlights[..ids.len()]),signs:hide.then_some(&[]),..Default::default()});
            }
        }
    }
}

impl App {
    pub fn search_active(&self)->bool {
        self.guide.is_none() && matches!(self.insights.as_ref().map(|p|&p.content),Some(Content::Find(_)))
    }
    pub fn search_text(&mut self,text:&str){
        if let Some(Panel{content:Content::Find(f),selected,..})=&mut self.insights{
            f.push(text);*selected=0;self.zones.clear();self.stirred=self.time;
        }
    }
    pub fn search_backspace(&mut self){
        if let Some(Panel{content:Content::Find(f),selected,..})=&mut self.insights{
            f.backspace();*selected=0;self.zones.clear();self.stirred=self.time;
        }
    }
    pub(super) fn open_insights(&mut self,act:Action){
        self.leave_insights();self.wake();self.stop();
        let saved=(self.cam,self.target,self.zoom,self.over,self.dragged);
        let mut tree=self.live.clone();
        let content=match act {
            Action::Search=>Content::Find(Search::new(tree.clone())),
            Action::Insight(Command::Similar)=>{
                let photos=if tree.sample {let(data,r)=Gallery::demo();tree=data;r}else{Gallery::default()};
                Content::Photos(photos)
            }
            Action::Duplicates=>{
                let report=if tree.sample {let(data,r)=demo_copies();tree=data;Some(r)}else{None};
                Content::Copies(Copies::new(report))
            }
            Action::Forecast=>{
                let data=tree.sample.then(Forecast::demo);
                let load=(!tree.sample).then(||Forecast::load_async(tree.root.clone(),self.cap));
                Content::Future(Projection{data,load,horizon:1,filled:0.})
            }
            _=>return
        };
        let panel=Panel{content,tree,selected:0,since:self.time-2.,saved,refresh:None,cart_changed:false};
        self.target=(0.,0.);self.zoom=panel.zoom();self.dragged=false;self.over=false;
        self.cam.angle=HOME_ANGLE;self.cam.pitch=HOME_PITCH;
        self.homing=false;self.hover=None;self.hide=false;self.zones.clear();self.insights=Some(panel);
    }
    pub(super) fn leave_insights(&mut self){
        if let Some(panel)=self.insights.take(){
            (self.cam,self.target,self.zoom,self.over,self.dragged)=panel.saved;
            self.hover=None;self.zones.clear();
            if panel.cart_changed{self.say(tr!(PhotoCartChanged));}
        }
    }
    fn poll_comparison_refresh(&mut self){
        let Some(p)=self.insights.as_mut() else{return};
        let Some(job)=&p.refresh else{return};
        let result=job.result.try_recv();
        if matches!(&result,Err(mpsc::TryRecvError::Empty)){return}
        p.refresh=None;
        let Ok(Ok(view))=result else{
            match &mut p.content{
                Content::Copies(c)=>c.failed=true,
                Content::Photos(g)=>g.failed=true,
                _=>{}
            }
            return
        };
        match &mut p.content{
            Content::Copies(c)=>*c=Copies::scan(&view.tree),
            Content::Photos(g)=>*g=Gallery::scan(view.tree.clone()),
            _=>return,
        }
        p.cart_changed|=self.cart.len()!=view.cart.len();
        p.tree=view.tree.clone();
        self.live=view.tree;
        self.cap=view.cap;
        self.folder=view.folder;
        self.cart=view.cart;
        self.root_peak=self.live.at(0).children().map(|id|self.live.at(id).bytes).max().unwrap_or(0);
        // Rebuild every ID-bearing view together before any actions can run.
        // Keep the comparison camera and the saved history intact.
        let (cam,side)=(self.cam,self.side);
        self.rebuild();
        if let Some(i)=self.ids.iter().position(|&id|Some(id)==view.selected){self.select(i);}
        self.cam=cam;self.side=side;self.target=(0.,0.);self.zones.clear();
    }
    pub(super) fn advance_insights(&mut self,dt:f32){
        self.poll_comparison_refresh();
        if let Some(p)=&mut self.insights {
            if p.tick(dt,self.time,self.calm) {
                self.target=(0.,0.);self.dragged=false;self.zones.clear();
            }
        }
    }
    pub(super) fn insight_action(&mut self,act:Action){
        use Command::*;
        let Some(p)=&mut self.insights else{return};
        let old_page=p.page();
        match act {
            Action::Close=>{self.quit=true;return}
            Action::Cancel=>{self.leave_insights();return}
            Action::Insight(Similar)=>{
                if !matches!(p.content,Content::Photos(_)){self.open_insights(act);}
                return
            }
            Action::Search|Action::Forecast|Action::Duplicates=>{
                if !matches!((&p.content,act),(Content::Find(_),Action::Search)|(Content::Copies(_),Action::Duplicates)|(Content::Future(_),Action::Forecast)){
                    self.open_insights(act);
                }
                return
            }
            Action::Full=>{self.full=!self.full;return}
            Action::Folder=>{self.leave_insights();self.action(Action::Folder);return}
            Action::Scheduling=>{
                self.leave_insights();self.action(Action::Settings);self.action(Action::Scheduling);return
            }
            Action::Dive|Action::Reveal=>{
                let Some(id)=p.selected_id() else{return};
                if p.tree.sample && matches!(p.content,Content::Copies(_)|Content::Photos(_)){return}
                if act==Action::Reveal{
                    if !p.tree.sample{shell::open_folder(&p.tree.path(p.tree.at(id).parent))}
                    return
                }
                self.leave_insights();self.tab=Tab::Files;self.folder=self.live.at(id).parent;
                self.rebuild();
                if let Some(i)=self.ids.iter().position(|&item|item==id){self.select(i);}
                return
            }
            Action::Reset=>{self.cam.angle=HOME_ANGLE;self.zoom=p.zoom();self.over=false;self.homing=true;}
            Action::Overhead=>{self.over=!self.over;self.dragged=false;return}
            Action::Insight(command)=>{
                let command=match command {
                    Building(id)=>match p.visible().iter().position(|&v|v==id){
                        Some(i)=>Pick(p.page()+i),None=>return
                    },
                    other=>other
                };
                match command{
                    Pick(i) if i<p.ids().len()=>p.selected=i,
                    Step(n) | Page(n) | Members(n)=>{
                        let len=p.ids().len();
                        match &mut p.content {
                            Content::Future(data)=>data.horizon=shifted(data.horizon,n,HORIZONS.len()),
                            Content::Photos(gallery) if matches!(command,Page(_))=>{
                                if let Some(r)=&gallery.report{
                                    let next=shifted(gallery.index,n*photos::ROWS as i32,r.pairs.len());
                                    if next!=gallery.index{gallery.choose(next);p.since=self.time;}
                                }
                                p.selected=0;
                            }
                            Content::Copies(c) if matches!(command,Page(_))=>{
                                if let Some(r)=&c.report{c.group=shifted(c.group,n*GROUPS as i32,r.groups.len());}
                                p.selected=0;
                            }
                            _=>{
                                let step=match command{Page(_)=>ROWS,Members(_)=>MEMBERS,_=>1};
                                p.selected=shifted(p.selected,n*step as i32,len);
                            }
                        }
                    }
                    Group(i)=>match &mut p.content{
                        Content::Copies(c) if c.report.as_ref().is_some_and(|r|i<r.groups.len())=>{
                            c.group=i;p.selected=0;p.since=self.time;
                        }
                        Content::Photos(c) if c.index!=i&&c.report.as_ref().is_some_and(|r|i<r.pairs.len())=>{
                            c.choose(i);p.selected=0;p.since=self.time;
                        }
                        _=>return
                    },
                    Filter(filter)=>if let Content::Find(s)=&mut p.content{s.toggle(filter);p.selected=0;}
                    Verify if !p.tree.sample&&p.refresh.is_none()=>{
                        // The first comparison can use the current scan. A
                        // repeat must discover additions and removals first.
                        let rescan=match &mut p.content{
                            Content::Copies(c) if c.task.is_none()=>{
                                let repeat=c.report.is_some()||c.failed;
                                *c=if repeat{Copies::new(None)}else{Copies::scan(&p.tree)};
                                repeat
                            }
                            Content::Photos(g) if g.progress().is_none()=>{
                                let repeat=g.report.is_some()||g.failed;
                                *g=if repeat{Gallery::default()}else{Gallery::scan(p.tree.clone())};
                                repeat
                            }
                            _=>return
                        };
                        if rescan{
                            let threads=worker_count(self.threads,self.battery);
                            p.refresh=Some(ComparisonRefresh::start(p.tree.clone(),threads,self.folder,
                                self.ids.get(self.selected).copied().unwrap_or(0),self.cart.clone()));
                        }
                        p.selected=0;
                    }
                    Horizon(i) if i<HORIZONS.len()=>if let Content::Future(data)=&mut p.content{data.horizon=i},
                    _=>return
                }
            }
            _=>return
        }
        if old_page!=p.page(){p.since=self.time;}
        self.target=city::grid(p.selected%LIMIT);self.dragged=false;self.zones.clear();
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{fs,time::{Duration,Instant}};

    fn check(a:&mut App){
        a.action(Action::Insight(Command::Verify));
        let started=Instant::now();
        while a.insights.as_ref().unwrap().pending(){
            assert!(started.elapsed()<Duration::from_secs(12));
            std::thread::sleep(Duration::from_millis(5));
            a.advance(0.01);
        }
    }

    #[test]
    fn duplicate_recheck_finds_new_files_reconciles_cart_and_drops_deleted_matches(){
        let root=crate::tests::fixture("duplicate-rescan");
        let base=root.join("base.txt");
        let staged=root.join("keep.txt");
        let stale=root.join("changed.txt");
        fs::write(&base,b"copy me").unwrap();
        fs::write(&staged,b"safe choice").unwrap();
        fs::write(&stale,b"old").unwrap();
        let mut a=App::new();
        a.install(scan_with(&root,Default::default(),1).unwrap());
        for path in [&staged,&stale]{
            let i=a.ids.iter().position(|&id|a.live.path(id)==*path).unwrap();
            a.action(Action::Choose(i));a.action(Action::Toggle);
        }
        assert_eq!(a.cart.len(),2);
        a.action(Action::Duplicates);check(&mut a);
        assert!(a.insights.as_ref().unwrap().ids().is_empty());

        fs::write(&stale,b"new contents").unwrap();
        let nested=root.join("nested");
        fs::create_dir(&nested).unwrap();
        let added=nested.join("added.txt");
        fs::copy(&base,&added).unwrap();
        check(&mut a);
        let p=a.insights.as_ref().unwrap();
        assert!(Arc::ptr_eq(&p.tree,&a.live)&&p.cart_changed);
        assert_eq!(p.ids().len(),2);
        assert_eq!(a.cart.len(),1);
        assert_eq!(a.live.path(a.cart[0]),staged);
        let i=p.ids().iter().position(|&id|p.tree.path(id)==added).unwrap();
        a.action(Action::Insight(Command::Pick(i)));a.action(Action::Dive);
        assert_eq!(a.live.path(a.folder),nested);
        assert_eq!(a.live.path(a.id()),added);

        a.action(Action::Duplicates);check(&mut a);
        fs::remove_file(&added).unwrap();
        check(&mut a);
        let p=a.insights.as_ref().unwrap();
        assert!(p.ids().is_empty());
        assert_eq!(a.live.path(a.folder),nested);
        assert_eq!(a.live.at(0).files,3);
        assert!(a.snaps.is_empty()&&a.series.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_and_cancelled_duplicate_refresh_keep_the_original_scan(){
        let root=crate::tests::fixture("duplicate-retry");
        let work=root.join("work");
        fs::create_dir(&work).unwrap();
        fs::write(work.join("note.txt"),b"note").unwrap();
        let mut a=App::new();
        a.install(scan_with(&work,Default::default(),1).unwrap());
        let old=a.live.clone();
        a.action(Action::Duplicates);check(&mut a);
        fs::rename(&work,root.join("renamed")).unwrap();
        check(&mut a);
        assert!(matches!(&a.insights.as_ref().unwrap().content,Content::Copies(c) if c.failed));
        assert!(Arc::ptr_eq(&old,&a.live));
        fs::create_dir(&work).unwrap();
        a.action(Action::Insight(Command::Verify));
        assert!(a.insights.as_ref().unwrap().rescanning());
        a.action(Action::Cancel);
        a.advance(0.1);
        assert!(a.insights.is_none()&&Arc::ptr_eq(&old,&a.live));
        fs::remove_dir_all(&root).unwrap();
    }
}
