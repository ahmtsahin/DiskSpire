use crate::{camera::{Camera,HOME_ANGLE,HOME_PITCH,HOME_ZOOM},city::{grid,smooth,Class,Map,World,LIMIT},draw::*,fx,history::{self,Snap},mood::{self,Phase},scan::*,shell};
use std::{sync::{Arc,mpsc::{self,Receiver},atomic::Ordering},path::PathBuf};
use crate::live::analysis::Command as RangeCmd;
use crate::live::Scenario;
use crate::schedule::alerts::{Event,Log};
pub mod insights;
mod archive;
mod after_cleanup;
#[derive(Clone,Copy,PartialEq,Eq)]
pub enum Tab{Files,Caches,Cart}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Dialog{None,Disks,Review,Settings,Languages,Schedule,Dates,Space,Alerts,Vault,Reports,SystemSpace}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum GuidePage{Colors,Tools,Controls}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Action{
    Archive,
    #[cfg(windows)] MftDrive(usize),
    #[cfg(windows)] ForceStandard(bool),
    Nothing,Folder,Disks,Drive(usize),Refresh,Parent,Jump(Id),Demo,Choose(usize),Dive,Reveal,Info,
    Files,Caches,Cart,Toggle,Stale,Review,Next,Prev,Confirm,Cancel,Preview,Reset,
    Settings,Languages,Language(usize),Quality(usize),Threads(usize),AutoClip,Clip,ShowClips,
    Less,More,History(usize),Scrub,Today,Rotate,Overhead,Light(Phase),Full,Close,
    Live,Replay,LiveBack,LiveSpeed,LiveSeek(u16),LiveSelect(usize),LivePreview,ClipNames,
    Demos,FocusDemo(Scenario),PlayDemo(Scenario),
    Analyze,Range(RangeCmd),RangeTrack,Scheduling,Schedule(crate::schedule::Edit),
    CompareDates,Dates(crate::dates::Command),
    Search,Duplicates,Forecast,Insight(insights::Command),
    SpaceReport,Alerts,AlertRead,AlertClear,AlertPage(i32),AlertReview(usize),AlertDemo,AlertTrack,
    Vault,VaultCmd(shell::vault::Command),Reports,ReportCmd(crate::report::Command),SystemSpace,
    RetrySystemSpace,
    Guide,GuideTab(GuidePage),Explore
}
#[derive(Clone,Copy)]
pub struct Zone(pub f32,pub f32,pub f32,pub f32,pub Action);
impl Zone{pub fn hit(self,p:Pt)->bool{p.0>=self.0&&p.0<self.0+self.2&&p.1>=self.1&&p.1<self.1+self.3}}
enum Job{
    Scan(Arc<Progress>,Receiver<Result<Completed,String>>),
    Update(Receiver<Result<Completed,String>>),
    Trash(Receiver<Result<(),shell::vault::Failure>>),
}
/// Do all history I/O on the existing scan thread. A 30-day timeline can
/// contain 2,880 files even when the new scan itself is very small.
struct Completed {
    tree:Tree,cap:(u64,u64),snaps:Vec<Snap>,series:Vec<u64>,message:Option<String>,
}
impl Completed {
    fn finish(mut tree:Tree,p:&Progress,notification:&mut Option<(PathBuf,Event)>)->Result<Self,String>{
        crate::schedule::normalize_root(&mut tree.root);
        let cap=shell::capacity(&tree.root);
        let mut done=Self{tree,cap,snaps:vec![],series:vec![],message:None};
        let Some(base)=history::base() else {done.message=Some(tr!(NoHistory).into());return Ok(done)};
        let root=&done.tree.root;
        if p.cancel.load(Ordering::Relaxed){return Err(tr!(ScanStopped).into())}
        let saved=history::save(&base,&done.tree);
        if let (Ok(Some(saved)),Some(dir))=(saved,base.parent()){
            match crate::schedule::alerts::record(dir,&done.tree,saved){
                Ok(Some(e))=>{
                    let name=root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
                    done.message=Some(msg!(AlertBody,name,size(e.delta())));
                    *notification=Some((dir.to_owned(),e));
                }
                Err(_)=>done.message=Some(tr!(AlertUnavailable).into()),
                Ok(None)=>{}
            }
        }else{done.message=Some(tr!(NoHistory).into());}
        let current=history::Volume::at(root,cap);
        let (snaps,complete)=history::all(&base,root);
        if !complete{done.message.get_or_insert_with(||tr!(HistoryPartial).into());}
        for snap in snaps{
            if p.cancel.load(Ordering::Relaxed){return Err(tr!(ScanStopped).into())}
            if age(snap.time)>30{continue}
            if let Some((bytes,volume))=history::summary(&snap,root){
                if matches!((current,volume),(Some(a),Some(b)) if a.id!=b.id){continue}
                done.snaps.push(snap);
                done.series.push(bytes);
            }
        }
        Ok(done)
    }
}
/// Width of the detail panel in virtual pixels.
pub const PANEL:f32=482.;
const INTRO:f32=5.2;
/// Sample loop: calm view, demolition, then the building grows back.
pub const LOOP:f32=15.;
const CALM:f32=2.6;
const SHOW:f32=9.8;
pub struct App{
    pub archive:Option<archive::Session>,
    #[cfg(windows)] pub ntfs_drives:Vec<bool>,
    #[cfg(windows)] pub force_standard:bool,
    scan_clock:Arc<crate::scan_session::Clock>,
    last_fallback:bool,
    reviewed_space:Option<(u64,u64,u64)>,
    #[cfg(windows)] disks_from_welcome:bool,
    pub welcome:bool,pub guide:Option<GuidePage>,pub demo_picker:Option<Scenario>,
    pub live:Arc<Tree>,pub past:Option<Tree>,pub snaps:Vec<Snap>,pub past_i:usize,
    pub insights:Option<insights::Panel>,
    /// Total size at every point of the timeline, oldest first.
    pub series:Vec<u64>,
    /// Part of a wheel notch that has not moved a list yet.
    wheel_rest:f32,
    root_peak:u64,pub comparison:Option<u64>,
    pub guard_path:Option<String>,
    pub quality:usize,pub threads:usize,pub battery:bool,pub auto_clip:bool,
    /// Replay clips stay anonymous unless this is on. Watching another folder resets it.
    pub clip_names:bool,
    pub exporting:bool,pub movie:Option<crate::clip::Export>,pub drive_stats:Vec<(u64,u64)>,
    pub monitor:Option<crate::live::Session>,
    pub schedule:crate::schedule::Editor,
    pub schedule_summary:String,
    pub alerts:Log,pub clearing_alerts:bool,alert_poll:Option<std::time::Instant>,
    pub vault:shell::vault::Panel,pub reports:crate::report::Panel,pub system_space:crate::space::Panel,
    restored:Option<PathBuf>,
    pub dates:Option<crate::dates::Picker>,
    /// Size of the current level per category, in the order of `Class::ALL`.
    pub shares:[u64;4],
    pub folder:Id,pub ids:Vec<Id>,pub selected:usize,pub scroll:usize,pub tab:Tab,pub cart:Vec<Id>,
    pub scene:World,pub cam:Camera,pub target:Pt,pub zoom:f32,pub over:bool,pub flat:f32,pub phase:Phase,pub hour:f32,pub mouse:Pt,
    /// Virtual window size, at least the 1672 x 941 design area.
    pub view:(f32,f32),
    pub zones:Vec<Zone>,pub hover:Option<Id>,pub dialog:Dialog,pub review:usize,pub drives:Vec<PathBuf>,
    pub side:bool,pub time:f32,pub built:f32,pub fx:Option<f32>,pub marked:Vec<Id>,
    revived:Vec<Id>,revived_at:f32,
    /// Start of the sample loop, and of the opening camera move.
    pub demo_loop:bool,loop_at:f32,pub intro:Option<f32>,
    pub message:String,pub until:f32,pub cap:(u64,u64),pub pending_refresh:bool,
    /// Headline number on its way to the current value.
    pub shown:f64,pub stirred:f32,
    /// The camera is turning back to its default heading.
    homing:bool,
    /// Used bytes of the drive being scanned, or 0 for a folder of unknown size.
    pub goal:u64,
    /// The user switched animations off in Windows: no opening flight and no tremor.
    pub calm:bool,
    job:Option<Job>,pub hwnd:isize,pub full:bool,pub quit:bool,pub dragged:bool,pub hide:bool,pub busy_start:f32,
}
/// The sample city as it looked at point `i` of its 31 day timeline.
fn sample_past(i:usize)->Tree{
    let now=demo();let day=i.min(30);let grown=day as f64/30.;let mut nodes=vec![now.nodes[0].clone()];
    for(j,id)in now.top(0).into_iter().enumerate(){
        let event=4+(j*13)%24;
        let share=match(j,(j*37+11)%10){
            (0,_)=>0.31+0.05*grown+if day>=9{0.21}else{0.}+if day>=17{0.18}else{0.}+if day>=26{0.25}else{0.},
            (14,_)=>if day<21{0.}else{1.},(4,_)=>if day<13{2.1}else{0.55+0.45*grown},
            (_,0|1)=>if day<event{0.}else{1.},(_,2)=>if day<event{1.5}else{1.},(_,3..=5)=>0.45+0.55*grown,_=>0.93+0.07*grown
        };
        let mut n=now.at(id).clone();n.bytes=(n.bytes as f64*share)as u64;(n.start,n.end)=(0,0);if n.bytes>0{nodes.push(n)}
    }
    nodes[0].start=1;nodes[0].end=nodes.len()as Id;nodes[0].bytes=nodes[1..].iter().map(|n|n.bytes).sum();
    Tree{root:now.root,nodes,sample:true,historical:true,as_of:crate::scan::now().saturating_sub((30-day)as u64*DAY),..Tree::default()}
}
fn approach(v:&mut f32,to:f32,rate:f32,dt:f32){*v+=(to-*v)*(1.-(-rate*dt).exp());}
/// The launch screen and explicit cinematic renders share the same flight.
/// The quintic ease has zero velocity and acceleration at both ends.
fn fly(cam:&mut Camera,t:f32){
    let k=t*t*t*(t*(t*6.-15.)+10.);
    cam.zoom=9.*(HOME_ZOOM/9.).powf(k);
    cam.pitch=0.155+(HOME_PITCH-0.155)*k.powf(1.25);
    cam.angle=-0.62+(HOME_ANGLE+0.62)*k;
}
impl App{
    pub fn new()->Self{
        let mut a=Self{
            archive:None,
            #[cfg(windows)] ntfs_drives:vec![],
            #[cfg(windows)] force_standard:crate::scan_session::force_standard(),
            scan_clock:Default::default(),last_fallback:false,reviewed_space:None,
            #[cfg(windows)] disks_from_welcome:false,
            welcome:false,guide:None,demo_picker:None,
            schedule:Default::default(),schedule_summary:String::new(),dates:None,
            alerts:Log::default(),clearing_alerts:false,alert_poll:None,
            vault:Default::default(),reports:Default::default(),system_space:Default::default(),
            restored:None,
            live:Arc::new(demo()),insights:None,past:None,snaps:vec![],past_i:0,series:vec![],wheel_rest:0.,root_peak:0,comparison:None,quality:0,threads:0,battery:false,auto_clip:false,clip_names:false,exporting:false,movie:None,drive_stats:vec![],shares:[0;4],folder:0,ids:vec![],selected:0,scroll:0,tab:Tab::Files,cart:vec![],
            monitor:None,guard_path:None,scene:World::default(),cam:Camera::default(),target:(0.,0.),zoom:HOME_ZOOM,over:false,flat:0.,phase:Phase::Dusk,hour:Phase::Dusk.hour(),mouse:(-10.,-10.),
            view:(W,H),zones:vec![],hover:None,dialog:Dialog::None,review:0,drives:vec![],side:false,time:0.,built:0.,fx:None,marked:vec![],
            revived:vec![],revived_at:-9.,demo_loop:false,loop_at:0.,intro:None,message:String::new(),until:-1.,cap:(1_000_000_000_000,20_000_000_000),pending_refresh:false,
            shown:0.,stirred:0.,homing:false,goal:0,calm:false,job:None,hwnd:0,full:false,quit:false,dragged:false,hide:false,busy_start:0.,
        };
        a.measure();a.rebuild();a
    }
    /// No scan, disk statistics or timed demolition on an ordinary launch.
    /// The city and every launch action are interactive throughout the flight.
    pub fn welcome(&mut self){
        if self.archive.is_some()||!self.live.sample||self.monitor.is_some()||self.busy(){return}
        self.welcome=true;self.demo_loop=false;self.homing=false;self.stop();
        self.intro=(!self.calm).then_some(self.time);
        self.loop_at=self.time+INTRO;
        self.cam=Camera{cx:self.view.0*0.5+246.,cy:self.view.1*0.627,..Camera::default()};
        self.zoom=HOME_ZOOM;self.target=(0.,0.);self.dragged=false;
        self.built=self.time-if self.calm{3.}else{0.52};
        if !self.calm{fly(&mut self.cam,0.);}
    }
    /// Preserve the full fly-through for explicit renders and benchmarks.
    pub fn open_show(&mut self){
        if self.archive.is_some(){return}
        self.demo_loop=!self.calm;self.loop_at=self.time+INTRO-0.8;
        if !self.calm{self.intro=Some(self.time);self.built=self.time+0.5;}
    }
    /// Repeats the opening flight over whatever city is open.
    pub fn flight(&mut self){
        if self.archive.is_some()||self.busy()||self.dialog!=Dialog::None||self.pending_refresh||self.monitor.is_some(){return}
        self.wake();self.stop();self.dragged=false;self.over=false;self.zoom=HOME_ZOOM;self.target=grid(self.selected%self.page_size());self.intro=Some(self.time);
    }
    pub fn tree(&self)->&Tree{
        self.archive.as_ref().and_then(|a|a.tree.as_ref()).or(self.past.as_ref()).unwrap_or(&self.live)
    }
    /// Old snapshots may contain fewer item records than the full total.
    pub fn unlisted_bytes(&self)->u64 {
        if self.tree().historical && self.tab==Tab::Files {
            self.shares.iter().fold(self.tree().at(self.folder).bytes,|left,&n|left.saturating_sub(n))
        }else{0}
    }
    pub fn id(&self)->Id{self.ids.get(self.selected).copied().unwrap_or(0)}
    pub fn page_size(&self)->usize{if self.tab==Tab::Cart{200}else{LIMIT}}
    pub fn page(&self)->usize{self.selected/self.page_size()*self.page_size()}
    pub fn busy(&self)->bool{self.job.is_some()||self.archive.as_ref().is_some_and(|s|s.tree.is_none())}
    pub fn trashing(&self)->bool{matches!(self.job,Some(Job::Trash(_)|Job::Update(_)))}
    pub fn progress(&self)->Option<&Progress>{if let Some(Job::Scan(p,_))=&self.job{Some(p)}else{None}}
    pub fn scan_mode(&self)->Method{
        if self.progress().is_some(){self.scan_clock.method()}else{self.live.method}
    }
    pub fn waiting_admin(&self)->bool{self.progress().is_some() && self.scan_clock.waiting()}
    pub fn scan_seconds(&self)->f32{
        if self.progress().is_some(){self.scan_clock.seconds()}else{self.live.elapsed}
    }
    pub fn scan_fallback(&self)->bool{
        if self.progress().is_some(){self.scan_clock.fallback()}else{self.last_fallback}
    }
    fn preferred_scan(&self)->Method{
        #[cfg(windows)]
        if !self.force_standard{return Method::Automatic}
        Method::Standard
    }
    pub fn say(&mut self,s:impl Into<String>){self.message=s.into();self.until=self.time+5.}
    pub fn weight(&self,ids:&[Id])->u64{ids.iter().map(|&id|self.tree().at(id).bytes).sum()}
    pub fn weight_live(&self)->u64{self.cart.iter().map(|&id|self.live.at(id).bytes).sum()}
    /// Rows that fit into the detail panel.
    pub fn rows(&self)->usize{8+((self.view.1-H).max(0.)/44.)as usize}
    /// Right edge of the uncovered part of the city.
    pub fn clear(&self)->f32{if self.side && self.insights.is_none(){self.view.0-PANEL}else{self.view.0}}
    /// Size behind the headline number.
    pub fn headline(&self)->u64{
        if self.id()==0{0}else if self.tab==Tab::Cart{self.weight(&self.cart)}else{self.tree().at(self.id()).bytes}
    }
    /// True while something moves that deserves the full frame rate.
    fn remaining(&self)->f32{
        let d=(self.phase.hour()-self.hour).rem_euclid(24.);
        if d>0.01&&d<23.99{d}else{0.}
    }
    pub fn lively(&self)->bool{
        if self.guide.is_some()||self.demo_picker.is_some(){return false}
        self.monitor.as_ref().is_some_and(|s|s.playing()||s.preview_moving())||self.time-self.stirred<2.5||self.intro.is_some()||self.time-self.built<3.||self.time-self.revived_at<1.5
            ||self.fx.is_some_and(|s|self.time-s<fx::LENGTH+1.5)||self.remaining()>0.
    }
    fn measure(&mut self){
        self.root_peak=self.live.at(0).children().map(|k|self.live.at(k).bytes).max().unwrap_or(0);
        self.series=if self.live.sample{(0..=30).map(|i|if i==30{self.live.at(0).bytes}else{sample_past(i).at(0).bytes}).collect()}
            else{Vec::new()};
    }
    pub fn install(&mut self,t:Tree){
        let cap=if t.sample{(1_000_000_000_000,20_000_000_000)}else{shell::capacity(&t.root)};
        self.install_with_capacity(t,cap)
    }
    fn install_with_capacity(&mut self,t:Tree,cap:(u64,u64)){
        self.last_fallback=false;self.reviewed_space=None;
        self.archive=None;
        self.guide=None;self.welcome=false;self.demo_picker=None;
        self.insights=None;
        self.monitor=None;
        self.dates=None;
        self.cap=cap;
        self.snaps.clear();
        self.side=!t.sample;self.intro=None;
        self.live=Arc::new(t);self.past=None;self.folder=0;self.cart.clear();self.tab=Tab::Files;
        self.dialog=Dialog::None;self.demo_loop=false;self.pending_refresh=false;
        self.cam=Camera{cx:self.cam.cx,cy:self.cam.cy,zoom:HOME_ZOOM*0.62,pitch:HOME_PITCH*0.72,angle:HOME_ANGLE-0.5,..Default::default()};self.zoom=HOME_ZOOM;
        self.measure();self.rebuild();
    }
    pub fn request(&mut self,path:PathBuf){
        self.request_with(path,self.preferred_scan())
    }
    fn request_with(&mut self,path:PathBuf,mode:Method){
        if self.archive.is_some(){return}
        if self.busy()||self.monitor.is_some()||self.guide.is_some()||self.demo_picker.is_some(){return}
        self.welcome=false;self.zones.clear();self.hover=None;self.until=-1.;
        self.leave_insights();
        self.demo_loop=false;self.intro=None;self.dialog=Dialog::None;self.stop();
        let pr=Arc::new(Progress::default());let p=pr.clone();let (tx,rx)=mpsc::channel();
        self.busy_start=self.time;
        self.goal=if path.parent().is_none(){let(all,free)=shell::capacity(&path);all.saturating_sub(free)}else{0};
        let count=worker_count(self.threads,self.battery);
        self.scan_clock=Arc::new(crate::scan_session::Clock::new(&path,mode));
        let clock=self.scan_clock.clone();
        let language=crate::lang::current();
        std::thread::spawn(move||{
            crate::lang::set(language);
            let mut notification=None;
            let result=clock.scan(&path,p.clone(),count).and_then(|tree|Completed::finish(tree,&p,&mut notification));
            let _=tx.send(result);
            if let Some((dir,event))=notification{crate::schedule::alerts::deliver(&dir,&event);}
        });
        self.job=Some(Job::Scan(pr,rx));
    }
    fn poll(&mut self){
        use shell::vault::Failure;
        if self.job.is_none(){return}
        let result=match &self.job{
            Some(Job::Scan(_,rx)|Job::Update(rx))=>rx.try_recv().map(|v|v.map(Some).map_err(Failure::Before)),
            Some(Job::Trash(rx))=>rx.try_recv().map(|v|v.map(|()|None)),
            None=>return,
        };
        match result{
            Err(mpsc::TryRecvError::Empty)=>(),
            Err(mpsc::TryRecvError::Disconnected)=>{
                self.restored=None;
                let trash=self.trashing();
                self.job=None;
                if trash {self.invalidate_move(tr!(Failed).into());}
                else{self.say(tr!(Failed));}
            }
            Ok(res)=>{
                #[cfg(windows)]
                let was_scan=self.progress().is_some();
                self.job=None;
                match res{
                    Err(Failure::Before(e))=>{
                        #[cfg(windows)]
                        if was_scan && self.scan_clock.method()==Method::Mft &&
                            (e==tr!(NtfsDenied)||e==tr!(NtfsUnavailable)||e==tr!(NtfsFailed)){
                            self.dialog=Dialog::Disks;
                            self.zones.clear();
                        }
                        self.restored=None;
                        self.say(e);
                    }
                    Err(Failure::After(e))=>{
                        // The OS may have moved only part of the list. Never
                        // reuse that snapshot or run another scan without input.
                        self.invalidate_move(e);
                    }
                    Ok(Some(done))=>{
                        self.install_with_capacity(done.tree,done.cap);
                        self.last_fallback=self.scan_clock.fallback();
                        self.snaps=done.snaps;
                        self.series=done.series;
                        self.refresh_alerts();
                        if let Some(path)=self.restored.take().filter(|p|p.parent()==Some(&self.live.root)){
                            if let Some(i)=self.ids.iter().position(|&id|self.live.path(id)==path){
                                self.select(i);
                                self.cam.x=self.target.0;self.cam.y=self.target.1;
                                self.built=self.time-9.;
                                if !self.calm{
                                    self.revived=vec![self.id()];
                                    self.revived_at=self.time;
                                }
                            }
                        }
                        if let Some(msg)=done.message{self.say(msg)}
                    }
                    Ok(None)=>{
                        self.marked=self.cart.clone();self.fx=Some(self.time);self.pending_refresh=true;
                        if self.auto_clip{self.queue_movie(true);}
                        self.say(tr!(RecycleDone))
                    }
                }
            }
        }
    }
    fn queue_movie(&mut self,completed:bool){
        if self.exporting||self.movie.is_some(){
            self.say(tr!(ClipBusy));return
        }
        let Some(clip)=crate::clip::Job::for_view(self,completed)else{
            self.say(tr!(PickBuilding));return
        };
        self.movie=Some(crate::clip::Export::Demolition(clip));
        self.say(tr!(Rendering));
    }
    fn sync_selection(&mut self){
        self.guard_path=self.tree().guarded_path(self.id());
        self.comparison=if let Some(old)=self.past.as_ref(){
            let name=&old.at(self.id()).name;
            self.live.at(0).children().map(|j|self.live.at(j)).find(|n|&n.name==name).map(|n|n.bytes)
        }else{None}
    }
    pub fn stop(&mut self){
        if self.fx.take().is_some(){self.revived=std::mem::take(&mut self.marked);self.revived_at=self.time;}
        self.marked.clear();
    }
    fn rebuild(&mut self){
        self.stop();self.revived.clear();self.hover=None;
        let mut ids=match self.tab{
            Tab::Files=>self.tree().top(self.folder),
            Tab::Caches=>self.tree().factories(self.folder),
            Tab::Cart=>self.cart.clone()
        };
        self.tree().sort(&mut ids);
        self.shares=[0;4];
        for &id in &ids{let n=self.tree().at(id);let(k,b)=(Class::of(n,self.tree().as_of)as usize,n.bytes);self.shares[k]+=b;}
        self.ids=ids;self.selected=0;self.scroll=0;self.sync_selection();
        self.built=self.time;self.target=(0.,0.);self.cam.x=0.;self.cam.y=0.;self.dragged=false;
    }
    pub fn select(&mut self,i:usize){
        if i>=self.ids.len(){return}
        let before=self.page();
        self.stop();self.selected=i;self.target=grid(i%self.page_size());self.side=true;self.dragged=false;
        self.sync_selection();
        if before!=self.page(){self.built=self.time;}
        if i<self.scroll||i>=self.scroll+self.rows(){self.scroll=i.saturating_sub(3)}
    }
    fn add(&mut self,id:Id)->bool{
        if self.past.is_some()||!shell::allowed(&self.live,id)||self.cart.len()>=200{return false}
        if self.cart.iter().any(|&v|self.live.contains(v,id)||self.live.contains(id,v)){return false}
        self.cart.push(id);true
    }
    fn timeline(&mut self,i:usize){
        if self.past.is_some()&&self.past_i==i{return}
        let original=if self.folder==0&&self.tab==Tab::Files{Some(self.tree().at(self.id()).name.clone())}else{None};
        self.folder=0;self.tab=Tab::Files;self.past_i=i;
        let past=if self.live.sample{Some(sample_past(i))}else{self.snaps.get(i).and_then(|s|history::read(s,&self.live.root))};
        if past.is_none(){self.say(tr!(ReadHistory))}
        self.past=past;self.rebuild();self.built=self.time-9.;
        self.follow_name(original);
    }
    fn follow_name(&mut self,original:Option<std::ffi::OsString>){
        if let Some(name)=original{
            if let Some(k)=self.ids.iter().position(|&i|self.tree().at(i).name==name){
                let side=self.side;
                self.select(k);self.side=side;self.built=self.time-9.;
                self.cam.x=self.target.0;self.cam.y=self.target.1;
            }
        }
    }
    pub fn preview(&mut self){
        if self.archive.is_some(){return}
        if self.monitor.is_some()||self.ids.is_empty(){return}
        if self.fx.is_some(){self.stop();return}
        self.target=grid(self.selected%self.page_size());self.dragged=false;
        self.marked=if self.tab==Tab::Cart{self.cart.clone()}else{vec![self.id()]};
        self.fx=Some(self.time);self.until=-1.;
    }
    /// Any deliberate input ends the opening flight and the sample loop.
    pub fn wake(&mut self){
        // The skyline is already visible at launch. Interrupting the flight
        // should let the existing tower animation finish without skipping.
        if self.welcome {self.welcome=false;self.zones.clear();self.intro=None;}
        self.stirred=self.time;
        if self.intro.take().is_some(){self.built=self.built.min(self.time-1.2);}
        self.demo_loop=false;
    }
    pub fn watch(&mut self, root:PathBuf) {
        if self.archive.is_some(){return}
        if self.busy() || self.pending_refresh || self.dialog!=Dialog::None { return }
        if !self.cart.is_empty() { self.say(tr!(LiveCart)); return }
        self.wake();
        self.stop();
        // Release the potentially very large previous scan. If the refresh on
        // exit fails or is cancelled, only the read-only sample is left.
        if !self.live.sample || self.past.is_some() { self.install(demo()); }
        self.enter_session(crate::live::Session::start(root,worker_count(self.threads,self.battery)));
    }
    fn enter_session(&mut self, session:crate::live::Session) {
        self.monitor=Some(session);
        self.clip_names=false;
        self.side=false;
        self.hide=false;
        self.zones.clear();
        self.until=-1.;
        self.action(Action::Reset);
    }
    pub fn poll_watch(&mut self) {
        if self.monitor.as_mut().is_some_and(|s|s.poll()) { self.stirred=self.time; }
    }
    pub fn open_dates(&mut self, root:PathBuf, from_schedule:bool, wait:bool) {
        if self.archive.is_some(){return}
        self.wake();
        self.stop();
        let mut picker=crate::dates::Picker::new(self,root,from_schedule);
        if let Some(base)=history::base() {
            if wait {picker.load(&base)} else {picker.start(base)}
        }else{picker.message=tr!(ReadHistory).into()}
        self.dates=Some(picker);
        self.dialog=Dialog::Dates;
        self.zones.clear();
    }

    fn date_action(&mut self,act:Action) {
        use crate::dates::Command;
        let Some(picker)=self.dates.as_mut() else {return};
        match act {
            Action::Close=>self.quit=true,
            Action::Cancel=>{
                self.dialog=if picker.from_schedule{Dialog::Schedule}else if picker.alert.is_some(){Dialog::Alerts}else{Dialog::None};
                self.dates=None;
                self.zones.clear();
            }
            Action::Dates(Command::Compare)=>{
                if let Some(session)=picker.pair() {
                    self.dialog=Dialog::None;
                    self.enter_session(session);
                }else{picker.message=tr!(ReadHistory).into();}
            }
            Action::Dates(cmd)=>picker.edit(cmd),
            _=>{}
        }
    }

    fn schedule_action(&mut self,act:Action) {
        use crate::schedule::Edit;
        match act {
            Action::Schedule(Edit::History(i))=>{
                if let Some(root)=self.schedule.draft.folders.get(i).cloned() {
                    self.open_dates(root,true,false)
                }
            }
            Action::Schedule(edit)=>{
                self.schedule.message.clear();
                self.schedule.problem=false;
                match self.schedule.change(edit,self.hwnd) {
                    Ok(()) if edit==Edit::Save=>{
                        self.refresh_alerts();
                        self.schedule=crate::schedule::Editor::open();
                        if !self.schedule.problem {self.schedule.message=tr!(ScheduleSaved).into();}
                    }
                    Err(error)=>{
                        self.schedule.problem=true;
                        self.schedule.message=if edit==Edit::Save && error!=tr!(ScheduleEmpty) && error!=tr!(ScheduleLocal) && error!=tr!(AlertReady) {
                            format!("{}  {error}",tr!(ScheduleFailure))
                        }else{error};
                    }
                    _=>{}
                }
            }
            Action::Cancel | Action::Settings=>{
                self.schedule_summary=crate::schedule::Editor::summary();
                self.dialog=Dialog::Settings;self.zones.clear();
            }
            Action::Close=>self.quit=true,
            _=>{}
        }
    }
    pub fn refresh_alerts(&mut self){
        self.alerts=Log::open();
        self.clearing_alerts=false;
        self.alert_poll=self.alerts.enabled.then(std::time::Instant::now);
    }
    fn alerts_action(&mut self,act:Action){
        use Action::*;
        let confirm=std::mem::take(&mut self.clearing_alerts);
        match act{
            Close=>self.quit=true,
            Cancel if confirm=>{},
            Cancel|Alerts=>{
                if self.alerts.sample {self.refresh_alerts();}
                self.dialog=Dialog::None;
            }
            Scheduling|AlertTrack=>{
                if self.alerts.sample{self.refresh_alerts();}
                self.schedule=crate::schedule::Editor::open();
                if act==AlertTrack&&!self.live.sample&&!self.schedule.problem{
                    let path=self.live.path(self.folder);
                    if !self.schedule.draft.folders.contains(&path){
                        if let Err(e)=self.schedule.add(path){
                            self.schedule.message=e;self.schedule.problem=true;
                        }
                    }
                    if !self.schedule.problem{self.schedule.draft.growth=true;}
                }
                self.dialog=Dialog::Schedule;
            }
            AlertDemo if self.alerts.sample=>self.refresh_alerts(),
            AlertDemo=>self.alerts=Log::demo(),
            AlertPage(step)=>{
                let last=self.alerts.events.len().saturating_sub(1)/Log::PAGE;
                self.alerts.page=self.alerts.page.saturating_add_signed(step as isize).min(last);
            }
            AlertReview(i) if !self.alerts.sample=>{
                if let Some(e)=self.alerts.events.get(i).cloned(){
                    self.open_dates(e.root.clone(),false,false);
                    if let Some(p)=&mut self.dates{p.alert=Some(e);}
                }
            }
            AlertRead if self.alerts.unread()>0=>self.alerts.acknowledge(false),
            AlertClear if !self.alerts.sample&&!self.alerts.events.is_empty()=>{
                if confirm {self.alerts.acknowledge(true)}else{self.clearing_alerts=true}
            }
            _=>{}
        }
        self.zones.clear();
    }
    /// Whitelist navigation and display controls. Nothing here can enqueue
    /// filesystem operations using a transient sample or a replay.
    fn watch_action(&mut self, act:Action) {
        use Action::*;
        if self.dates.is_some() && matches!(act,Cancel|Analyze|Replay|CompareDates) {
            self.monitor=None;
            let picker=self.dates.take().unwrap();
            picker.restore(self);
            self.dates=Some(picker);
            self.dialog=Dialog::Dates;
            self.zones.clear();
            return
        }
        let session=self.monitor.as_mut().unwrap();
        if session.analysis().is_some() {
            match act {
                Close=>self.quit=true,
                Cancel|Analyze|Replay=>{session.end_analysis();self.dragged=false;self.zones.clear();}
                Range(cmd)=>{
                    if self.dates.is_some() && !matches!(cmd,RangeCmd::Side(_)|RangeCmd::Gains(_)|RangeCmd::Pick(_)|RangeCmd::Scroll(_)){return}
                    session.edit_analysis(cmd);
                    if !matches!(cmd,RangeCmd::Scroll(_)){self.dragged=false;}
                }
                LiveSelect(i)=>{session.select_lot(i);self.dragged=false;}
                Reset=>{self.zoom=HOME_ZOOM;self.over=false;self.dragged=false;
                    self.cam.angle=HOME_ANGLE;self.cam.pitch=HOME_PITCH;}
                _=>{}
            }
            return
        }
        match act {
            Close=>self.quit=true,
            Cancel if session.demo=>{
                self.install(demo());
                self.zones.clear();
            }
            Live|LiveBack if session.demo=>{
                if let Some(path)=shell::folder(self.hwnd) {self.watch(path)}
            }
            Cancel if session.replaying()=>{session.back();self.target=(0.,0.);}
            Live|Cancel=>{
                let root=self.monitor.take().unwrap().root;
                self.install(demo());
                self.zones.clear();
                self.request(root);
            }
            LiveBack=>{session.back();self.target=(0.,0.);}
            Analyze=>{
                if session.analyze() {self.dragged=false;self.zones.clear();}
                else {self.say(tr!(RangeUnavailable));}
            }
            Replay=>{
                if session.replay() { self.target=(0.,0.);self.dragged=false; }
                else { self.say(tr!(LiveNoData)); }
            }
            LiveSpeed=>session.cycle_speed(),
            LivePreview=>session.toggle_preview(),
            ClipNames=>self.clip_names=!self.clip_names,
            LiveSeek(q)=>session.seek(q as f32/10000.,self.calm),
            Preview if session.replaying()=>session.toggle(),
            Preview=>self.action(Replay),
            LiveSelect(i) if session.view.ids.get(i).is_some_and(|&id|id!=0)=>{
                session.view.selected=Some(i);
                self.target=grid(i);
                self.dragged=false;
            }
            Clip=>{
                if self.exporting||self.movie.is_some() { self.say(tr!(ClipBusy)); }
                else if !session.recording().ready() { self.say(tr!(LiveNoData)); }
                else {
                    let rec=session.recording();
                    let recording=if self.clip_names{rec.clone()}else{rec.anonymous()};
                    self.movie=Some(crate::clip::Export::Replay{recording,preview:session.view.previewing()});
                    self.say(tr!(Preparing));
                }
            }
            Reset=>{
                session.view.selected=None;
                self.target=(0.,0.); self.zoom=HOME_ZOOM; self.over=false; self.dragged=false;
                self.cam.angle=HOME_ANGLE;self.cam.pitch=HOME_PITCH;
            }
            _=>{}
        }
    }
    pub fn action(&mut self,act:Action){
        use Action::*;
        // Opening the chooser is reversible, even during the demo's final
        // countdown. A real scan or watcher can never be replaced this way.
        if self.demo_picker.is_some(){
            match act{
                Cancel|Demos|Replay=>self.demo_picker=None,
                FocusDemo(kind)=>{self.demo_picker=Some(kind);self.mouse=(-10.,-10.);}
                PlayDemo(_)=>{},
                Close=>self.quit=true,
                _=>return,
            }
            self.zones.clear();
            if !matches!(act,PlayDemo(_)){return}
        }
        // Help is a layer over the current view, including search and a frozen
        // replay. Don't let clicks, Escape or typed shortcuts reach that view.
        if self.guide.is_some(){
            match act{
                Cancel|Guide=>self.guide=None,
                GuideTab(page)=>self.guide=Some(page),
                Close=>self.quit=true,
                _=>return,
            }
            self.zones.clear();self.hover=None;
            return
        }
        if act==Guide {
            if self.dialog==Dialog::None && !self.busy() && !self.pending_refresh{
                self.guide=Some(GuidePage::Colors);
                self.hide=false;self.hover=None;self.zones.clear();
            }
            return
        }
        // Help owns Escape and the arrow keys while it overlays an archive.
        // Keep the archive whitelist ahead of every explorer action.
        if self.archive.is_some(){self.archive_action(act);return}
        // A stale drive button must never open a volume or request elevation.
        #[cfg(windows)]
        if let MftDrive(i)=act{
            if self.dialog==Dialog::Disks && !self.busy() && !self.pending_refresh && self.cart.is_empty()
                && self.ntfs_drives.get(i)==Some(&true) && !self.exporting && self.movie.is_none(){
                if let Some(root)=self.drives.get(i){
                    self.request_with(root.clone(),Method::Mft);
                }
            }
            return
        }
        #[cfg(windows)]
        let from_welcome=self.welcome;
        if matches!(act,Demos|Replay|PlayDemo(_)) && self.live.sample && self.past.is_none()
            && self.dialog==Dialog::None && self.insights.is_none() && !self.busy() && !self.pending_refresh
            && self.monitor.as_ref().is_none_or(|s|s.demo&&s.analysis().is_none()){
            if let PlayDemo(kind)=act {
                let launch_view=(!self.calm && (self.welcome||self.monitor.is_some())).then_some(self.cam);
                self.wake();self.stop();
                self.install(demo());
                self.enter_session(crate::live::Session::example(kind));
                if let Some(cam)=launch_view{self.cam=cam;self.homing=true;}
            }else{
                self.demo_picker=Some(self.monitor.as_ref().and_then(|s|s.recording().scenario).unwrap_or(Scenario::Game));
                self.hide=false;self.zones.clear();self.hover=None;
            }
            return
        }
        if self.welcome {
            match act {
                Nothing=>return,
                Explore|Cancel=>{self.wake();self.homing=!self.calm;return}
                Less|More|Rotate=>self.take_over(),
                Folder=>{
                    if let Some(path)=shell::folder(self.hwnd){self.request(path);}
                    return
                }
                _=>{}
            }
        }
        self.wake();
        if self.trashing()||self.pending_refresh&&act!=Close{return}
        if self.busy()&&act!=Cancel&&act!=Close{return}
        if self.insights.is_some() {
            self.insight_action(act);
            return
        }
        if self.monitor.is_some()&&!matches!(act,Full|Less|More|Light(_)|Rotate|Overhead) {
            self.watch_action(act);
            return
        }
        if self.dialog==Dialog::Dates {self.date_action(act);return}
        if self.dialog==Dialog::Schedule {self.schedule_action(act);return}
        if self.dialog==Dialog::Alerts {self.alerts_action(act);return}
        if self.dialog==Dialog::Vault {
            use shell::vault::Command as V;
            match act{
                VaultCmd(V::Move) if !self.vault.busy()=>{
                    let label=if self.vault.offline{tr!(VaultReconnect)}else{tr!(VaultLocation)};
                    if let Some(parent)=shell::folder_for(self.hwnd,label){self.vault.choose_location(parent);}
                }
                VaultCmd(V::Restore) if !self.cart.is_empty()=>self.vault.message=tr!(VaultCart).into(),
                VaultCmd(cmd)=>self.vault.action(cmd),
                Cancel|Vault if self.vault.cancel()=>{
                    self.dialog=if self.vault.from_review && !self.cart.is_empty(){
                        self.vault.review(&self.live,&self.cart);
                        Dialog::Review
                    }else{Dialog::None};
                }
                Close if !self.vault.busy()=>self.quit=true,
                _=>{}
            }
            self.zones.clear();return
        }
        if self.dialog==Dialog::Reports {
            match act{
                ReportCmd(cmd)=>self.reports.action(cmd,&self.live,self.cap,&self.snaps,&self.series,self.hwnd),
                Cancel|Reports if !self.reports.busy()=>self.dialog=Dialog::None,
                Close if !self.reports.busy()=>self.quit=true,
                _=>{}
            }
            self.zones.clear();return
        }
        if self.dialog==Dialog::SystemSpace{
            match act{
                #[cfg(windows)]
                RetrySystemSpace if !self.live.sample && self.hwnd!=0=>{
                    self.system_space.retry(self.hwnd);
                    self.zones.clear();
                }
                Cancel|SpaceReport=>{self.dialog=Dialog::Space;self.system_space=Default::default();}
                Close=>self.quit=true,
                _=>{}
            }
            self.zones.clear();return
        }
        if self.dialog==Dialog::Space {
            match act{
                SystemSpace=>{
                    self.system_space=crate::space::Panel::open(&self.live);
                    self.dialog=Dialog::SystemSpace;
                }
                Cancel|SpaceReport=>self.dialog=Dialog::None,
                Close=>self.quit=true,
                Disks=>{self.dialog=Dialog::None;self.action(Disks);}
                _=>{}
            }
            self.zones.clear();return
        }
        if self.dialog==Dialog::Languages{
            match act {
                Language(i) if i==crate::lang::AUTO||i<crate::lang::CODES.len()=>{
                    crate::lang::set(i);
                    self.schedule_summary=crate::schedule::Editor::summary();
                    self.until=-1.;
                    // File and folder names on disk must never be translated.
                    if self.live.sample{
                        let localized=demo();
                        self.live=Arc::new(localized);
                        if self.past.is_some(){self.past=Some(sample_past(self.past_i));}
                    }
                    self.scene.signs=crate::sign::Signs::default();
                    self.dialog=Dialog::Settings;
                }
                Cancel=>self.dialog=Dialog::Settings,
                Close=>self.quit=true,
                _=>{}
            }
            return;
        }
        if self.dialog==Dialog::Settings{
            match act{
                Scheduling=>{
                    self.schedule=crate::schedule::Editor::open();
                    self.dialog=Dialog::Schedule;
                    self.zones.clear();
                }
                Languages=>self.dialog=Dialog::Languages,
                Quality(i) if i<=2=>self.quality=i,
                #[cfg(windows)]
                ForceStandard(on)=>{
                    if crate::scan_session::store_standard(on).is_ok(){
                        self.force_standard=on;self.until=-1.;
                    }else{self.say(tr!(ScanSettingFailed))}
                    self.zones.clear();
                }
                Threads(i) if i<=12=>self.threads=i,
                AutoClip=>self.auto_clip=!self.auto_clip,
                ShowClips=>{
                    if let Ok(p)=crate::clip::folder(){shell::open_folder(&p)}
                }
                Cancel|Settings=>self.dialog=Dialog::None,
                Close=>self.quit=true,
                _=>{}
            }
            return;
        }
        if self.dialog==Dialog::Review{
            match act{
                Vault=>{self.vault.from_review=true;self.vault.open();self.dialog=Dialog::Vault;self.zones.clear();return}
                VaultCmd(shell::vault::Command::Path(page))=>{self.vault.path_page=page;self.zones.clear();return}
                Cancel=>self.vault=Default::default(),
                _=>{}
            }
        }
        if self.dialog!=Dialog::None&&!matches!(act,Cancel|Close|Confirm|Next|Prev|Drive(_)){return}
        let id=self.id();
        match act{
            Archive=>if let Err(err)=self.open_archive(id,false){self.say(err)},
            SpaceReport if self.past.is_none()=>{self.dialog=Dialog::Space;self.zones.clear();}
            Vault if self.past.is_none()=>{
                self.vault.from_review=false;
                self.vault.open();self.dialog=Dialog::Vault;self.zones.clear();
            }
            Reports if self.past.is_none()=>{self.reports=Default::default();self.dialog=Dialog::Reports;self.zones.clear();}
            Alerts=>{self.refresh_alerts();self.dialog=Dialog::Alerts;self.zones.clear();}
            Analyze|CompareDates=>{
                let path=if self.live.sample {shell::folder(self.hwnd)}else{Some(self.live.root.clone())};
                if let Some(path)=path {self.open_dates(path,false,false)}
            }
            Live if self.past.is_none()=>{
                if !self.cart.is_empty(){self.say(tr!(LiveCart))}
                else if self.live.sample {
                    if let Some(path)=shell::folder(self.hwnd) {self.watch(path)}
                }else{self.watch(self.live.path(self.folder))}
            }
            Replay=>self.say(tr!(LiveNone)),
            Nothing=>{},
            Demo=>self.install(demo()),
            Close=>{if let Some(Job::Scan(p,_))=&self.job{p.cancel.store(true,Ordering::Relaxed)}self.quit=true},
            Full=>self.full=!self.full,
            Search|Duplicates|Forecast if self.past.is_none()=>self.open_insights(act),
            Folder=>{if let Some(p)=shell::folder(self.hwnd){self.request(p)}},
            Settings=>{
                self.schedule_summary=crate::schedule::Editor::summary();
                self.dialog=Dialog::Settings;
            }
            Clip=>self.queue_movie(false),
            Disks=>{
                self.drives=shell::drives();
                self.drive_stats=self.drives.iter().map(|p|shell::capacity(p)).collect();
                #[cfg(windows)]
                {
                    self.disks_from_welcome=from_welcome;
                    let allowed=self.cart.is_empty() && !self.exporting && self.movie.is_none();
                    self.ntfs_drives=self.drives.iter().map(|p|allowed && crate::scan::ntfs::eligible(p)).collect();
                }
                self.zones.clear();self.hover=None;self.until=-1.;
                self.dialog=Dialog::Disks
            },
            Drive(i) if self.dialog==Dialog::Disks=>if let Some(p)=self.drives.get(i){self.request(p.clone())},
            Refresh=>{if self.live.sample{self.install(demo())}else{self.request(self.live.root.clone());}},
            Parent=>{
                if self.past.is_some(){self.action(Today)}
                else if self.tab!=Tab::Files{self.tab=Tab::Files;self.rebuild()}
                else if self.folder!=0{self.action(Jump(self.live.at(self.folder).parent))}
            }
            // Climbs to a folder above and selects the branch we came from.
            Jump(to) if self.past.is_none()&&self.live.contains(to,self.folder)=>{
                let mut from=self.folder;while from!=to&&self.live.at(from).parent!=to{from=self.live.at(from).parent}
                self.folder=to;self.tab=Tab::Files;self.rebuild();
                if from!=to{if let Some(pos)=self.ids.iter().position(|&i|i==from){self.select(pos)}}
            }
            Today=>{
                if self.folder==0 && self.tab==Tab::Files && self.past.is_none(){return}
                let name=if self.past.is_some(){Some(self.tree().at(self.id()).name.clone())}else{None};
                self.past=None;self.folder=0;self.tab=Tab::Files;self.rebuild();self.follow_name(name);
            }
            History(i)=>self.timeline(i),
            Files=>{self.tab=Tab::Files;self.side=true;self.rebuild();}
            Caches if self.past.is_none()=>{self.tab=Tab::Caches;self.side=true;self.rebuild();}
            Cart if self.past.is_none()=>{self.tab=Tab::Cart;self.side=true;self.rebuild();}
            Info=>self.side=!self.side,
            Choose(i)=>self.select(i),
            Dive if id>0 && self.past.is_none()=>{
                let n=self.live.at(id);
                if n.dir(){self.folder=id;self.tab=Tab::Files;self.side=true;self.rebuild()}
                else if self.can_open_archive(id){self.action(Archive)}
                else{self.say(tr!(FileHint))}
            }
            Reveal if id>0&&!self.live.sample&&self.past.is_none()=>{
                let dir=if self.live.at(id).dir(){id}else{self.live.at(id).parent};
                shell::open_folder(&self.live.path(dir))
            }
            Toggle if id>0&&self.past.is_none()=>{
                if self.live.sample{self.say(tr!(DemoHint2));return}
                if let Some(i)=self.cart.iter().position(|&k|k==id){
                    self.cart.remove(i);
                    if self.tab==Tab::Cart{self.rebuild()}
                }else if !self.add(id){self.say(tr!(NoAdd))}
                else{self.say(tr!(Added))}
            }
            Stale if self.past.is_none()=>{
                if self.live.sample{self.say(tr!(RealOnly));return}
                let candidates=self.live.factories(self.folder);let before=self.cart.len();
                for k in candidates{if self.live.at(k).old(){self.add(k);}}
                self.say(msg!(AddCount,self.cart.len()-before));
            }
            Review if self.exporting&&self.auto_clip=>self.say(tr!(ClipBusy)),
            Review if !self.cart.is_empty()&&self.past.is_none()&&!self.live.sample=>{
                self.vault.review(&self.live,&self.cart);
                self.review=0;self.dialog=Dialog::Review;self.stop();
            }
            Prev if self.dialog==Dialog::Review=>{self.review=self.review.saturating_sub(1);self.vault.path_page=0;},
            Next if self.dialog==Dialog::Review&&self.review+1<self.cart.len()=>{self.review+=1;self.vault.path_page=0;},
            Confirm if self.dialog==Dialog::Review&&self.vault.ready()&&self.review+1==self.cart.len()&&self.past.is_none()&&!self.live.sample=>{
                match self.vault.confirmation(&self.live,&self.cart){
                    Err(e)=>{self.dialog=Dialog::None;self.say(e)}
                    Ok(items)=>{
                        let owner=self.hwnd;
                        if owner==0||!crate::win::confirm(owner,&items,self.weight(&self.cart)){return}
                        self.dialog=Dialog::None;self.tab=Tab::Cart;self.rebuild();
                        let(tx,rx)=mpsc::channel();
                        self.job=Some(Job::Trash(rx));
                        let language=crate::lang::current();
                        self.reviewed_space=self.vault.reviewed_space();
                        let reviewed=self.vault.take_review();
                        std::thread::spawn(move||{crate::lang::set(language);let _=tx.send(shell::vault::recycle(&items,owner,&reviewed));});
                    }
                }
            }
            Preview=>self.preview(),
            Cancel=>{
                #[cfg(windows)]
                if self.dialog==Dialog::Disks{
                    self.dialog=Dialog::None;self.zones.clear();self.hover=None;self.until=-1.;
                    if self.disks_from_welcome{self.welcome()}
                    return
                }
                if let Some(Job::Scan(p,_))=&self.job{p.cancel.store(true,Ordering::Relaxed);}
                else if self.dialog!=Dialog::None{self.dialog=Dialog::None}
                else if self.fx.is_some(){self.stop()}
                else if self.past.is_some(){self.action(Today)}
                else if self.full{self.full=false}
                else if self.side{self.side=false}
            }
            Reset=>{
                // Take the short way round after several turns.
                let turn=std::f32::consts::TAU;self.cam.angle=HOME_ANGLE+(self.cam.angle-HOME_ANGLE+turn*0.5).rem_euclid(turn)-turn*0.5;
                self.target=grid(self.selected%self.page_size());self.zoom=HOME_ZOOM;self.over=false;self.dragged=false;self.homing=true;
            }
            Less=>{self.take_over();self.zoom=(self.zoom/1.17).max(6.);}
            More=>{self.take_over();self.zoom=(self.zoom*1.17).min(70.);}
            Light(p)=>self.phase=p,
            Overhead=>{self.over=!self.over;self.dragged=false;}
            Rotate=>{if self.touring(){self.take_over();}self.cam.angle+=0.45;}
            _=>()
        }
    }
}
impl App{
    pub fn hit(&self,p:Pt)->Action{
        if let Some(z)=self.zones.iter().rev().find(|z|z.hit(p)){
            if z.4==Action::RangeTrack {
                if let Some(s)=&self.monitor {
                    if let Some(a)=s.analysis() {
                        let f=((p.0-z.0)/z.2).clamp(0.,1.);
                        return Action::Range(RangeCmd::Marker(a.nearest_handle(s.recording(),f),(f*10000.).round() as u16))
                    }
                }
                return Action::Nothing
            }
            if matches!(z.4,Action::LiveSeek(_)) {
                return Action::LiveSeek(((p.0-z.0)/z.2*10000.).round() as u16)
            }
            if z.4==Action::Scrub {
                if let Some(i)=crate::ui::point_index(self,p){
                    return if i+1==self.series.len(){Action::Today}else{Action::History(i)}
                }
                return Action::Nothing
            }
            return z.4
        }
        if self.guide.is_some()||self.demo_picker.is_some()||self.dialog!=Dialog::None||self.busy(){return Action::Nothing}
        if let Some(id)=self.scene.pick(self.cam,p){
            if self.insights.is_some(){return Action::Insight(insights::Command::Building(id))}
            if self.monitor.is_some() {return Action::LiveSelect(id as usize-1)}
            if let Some(i)=self.ids[self.page()..].iter().take(self.page_size()).position(|&v|v==id){
                return Action::Choose(self.page()+i)
            }
        }
        Action::Nothing
    }
    /// Touchpads and precise wheels send a notch in many small parts, while
    /// lists move in whole steps. Keep the rest until it adds up to one.
    fn steps(&mut self,delta:f32)->i32{
        if self.wheel_rest*delta<0.{self.wheel_rest=0.}
        self.wheel_rest+=delta;
        let whole=self.wheel_rest.trunc();
        self.wheel_rest-=whole;
        whole as i32
    }
    /// `delta` counts notches of the wheel, positive away from the user.
    pub fn wheel(&mut self,delta:f32){
        if self.guide.is_some()||self.demo_picker.is_some(){return}
        if self.insights.is_some() {
            if self.mouse.0<insights::WIDTH {
                let n=self.steps(delta);
                if n!=0{self.action(Action::Insight(insights::Command::Step(-n)));}
            }else{self.zoom=(self.zoom*1.14f32.powf(delta)).clamp(6.,70.);}
            return
        }
        if self.dialog==Dialog::Dates {
            let side=usize::from(self.mouse.0>=self.view.0*0.5);
            let rows=self.steps(delta*3.);
            if rows!=0{self.date_action(Action::Dates(crate::dates::Command::Page(side,-rows)));}
            return
        }
        if self.busy()||self.dialog!=Dialog::None{return}
        if self.welcome{self.take_over();}
        self.wake();
        if self.mouse.0<crate::live::PANEL && self.monitor.as_ref().is_some_and(|s|s.analysis().is_some()) {
            let n=self.steps(delta);
            if n!=0{self.action(Action::Range(RangeCmd::Scroll(-n)));}
            return
        }
        if self.side&&self.mouse.0>self.clear(){
            let rows=self.steps(delta*3.);
            self.scroll=(self.scroll as isize-rows as isize).clamp(0,self.ids.len().saturating_sub(self.rows())as isize)as usize;
        }else{self.take_over();self.zoom=(self.zoom*1.14f32.powf(delta)).clamp(6.,70.);}
    }
    /// Moves the city with the pointer, or turns and tilts it with the right button.
    /// The picture a finished replay asks for, until the user moves the camera.
    fn finale(&self)->Option<(Pt,f32)>{
        self.monitor.as_ref().map(|s|&s.view).filter(|v|!self.dragged&&v.selected.is_none())?.finale
    }
    /// Zooming by hand continues from the picture on screen.
    fn take_over(&mut self){
        if self.welcome||self.finale().is_some()||self.touring(){
            self.zoom=self.cam.zoom;self.target=(self.cam.x,self.cam.y);self.dragged=true;
        }
    }
    fn touring(&self)->bool{
        !self.dragged && !self.calm && self.monitor.as_ref()
            .is_some_and(|s|s.view.shot.is_some() && s.view.selected.is_none())
    }
    pub fn drag(&mut self,from:Pt,to:Pt,right:bool){
        if self.guide.is_some()||self.demo_picker.is_some()||self.busy()||self.dialog!=Dialog::None{return}
        if self.welcome||self.touring(){self.take_over();}
        self.wake();self.dragged=true;self.homing=false;
        if right{
            self.cam.angle+=(to.0-from.0)*0.0062;self.cam.pitch=(self.cam.pitch+(to.1-from.1)*0.0021).clamp(0.16,0.97);
        }else{
            let(a,b)=(self.cam.ground(from),self.cam.ground(to));
            let count=if self.insights.is_some(){LIMIT}else{self.monitor.as_ref().map_or_else(||self.ids.len().min(self.page_size()),|s|s.view.ids.len())};
            let extent=(count as f32).sqrt()*6.+12.;
            // Near the horizon a pixel covers a huge distance, so limit it by the pointer travel.
            let travel=(to.0-from.0).abs()+(to.1-from.1).abs();let reach=travel*2.4/(self.cam.zoom*self.cam.pitch);let step=|v:f32|v.clamp(-reach,reach);
            self.target=((self.target.0-step(b.0-a.0)).clamp(-extent,extent),(self.target.1-step(b.1-a.1)).clamp(-extent,extent));
            self.cam.x=self.target.0;self.cam.y=self.target.1;
        }
    }
    pub fn advance(&mut self,dt:f32){
        if self.demo_picker.is_some(){return}
        if self.guide.is_some(){
            // The watcher must keep recording while the reader studies the
            // guide. Playhead, camera, preview and timelines stay put.
            self.poll_watch();
            return
        }
        self.time+=dt;
        self.poll_archive();
        self.poll();
        if self.dialog==Dialog::Review{self.vault.poll_estimate();}
        if self.dialog==Dialog::Vault{
            if let Some(path)=self.vault.poll(){
                self.dialog=Dialog::None;
                if let Some(parent)=path.parent(){
                    self.request(parent.to_owned());
                    self.restored=Some(path);
                }
            }
        }
        if self.dialog==Dialog::Reports{self.reports.poll();}
        if self.dialog==Dialog::SystemSpace{self.system_space.poll();}
        if self.archive.is_none() && self.dialog==Dialog::None && self.alert_poll.is_some_and(|t|t.elapsed().as_secs()>=30){
            self.refresh_alerts();
        }
        if let Some(picker)=self.dates.as_mut(){picker.poll();}
        self.poll_watch();
        self.advance_insights(dt);
        if let Some(s)=&mut self.monitor {
            s.advance(dt,self.calm);
            if !self.dragged {
                self.target=s.analysis().and_then(|a|a.anchor()).or_else(||s.view.focus()).map_or((0.,0.),grid);
            }
        }
        if self.pending_refresh&&self.fx.is_some_and(|s|self.time-s>fx::LENGTH){
            self.refresh_after_move();
        }
        let shot=if self.touring(){self.monitor.as_ref().and_then(|s|s.view.shot)}else{None};
        let mut swing=0.;
        if self.demo_loop&&self.live.sample&&self.time>=self.loop_at{
            let f=(self.time-self.loop_at).rem_euclid(LOOP);
            if(CALM..CALM+SHOW).contains(&f){
                if self.fx.is_none(){self.marked=vec![self.id()];self.fx=Some(self.time-f+CALM);}
            }else if self.fx.is_some(){self.stop()}
            swing=0.22*((self.time-self.loop_at)*std::f32::consts::TAU/LOOP).sin();
        }
        self.hover=if self.mouse.0<0.||self.mouse.1<0.{None}else{match self.hit(self.mouse){Action::Choose(i)=>self.ids.get(i).copied(),_=>None}};
        let finale=self.finale();
        if let Some((middle,_))=finale{self.target=middle;}
        if let Some(pose)=shot{self.target=pose.target;}
        let showing=self.fx.filter(|_|!self.dragged).map(|s|self.time-s);
        let close=showing.map_or(0.,|t|smooth(t/1.1));
        let zoom=shot.map_or_else(||finale.map_or(self.zoom,|(_,fit)|fit.min(self.zoom)),|pose|pose.zoom)
            *(1.+0.34*close).min((44./self.zoom).max(1.));
        let pitch=if self.over{0.955}else{HOME_PITCH-0.07*close};
        if let Some(s)=self.intro{
            let t=((self.time-s)/INTRO).clamp(0.,1.);
            fly(&mut self.cam,t);
            if t>=1.{self.intro=None;}
        }else{
            approach(&mut self.cam.zoom,zoom,if shot.is_some(){1.9}else if showing.is_some(){3.2}else{7.},dt);
            if self.over||!self.dragged{approach(&mut self.cam.pitch,pitch,if shot.is_some(){1.8}else if showing.is_some(){3.}else{6.},dt);}
            if let Some(pose)=shot{
                let delta=(pose.angle-self.cam.angle+std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)-std::f32::consts::PI;
                self.cam.angle+=delta*(1.-(-1.45*dt).exp());
                self.homing=false;
            }else if self.welcome&&!self.calm{
                // Ease into a gentle orbit from the stationary final pose.
                // Keep it independent of the explicit demolition show loop.
                let t=(self.time-self.loop_at).max(0.);
                self.cam.angle=HOME_ANGLE+0.15*smooth(t/3.)*(t*std::f32::consts::TAU/36.).sin();
            }else if self.demo_loop{approach(&mut self.cam.angle,HOME_ANGLE+swing,1.6,dt);}
            else if self.homing{approach(&mut self.cam.angle,HOME_ANGLE,5.,dt);if(self.cam.angle-HOME_ANGLE).abs()<0.002{self.homing=false;}}
            // A slow orbit gives the demolition some parallax.
            else if let Some(t)=showing{self.cam.angle+=dt*0.05*smooth(t)*(1.-smooth((t-fx::LENGTH)/2.));}
        }
        let(w,h)=self.view;let free=self.clear();
        let follow=if shot.is_some(){2.2}else{6.3};
        approach(&mut self.cam.x,self.target.0,follow,dt);approach(&mut self.cam.y,self.target.1,follow,dt);
        let offset=if self.welcome{246.}else if self.insights.is_some(){insights::WIDTH*0.5}else if self.monitor.is_some(){crate::live::PANEL*0.5}else if self.side{60.}else{44.};
        // Fit all 49 capacity plots between the tool switcher and footer.
        let cy=if self.insights.as_ref().is_some_and(|p|matches!(p.content,insights::Content::Future(_))){0.505}else{0.627};
        approach(&mut self.cam.cx,free*0.5+offset,6.3,dt);approach(&mut self.cam.cy,h*cy,6.3,dt);
        if self.cam.cx>w{self.cam.cx=w*0.5}
        approach(&mut self.flat,if self.over{1.}else{0.},6.,dt);
        // The clock only runs forwards, so dusk to night to day plays as a time-lapse.
        let left=self.remaining();
        if left>0.{self.hour+=left.min((left*1.35+1.1)*dt);}
        let goal=self.headline()as f64;
        self.shown+=(goal-self.shown)*(1.-(-9.*dt as f64).exp());
        if(goal-self.shown).abs()<goal*0.002+1.{self.shown=goal;}
    }
    pub fn paint(&mut self,art:&mut Art){
        self.view=(art.w,art.h);self.scene.pixel_scale=art.scale;
        if let Some(tool)=&self.insights {
            tool.draw(&mut self.scene,self.cam,self.view,self.time,self.hour,self.flat,self.hide);
            let mut zones=std::mem::take(&mut self.zones);zones.clear();
            art.fade=1.;
            if !self.hide{crate::ui::paint(self,art,&mut zones);}
            self.zones=zones;
            return
        }
        if let Some(session)=&self.monitor {
            session.view.draw(&mut self.scene,self.cam,self.view,self.time,self.hour,self.flat);
            let mut zones=std::mem::take(&mut self.zones);zones.clear();
            if !self.hide {crate::ui::paint(self,art,&mut zones);}
            self.zones=zones;
            return
        }
        let start=self.page();
        let end=(start+self.page_size()).min(self.ids.len());
        let tree=self.archive.as_ref().and_then(|a|a.tree.as_ref()).or(self.past.as_ref()).unwrap_or(&self.live);
        let mode=self.fx.map(|s|self.time-s);
        let largest=self.ids.first().map_or(0,|&k|tree.at(k).bytes);
        let baseline=if self.past.is_some(){self.root_peak.max(largest)}else{largest};
        let mut cam=self.cam;
        if let Some(t)=mode.filter(|_|!self.calm){let(x,y)=fx::tremor(t);cam.cx+=x;cam.cy+=y;}
        let film=if let Some(start)=self.intro{
            if self.welcome{1.-smooth(((self.time-start)/INTRO-0.45)/0.55)}else{1.}
        }else{mode.map_or(0.,|t|smooth(t*1.2)*(1.-smooth((t-fx::LENGTH)/1.5)))};
        self.scene.draw(Map{tree,baseline,items:&self.ids[start..end],selection:self.id(),hover:self.hover,removed:&self.marked,
            revived:&self.revived,since:self.time-self.revived_at,preview:mode,
            time:self.time,cam,view:self.view,rise:self.time-self.built,mood:mood::at(self.hour),low:self.flat,shift:(0.30+0.55*film)*(1.-self.flat)});
        let mut zones=std::mem::take(&mut self.zones);zones.clear();
        let waiting=self.busy()||self.dialog!=Dialog::None;
        art.fade=if waiting||self.welcome||self.guide.is_some()||self.demo_picker.is_some(){1.}else{self.intro.map_or(1.,|s|smooth((self.time-s-INTRO*0.66)/(INTRO*0.22)))};
        if(!self.hide||waiting)&&art.fade>0.{crate::ui::paint(self,art,&mut zones);}
        if self.live.sample && !waiting && !self.hide && self.intro.is_some() && art.fade==0. {
            crate::ui::demo_button(self,art,&mut zones);
        }
        self.zones=zones;
    }
}
#[cfg(test)]
mod job_tests{
    use super::*;
    #[test]
    fn vault_quota_error_preserves_reviewed_cart_and_does_not_rescan(){
        let mut a=App::new();
        a.cart=vec![1,2];
        let (tx,rx)=mpsc::channel();
        a.job=Some(Job::Trash(rx));
        tx.send(Err(shell::vault::Failure::Before(tr!(VaultFull).into()))).unwrap();
        a.poll();
        assert_eq!(a.message,tr!(VaultFull));
        assert_eq!(a.cart,vec![1,2]);
        assert!(!a.busy());
    }
    #[test]
    fn restore_selects_and_rebuilds_the_restored_item(){
        let mut a=App::new();
        let tree=demo();
        let path=tree.path(3);
        a.restored=Some(path.clone());
        let (tx,rx)=mpsc::channel();
        a.job=Some(Job::Scan(Arc::default(),rx));
        tx.send(Ok(Completed{tree,cap:(0,0),snaps:vec![],series:vec![],message:None})).ok().unwrap();
        a.poll();
        assert_eq!(a.live.path(a.id()),path);
        assert_eq!(a.revived,vec![3]);
    }
}
