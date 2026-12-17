//! Catalog for one exact scan root. No disk scan is started by viewing history.
use crate::{app::App, camera::Camera, draw::Pt, history::{self, Snap}, live::Session};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub const PAGE: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Choose(usize, usize),
    Day(usize,usize),
    Page(usize, i32),
    Compare,
}
pub struct Day {
    pub first:usize,
    pub last:usize,
    pub label:String,
}

pub struct Entry {
    pub snap: Snap,
    pub total: u64,
    pub stamp: String,
    volume: Option<u64>,
}

struct Explorer {
    side: bool,
    cam: Camera,
    target: Pt,
    zoom: f32,
    over: bool,
    flat: f32,
    dragged: bool,
}

pub struct Picker {
    pub root: PathBuf,
    pub entries: Vec<Entry>,
    pub days: Vec<Day>,
    pub selected: [usize; 2],
    pub offset: [usize; 2],
    pub message: String,
    pub from_schedule: bool,
    pub alert:Option<crate::schedule::alerts::Event>,
    /// The history folder could not be read to its end.
    partial: bool,
    saved: Explorer,
    pending: Option<Receiver<(Vec<Entry>,bool)>>,
}

fn read_entries(base:&Path, root:&Path) -> (Vec<Entry>,bool) {
    let (snaps,complete)=history::all(base,root);
    let entries=snaps.into_iter().filter_map(|snap| {
        let (total,volume)=history::summary(&snap, root)?;
        let stamp=history::full_stamp(snap.time);
        Some(Entry { snap,total,stamp,volume:volume.map(|v|v.id) })
    }).collect();
    (entries,complete)
}

impl Picker {
    pub fn new(app:&App, root:PathBuf, from_schedule:bool) -> Self {
        Self {
            root,from_schedule, entries:vec![],days:vec![], selected:[0,0],offset:[0,0],
            message:String::new(), partial:false,pending:None,alert:None,
            saved:Explorer {
                side:app.side,cam:app.cam,target:app.target,zoom:app.zoom,
                over:app.over,flat:app.flat,dragged:app.dragged,
            },
        }
    }

    pub fn restore(&self, app:&mut App) {
        let v=&self.saved;
        app.side=v.side;
        app.cam=v.cam;
        app.target=v.target;
        app.zoom=v.zoom;
        app.over=v.over;
        app.flat=v.flat;
        app.dragged=v.dragged;
    }

    pub fn start(&mut self, base:PathBuf) {
        let path=self.root.clone();
        let (tx,rx)=mpsc::channel();
        let result=std::thread::Builder::new().name("diskspire-history".into()).spawn(move|| {
            let _=tx.send(read_entries(&base,&path));
        });
        if result.is_ok() {self.pending=Some(rx);}
        else {self.message=tr!(ReadHistory).into();}
    }
    pub fn load(&mut self,base:&Path) {
        self.fill(read_entries(base,&self.root));
    }
    fn fill(&mut self, (entries,complete):(Vec<Entry>,bool)) {
        self.entries=entries;
        self.partial=!complete;
        self.days.clear();
        for (i,e) in self.entries.iter().enumerate() {
            let date=e.stamp.split_whitespace().next().unwrap_or("");
            if let Some(day)=self.days.last_mut() {
                if self.entries[day.first].stamp.split_whitespace().next()==Some(date) {
                    day.last=i;
                    continue
                }
            }
            let local=history::stamp(e.snap.time);
            self.days.push(Day{first:i,last:i,label:local.split_whitespace().next().unwrap_or(date).into()});
        }
        let n=self.entries.len();
        self.selected=[0,n.saturating_sub(1)];
        self.offset=[n.saturating_sub(PAGE),0];
        if let Some(e)=&self.alert {
            let found=|id,bytes|self.entries.iter().position(|v|v.snap.id()==Some(id)&&v.total==bytes);
            match (found(e.snapshots[0],e.before),found(e.snapshots[1],e.after)) {
                (Some(a),Some(b)) if a<b=>{
                    self.selected=[a,b];
                    self.offset=self.selected.map(|i|(n-1-i).saturating_sub(PAGE/2).min(n.saturating_sub(PAGE)));
                }
                _=>{
                    self.selected=[0,0];
                    self.message=if self.partial{tr!(HistoryPartial)}else{tr!(AlertExpired)}.into();return
                }
            }
        }
        self.update_message();
    }
    pub fn poll(&mut self) {
        let Some(rx)=&self.pending else{return};
        match rx.try_recv() {
            Err(TryRecvError::Empty)=>return,
            Err(TryRecvError::Disconnected)=>self.message=tr!(ReadHistory).into(),
            Ok(entries)=>self.fill(entries),
        }
        self.pending=None;
    }
    pub fn loading(&self)->bool { self.pending.is_some() }
    // Unknown identities are legacy snapshots. They are still comparable;
    // only a positive mismatch is evidence that the volume changed.
    fn different_disks(&self)->bool {
        let [a,b]=self.selected.map(|i|self.entries.get(i).and_then(|e|e.volume));
        matches!((a,b),(Some(a),Some(b)) if a!=b)
    }
    fn update_message(&mut self){
        self.message=if self.different_disks() {tr!(CompareVolume).into()}
            else if self.partial {tr!(HistoryPartial).into()}
            else if self.entries.len()<2 {tr!(CompareNeed).into()}
            else {String::new()};
    }
    pub fn ready(&self)->bool {
        self.selected[0]<self.selected[1] && self.selected[1]<self.entries.len() && !self.different_disks()
    }
    pub fn column_ok(&self,side:usize,i:usize)->bool {
        match side {
            0=>i<self.selected[1],
            1=>i>self.selected[0] && i<self.entries.len(),
            _=>false,
        }
    }
    pub fn edit(&mut self, cmd:Command) {
        match cmd {
            Command::Choose(side,i) if self.column_ok(side,i)=>{
                self.selected[side]=i;
                self.update_message();
            }
            Command::Day(side,i) if side<2 && i<self.days.len()=>{
                let day=&self.days[i];
                let target=if side==0 {day.first}else{day.last};
                if self.column_ok(side,target) {
                    self.selected[side]=target;
                    self.offset[side]=(self.entries.len()-1-target).saturating_sub(PAGE/2)
                        .min(self.entries.len().saturating_sub(PAGE));
                    self.update_message();
                }
            }
            Command::Page(side,d) if side<2=>{
                self.offset[side]=self.offset[side].saturating_add_signed(d as isize)
                    .min(self.entries.len().saturating_sub(PAGE));
            }
            _=>{}
        }
    }
    pub fn pair(&self)->Option<Session> {
        if !self.ready(){return None}
        let read=|i:usize| {
            let entry=&self.entries[self.selected[i]];
            let (tree,complete,volume)=history::read_with_volume(&entry.snap,&self.root)?;
            // Revalidate against the picker even if a snapshot was replaced
            // between showing the catalog and pressing Compare.
            if entry.volume!=volume.map(|v|v.id) || entry.total!=tree.at(0).bytes {return None}
            Some((tree,complete))
        };
        Session::saved_pair(read(0)?,read(1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::{Action,Dialog},draw::Art,live::analysis::Command as Range,scan};
    use std::fs;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self {
            let dir=crate::tests::fixture("dates");
            fs::create_dir(dir.join("work")).unwrap();
            Self(dir)
        }
        fn folder(&self)->PathBuf {self.0.join("work")}
        fn base(&self)->PathBuf {self.0.join("local-history")}
        fn shot(&self) {
            let (summary,count)=scan::background::measure(&self.folder(),||false).unwrap();
            history::save_with_count(&self.base(),&summary,count).unwrap();
        }
        fn picker(&self,a:&App)->Picker {
            let mut p=Picker::new(a,self.folder(),false);
            p.load(&self.base());
            p
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {fs::remove_dir_all(&self.0).unwrap();}
    }

    #[test]
    fn alert_picks_the_exact_pair_and_never_substitutes_a_newer_scan(){
        let f=Fixture::new();
        for size in [1,2,8,10]{fs::write(f.folder().join("file"),vec![1;size]).unwrap();f.shot();}
        let snaps=history::list(&f.base(),&f.folder());
        let mut picker=Picker::new(&App::new(),f.folder(),false);
        picker.alert=Some(crate::schedule::alerts::Event{
            root:f.folder(),time:snaps[2].time,read:false,before:2,after:8,
            snapshots:[snaps[1].id().unwrap(),snaps[2].id().unwrap()],
        });
        picker.load(&f.base());
        assert_eq!(picker.selected,[1,2]);assert!(picker.ready());
        fs::remove_file(&snaps[1].file).unwrap();
        picker.load(&f.base());
        assert!(!picker.ready());assert_eq!(picker.message,tr!(AlertExpired));
    }
    #[test]
    fn an_incomplete_history_says_so_and_the_scans_found_stay_usable() {
        let f=Fixture::new();
        for size in [1,2]{fs::write(f.folder().join("file"),vec![1;size]).unwrap();f.shot();}
        let a=App::new();
        let mut p=f.picker(&a);
        assert!(p.ready() && p.message.is_empty());
        let (entries,complete)=read_entries(&f.base(),&f.folder());
        assert!(complete);
        p.fill((entries,false));
        assert!(p.ready() && p.pair().is_some());
        assert_eq!(p.message,tr!(HistoryPartial));
        // One scan on the list does not mean that there was only one.
        p.fill((read_entries(&f.base(),&f.folder()).0.into_iter().take(1).collect(),false));
        assert!(!p.ready());
        assert_eq!(p.message,tr!(HistoryPartial));
    }

    #[test]
    fn no_data_one_measurement_and_an_unchanged_folder() {
        let f=Fixture::new();
        let a=App::new();
        assert!(!f.picker(&a).ready());
        f.shot();
        assert!(!f.picker(&a).ready());
        f.shot();
        let p=f.picker(&a);
        assert!(p.ready());
        let session=p.pair().unwrap();
        let diff=session.analysis().unwrap();
        assert_eq!((diff.net,diff.files,diff.gains,diff.losses),(0,0,0,0));
        assert!(diff.rows().is_empty() && !diff.partial);
        assert!(session.view.tree.historical);
    }

    #[test]
    fn mixed_manual_and_scheduled_snapshots_allow_date_and_item_selection() {
        let f=Fixture::new();
        let data=f.folder();
        fs::write(data.join("a.bin"),[1;100]).unwrap();
        fs::write(data.join("b.bin"),[1;70]).unwrap();
        let full=scan::scan_with(&data,Default::default(),1).unwrap();
        history::save(&f.base(),&full).unwrap();
        let first=history::list(&f.base(),&data).remove(0);
        let older=first.file.with_file_name(format!("{}.dsc",scan::now()-3*scan::DAY));
        fs::rename(first.file,older).unwrap();
        fs::write(data.join("a.bin"),[2;250]).unwrap();
        fs::write(data.join("b.bin"),[2;10]).unwrap();
        fs::write(data.join("c.bin"),[3;12]).unwrap();
        f.shot();
        let mut a=App::new();
        a.install(full);
        a.action(Action::Toggle);
        let cart=a.cart.clone();
        let mut p=f.picker(&a);
        assert_eq!(p.days.len(),2);
        p.edit(Command::Choose(0,1));
        p.edit(Command::Choose(1,0));
        assert_eq!(p.selected,[0,1]);
        a.dates=Some(p);
        a.dialog=Dialog::Dates;
        a.action(Action::Dates(Command::Compare));
        assert_eq!(a.dialog,Dialog::None);
        let diff=a.monitor.as_ref().unwrap().analysis().unwrap();
        assert_eq!((diff.net,diff.files,diff.gains,diff.losses),(102,1,162,60));
        assert_eq!(diff.rows().len(),2);
        a.action(Action::Range(Range::Gains(false)));
        assert_eq!(a.monitor.as_ref().unwrap().analysis().unwrap().item().unwrap().name,"b.bin");
        a.action(Action::Range(Range::Side(false)));
        assert_eq!(a.monitor.as_ref().unwrap().view.tree.at(0).bytes,170);
        a.action(Action::Range(Range::Side(true)));
        assert_eq!(a.monitor.as_ref().unwrap().view.tree.at(0).bytes,272);
        for action in [Action::Toggle,Action::Review,Action::Confirm,Action::Clip,Action::Live] {a.action(action);}
        assert!(a.dialog==Dialog::None && a.cart==cart && a.movie.is_none());
        a.action(Action::Cancel);
        assert!(a.monitor.is_none() && a.dialog==Dialog::Dates);
        a.action(Action::Cancel);
        assert!(a.dates.is_none() && a.dialog==Dialog::None && a.side);
        assert_eq!(a.cart,cart);
        assert_eq!(history::list(&f.base(),&data).len(),2);
    }

    #[test]
    fn missing_top_n_item_is_never_treated_as_new_or_deleted() {
        let f=Fixture::new();
        let data=f.folder();
        let mut tree=scan::scan_with(&data,Default::default(),1).unwrap();
        for i in 0..=history::MAX {
            let mut n=tree.at(0).clone();
            n.name=format!("p{i:03}").into();
            n.bytes=100;
            n.start=0;
            n.end=0;
            n.attr=0;
            n.files=1;
            tree.nodes.push(n);
        }
        tree.nodes[0].end=tree.nodes.len() as u32;
        tree.nodes[0].bytes=51300;
        history::save(&f.base(),&tree).unwrap();
        tree.nodes[513].bytes=1500; // enters the top 512, previous size unknown
        tree.nodes[1].bytes=300;
        tree.nodes[0].bytes+=1600;
        history::save(&f.base(),&tree).unwrap();
        let session=f.picker(&App::new()).pair().unwrap();
        let a=session.analysis().unwrap();
        assert!(a.partial);
        assert_eq!((a.net,a.gains,a.losses),(1600,200,0));
        assert_eq!(a.rows().len(),1);
        assert_eq!(a.rows()[0].name,"p000");
    }

    #[test]
    fn incomplete_dates_cannot_conflate_similarly_named_downloads() {
        let f=Fixture::new();
        let path=f.folder().join("archive.part");
        fs::write(&path,b"abcd").unwrap();
        let (mut t,_)=scan::background::measure(&f.folder(),||false).unwrap();
        t.nodes[0].skipped=1;
        history::save(&f.base(),&t).unwrap();
        fs::rename(&path,f.folder().join("archive")).unwrap();
        fs::write(f.folder().join("archive"),b"abcdefghij").unwrap();
        f.shot();
        let s=f.picker(&App::new()).pair().unwrap();
        let a=s.analysis().unwrap();
        assert!(a.partial && a.rows().is_empty());
        assert_eq!(a.net,6);
    }

    #[test]
    fn date_picker_and_schedule_drafts_are_read_only_until_save() {
        use crate::schedule::Edit;
        let f=Fixture::new();
        let mut a=App::new();
        let mut art=Art::default();
        for _ in 0..9 {f.shot();}
        let mut picker=f.picker(&a);
        picker.edit(Command::Choose(0,2));
        picker.edit(Command::Choose(1,6));
        assert_eq!(picker.selected,[2,6]);
        picker.edit(Command::Page(1,99));
        assert_eq!(picker.offset[1],2);
        picker.from_schedule=true;
        let saved=crate::lang::selected();
        for (i,_) in crate::lang::CODES.iter().enumerate() {
            crate::lang::set(i);
            a.dialog=Dialog::Schedule;
            a.schedule=Default::default();
            a.action(Action::Schedule(Edit::Toggle));
            a.action(Action::Schedule(Edit::Custom));
            a.action(Action::Schedule(Edit::Adjust(15)));
            assert_eq!(a.schedule.draft.minutes,375);
            a.schedule.draft.folders=(0..8).map(|k|f.folder().join(k.to_string())).collect();
            a.schedule.message=tr!(ScheduleMissing).into();
            let mut draw=|a:&mut App,cmd:Action| {
                art.begin(Art::fit(960,600));
                a.paint(&mut art);
                for z in &a.zones {
                    assert!(z.0>=0. && z.1>=0. && z.0+z.2<=art.w+1. && z.1+z.3<=art.h+1.);
                }
                let z=a.zones.iter().find(|z|z.4==cmd).unwrap();
                assert_eq!(a.hit((z.0+z.2/2.,z.1+z.3/2.)),cmd);
            };
            draw(&mut a, Action::Schedule(Edit::Save));
            draw(&mut a, Action::Schedule(Edit::History(7)));
            a.dates=Some(picker);
            a.dialog=Dialog::Dates;
            draw(&mut a,Action::Dates(Command::Compare));
            a.action(Action::Dates(Command::Compare));
            draw(&mut a,Action::CompareDates);
            a.action(Action::CompareDates);
            picker=a.dates.take().unwrap();
            assert!(a.dialog==Dialog::Dates && a.monitor.is_none());
        }
        crate::lang::set(saved);
        assert_eq!(history::list(&f.base(),&f.folder()).len(),9);
    }
}
