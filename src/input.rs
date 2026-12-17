//! UI behavior shared by the Win32 and winit desktop hosts.
use crate::{app::{Action,App,Dialog},draw::Pt,shell};
use std::{path::PathBuf,time::{Duration,Instant}};

pub struct Options{pub path:Option<PathBuf>,pub full:bool,pub watch:bool,pub example:Option<crate::live::Scenario>,pub demos:bool,pub compare:bool,
    /// Writes a ten second measurement to disk-check.txt. `fixed` keeps full quality.
    pub bench:bool,pub measure:bool,pub quality:usize,pub threads:usize}

impl Options {
    pub fn open_scene(&self,app:&mut App) {
        if !self.bench && self.example.is_none() && !self.demos {app.refresh_alerts();}
        let path=self.path.clone();
        if self.compare {
            if let Some(path)=path.or_else(||shell::folder(app.hwnd)) {app.open_dates(path,false,false)}
            else {app.welcome()}
        }else if let Some(kind)=self.example {
            app.action(Action::PlayDemo(kind));
        }else if self.demos {
            app.welcome();app.action(Action::Demos);
        }else if self.watch {
            if let Some(path)=path.or_else(||shell::folder(app.hwnd)) {app.watch(path)}
            else {app.welcome()}
        }else if let Some(p)=path{app.request(p)}else if self.bench{app.open_show()}else{app.welcome()}
    }
}

/// Render MP4s on a separate thread. Keep polling while minimized and finish
/// the last export before the window host exits.
#[derive(Default)]
pub struct ClipWriter(Option<std::thread::JoinHandle<Result<String,String>>>);
impl ClipWriter {
    pub fn poll(&mut self,app:&mut App) {
        if self.0.as_ref().is_some_and(|job|job.is_finished()) {
            let result=self.0.take().unwrap().join().unwrap_or_else(|_|Err(tr!(VideoError).into()));
            app.exporting=false;
            app.say(result.unwrap_or_else(|error|error));
        }
        if self.0.is_none() {
            if let Some(job)=app.movie.take() {
                app.exporting=true;
                let selected=crate::lang::current();
                self.0=Some(std::thread::spawn(move||{crate::lang::set(selected);job.save()}));
            }
        }
    }
    pub fn finish(&mut self) {
        if let Some(job)=self.0.take(){let _=job.join();}
    }
}

pub fn rate(front:bool,battery:bool,busy:bool,lively:bool,economy:bool)->u32{
    if !front{if battery||economy{3}else{5}}
    else if battery||economy||busy||!lively{30}else{60}
}
pub fn deadline(old:Instant,now:Instant,fps:u32)->Instant{
    let span=Duration::from_secs_f64(1.0/fps as f64);
    if old+span<=now || old>now+span {now+span}else{old+span}
}
/// Lowers the internal resolution when a computer cannot keep up, and tries again later.
#[derive(Default)]
pub struct Governor{time:f32,frames:u32,bad:u32,good:f32,pub level:usize,floor:f32}
impl Governor{
    /// `dt` is the time between two frames that were meant to be 1/60 s apart.
    pub fn watch(&mut self,dt:f32)->usize{
        self.time+=dt;self.frames+=1;
        if self.time>=1.5{
            let mean=self.time/self.frames as f32;
            if mean>1./44.{self.bad+=1;self.good=0.}else{self.bad=0;if mean<1./55.{self.good+=self.time}}
            (self.time,self.frames)=(0.,0);
            if self.bad>=2&&self.level<2{self.level+=1;self.bad=0;self.floor+=30.;}
            else if self.good>30.+self.floor&&self.level>0{self.level-=1;self.good=0.;}
        }
        self.level
    }
    pub fn pause(&mut self){(self.time,self.frames)=(0.,0)}
}

/// ASCII letters plus the original virtual codes for navigation keys.
pub fn key(app:&mut App,key:u8){
    use Action::*;
    if let Some(focus)=app.demo_picker {
        // The entire hovered card is highlighted, including its Play button.
        // Once the keyboard moves focus, FocusDemo clears the old pointer.
        let kind=match app.hit(app.mouse) {PlayDemo(kind)=>kind, _=>focus};
        let act=match key{
            27|b'B'=>Cancel,
            37|38=>FocusDemo(kind.shifted(-1)),
            39|40=>FocusDemo(kind.shifted(1)),
            13|32=>PlayDemo(kind),
            b'1'..=b'3'=>PlayDemo(crate::live::Scenario::ALL[(key-b'1')as usize]),
            _=>return,
        };
        app.action(act);return
    }
    if key==112{app.action(Guide);return}
    if key==27{app.action(Cancel);return}
    if let Some(page)=app.guide{
        use crate::app::GuidePage::{Colors,Tools,Controls};
        match key{
            37=>app.action(GuideTab(if page==Controls{Tools}else{Colors})),
            39=>app.action(GuideTab(if page==Colors{Tools}else{Controls})),
            13=>app.action(Cancel),
            _=>{}
        }
        return
    }
    if app.insights.is_some() {
        use crate::app::insights::Command;
        let act=match key{
            13=>Dive,38=>Insight(Command::Step(-1)),40=>Insight(Command::Step(1)),
            37|33=>Insight(Command::Page(-1)),39|34=>Insight(Command::Page(1)),
            122=>Full,
            _ if app.search_active()=>return,
            b'U'=>Duplicates,b'Y'=>Forecast,191|b'K'=>Search,b'0'=>Reset,
            _=>return
        };
        app.action(act);return
    }
    if key==b'P'&&matches!(app.dialog,Dialog::Settings|Dialog::Languages|Dialog::Schedule){app.action(Cancel);return}
    if key==b'Z'&&app.dialog==Dialog::Review{app.action(Vault);return}
    if matches!(app.dialog,Dialog::Review|Dialog::Vault)&&matches!(key,33|34|37|39){
        let next=matches!(key,34|39);
        let page=app.vault.path_page.saturating_add_signed(if next{1}else{-1});
        let path=VaultCmd(crate::shell::vault::Command::Path(page));
        if app.zones.iter().any(|z|z.4==path){app.action(path)}
        else if app.dialog==Dialog::Vault && app.vault.selected.is_none()&&app.vault.prompt.is_none(){
            app.action(VaultCmd(crate::shell::vault::Command::Page(if next{1}else{-1})));
        }
        return
    }
    if matches!((key,app.dialog),(b'M',Dialog::Space)|(b'J',Dialog::Alerts)|(b'X',Dialog::Reports)|(b'Z',Dialog::Vault)){app.action(Cancel);return}
    if app.dialog==Dialog::Alerts && matches!(key,33|34|37|39){
        app.action(AlertPage(if matches!(key,33|37){-1}else{1}));return
    }
    if key==13 && app.dialog==Dialog::Dates {
        if app.dates.as_ref().is_some_and(|p|p.ready()){app.action(Dates(crate::dates::Command::Compare));}
        return
    }
    if app.dialog!=Dialog::None||app.busy(){return}
    // Flight and HUD shortcuts bypass App::action's read-only whitelist.
    if app.archive.is_some() && matches!(key,b'G'|b'H') {return}
    if app.welcome && matches!(key,37|b'H') {app.wake();}
    let page=app.rows();
    let act=match key{
        b'U'=>Duplicates,b'Y'=>Forecast,191|b'K'=>Search,
        b'V'=>Live,b'B'=>Replay,b'T'=>Analyze,
        b'M'=>SpaceReport,b'J'=>Alerts,b'I'=>Archive,b'X'=>Reports,b'Z'=>Vault,
        113=>Demo,b'P'=>Settings,b'S'=>Clip,b'O'=>Folder,b'D'=>Disks,b'R'|116=>Refresh,b'F'|122=>Full,
        8=>Parent,13=>Dive,b'L'=>Info,b'C'=>Caches,b'Q'=>Cart,b'E'=>Reveal,
        32=>Preview,b'A'=>Toggle,b'N'=>Light(app.phase.next()),b'2'=>Overhead,b'0'=>Reset,
        187|107=>More,189|109=>Less,
        38=>Choose(app.selected.saturating_sub(1)),
        40=>Choose(app.selected+1),
        33=>Choose(app.selected.saturating_sub(page)),
        34=>Choose((app.selected+page).min(app.ids.len().saturating_sub(1))),
        36=>Choose(0),35=>Choose(app.ids.len().saturating_sub(1)),
        37=>{app.cam.angle-=0.36;Nothing}
        39=>Rotate,
        b'G'=>{app.flight();return}
        b'H'=>{app.hide=!app.hide;Nothing}
        _=>Nothing
    };
    if act!=Nothing{app.hide=false}
    app.action(act)
}

#[derive(Clone,Copy)]
pub struct Drag {
    pub right: bool,
    pub moved: bool,
    origin: Pt,
    previous: Pt,
    marker: Option<bool>,
    // Identity only. Never transfer a pointer gesture across modal views.
    source: Option<(*const crate::scan::Node,crate::scan::Id)>,
}

impl Drag {
    pub fn begin(app:&mut App, origin:Pt, right:bool) -> Self {
        let marker=match app.hit(origin) {
            Action::Range(crate::live::analysis::Command::Marker(end,_))=>Some(end),
            _=>None,
        };
        app.mouse=origin;
        app.stirred=app.time;
        let source=(app.dialog==Dialog::None && !app.busy() && app.guide.is_none() && app.demo_picker.is_none())
            .then(||(app.tree().nodes.as_ptr(),app.folder));
        Self {right,moved:false,origin,previous:origin,marker,source}
    }

    pub fn update(&mut self,app:&mut App,p:Pt,foot:f32) {
        let orig=self.origin;
        if !self.moved && (p.0-orig.0).abs()+(p.1-orig.1).abs()<=6. {return}
        self.moved=true;
        if self.source!=Some((app.tree().nodes.as_ptr(),app.folder)) || app.busy() || app.dialog!=Dialog::None {return}
        if let Some(end)=self.marker.filter(|_|!self.right) {
            // Keep the handle chosen at mouse-down even after crossing the midpoint.
            if let Some(z)=app.zones.iter().find(|z|z.4==Action::RangeTrack) {
                let f=((p.0-z.0)/z.2).clamp(0.,1.);
                app.action(Action::Range(crate::live::analysis::Command::Marker(end,(f*10000.).round() as u16)));
            }
        }else if !self.right && matches!(app.hit(orig),Action::LiveSeek(_)) {
            if let Some(z)=app.zones.iter().find(|z|matches!(z.4,Action::LiveSeek(_))){
                let q=((p.0-z.0)/z.2).clamp(0.,1.);
                app.action(Action::LiveSeek((q*10000.).round() as u16));
            }
        }else if app.insights.is_some(){
            if orig.0>crate::app::insights::WIDTH && orig.1>86. && orig.1<foot{
                app.drag(self.previous,p,self.right);
            }
        }else if orig.1>foot&&!self.right{
            if let act@(Action::History(_)|Action::Today)=app.hit(p){app.action(act)}
        }else if orig.1>80.&&orig.1<foot&&orig.0<app.clear()&&
            (app.monitor.is_none() || orig.0>crate::live::PANEL){app.drag(self.previous,p,self.right)}
        self.previous=p;
    }
}

// The first click opens the sidebar and moves the camera. The same pixel can
// now belong to a different folder, so keep the selected entry across paints.
#[derive(PartialEq)]
pub struct ClickTarget {
    tree: *const crate::scan::Node, // allocation identity only, never dereferenced
    folder: crate::scan::Id,
    tab: crate::app::Tab,
    index: usize,
    id: crate::scan::Id,
    view: (f32,f32),
    built: f32,
}
impl ClickTarget {
    fn current(app:&App) -> Option<Self> {
        if app.demo_picker.is_some() || app.guide.is_some() || app.busy() || app.pending_refresh || app.dialog!=Dialog::None ||
            app.monitor.is_some() || app.insights.is_some() || app.past.is_some() || !app.side { return None }
        Some(Self {
            tree:app.tree().nodes.as_ptr(), folder:app.folder, tab:app.tab,
            index:app.selected, id:*app.ids.get(app.selected)?, view:app.view, built:app.built,
        })
    }

    pub fn click(app:&mut App,p:(f32,f32)) -> Option<Self> {
        let hit=app.hit(p);
        app.action(hit);
        if hit==Action::Choose(app.selected) { Self::current(app) } else { None }
    }

    pub fn open(self,app:&mut App) {
        if Self::current(app)==Some(self) { app.action(Action::Dive); }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::draw::Art;
    #[test]
    fn picker_enter_space_and_arrows_use_the_highlighted_card(){
        use crate::live::Scenario;
        for (next,want) in [(13,Scenario::Zip),(32,Scenario::Zip),(39,Scenario::Npm)] {
            let mut app=App::new();
            let mut art=Art::default();
            app.action(Action::Demos);
            assert_eq!(app.demo_picker,Some(Scenario::Game));
            art.begin(Art::fit(1280,720));
            app.paint(&mut art);
            let card=app.zones.iter().find(|z|z.4==Action::PlayDemo(Scenario::Zip) && z.3>300.).unwrap();
            app.mouse=(card.0+card.2/2.,card.1+card.3/2.);
            key(&mut app,next);
            if next==39 {
                assert_eq!(app.demo_picker,Some(want));
                art.begin(Art::fit(1280,720));
                app.paint(&mut art);
                key(&mut app,13);
            }
            assert_eq!(app.monitor.as_ref().unwrap().recording().scenario,Some(want));
        }
    }
    #[test]
    fn double_click_follows_first_building_after_sidebar_opens() {
        let previous=crate::lang::selected();
        crate::lang::set(1);
        let mut app=App::new();
        app.action(Action::Demo);
        app.action(Action::Reset);
        for _ in 0..240 {app.advance(1./60.);}
        assert!(!app.side);
        let mut art=Art::default();
        let dims=Art::fit(1920,1080);
        art.begin(dims);
        app.paint(&mut art);
        let p=(1246.,297.);
        app.mouse=p;
        let first=ClickTarget::click(&mut app,p).unwrap();
        assert_eq!(app.tree().at(app.id()).title(),"Archive");
        for _ in 0..6 {
            app.advance(1./60.);
            art.begin(dims);
            app.paint(&mut art);
        }
        let Action::Choose(i)=app.hit(p) else {panic!("expected a sidebar row")};
        assert_eq!(app.tree().at(app.ids[i]).title(),"Photos");
        first.open(&mut app);
        assert_eq!(app.tree().at(app.folder).title(),"Archive");
        crate::lang::set(previous);
    }

    #[test]
    fn double_click_expires_after_selection_or_tree_changes() {
        let mut app=App::new();
        app.action(Action::Choose(1));
        let first=ClickTarget::current(&app).unwrap();
        app.action(Action::Choose(2));
        first.open(&mut app);
        assert_eq!(app.folder,0);
        let first=ClickTarget::current(&app).unwrap();
        app.action(Action::Demo);
        app.action(Action::Choose(2));
        first.open(&mut app);
        assert_eq!(app.folder,0);
    }
    fn run(g:&mut Governor,fps:f32,seconds:f32)->usize{for _ in 0..(fps*seconds)as u32{g.watch(1./fps);}g.level}
    #[test]fn quality_follows_the_frame_rate(){
        let mut g=Governor::default();
        assert_eq!(run(&mut g,60.,20.),0);
        assert_eq!(run(&mut g,30.,1.6),0,"one slow moment is forgiven");
        assert_eq!(run(&mut g,60.,5.),0);
        assert_eq!(run(&mut g,30.,4.),1);assert_eq!(run(&mut g,25.,20.),2);
        assert_eq!(run(&mut g,60.,40.),2,"does not bounce back at once");
        assert!(run(&mut g,60.,200.)<2);
    }
}
#[cfg(test)]
mod budget_tests{
    use super::*;
    #[test]fn foreground_background_and_battery_pacing(){
        assert_eq!(rate(true,false,false,true,false),60);
        assert_eq!(rate(true,false,false,false,false),30);
        assert_eq!(rate(true,true,false,true,false),30);
        assert_eq!(rate(true,false,false,true,true),30);
        assert_eq!(rate(false,false,false,true,false),5);
        assert_eq!(rate(false,true,false,true,false),3);
        assert_eq!(rate(true,false,true,true,false),30);
        let begin=Instant::now();
        for fps in [3,5,30,60] {
            let mut due=begin;
            for _ in 0..fps{due=deadline(due,due,fps);}
            assert!((due.duration_since(begin).as_secs_f64()-1.).abs()<0.00001);
        }
    }
}
