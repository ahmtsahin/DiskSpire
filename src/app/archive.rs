//! Keep the real scan and cleanup cart intact while navigating virtual paths.
use super::*;

struct Back {
    folder:Id,tab:Tab,selected:usize,scroll:usize,side:bool,
    cam:Camera,target:Pt,zoom:f32,over:bool,dragged:bool,flat:f32,homing:bool,shown:f64,
}
pub struct Session {
    pub tree:Option<Tree>,
    pub progress:Arc<Progress>,
    pending:Option<Receiver<Result<Tree,String>>>,
    back:Back,
}
impl Drop for Session{
    fn drop(&mut self){self.progress.cancel.store(true,Ordering::Relaxed);}
}

impl App {
    pub fn can_open_archive(&self,id:Id)->bool {
        self.archive.is_none() && self.past.is_none() && !self.live.sample &&
            !self.live.historical && self.live.nodes.get(id as usize).is_some_and(|n|
                !n.dir() && !n.alias() && crate::archive::supported(std::path::Path::new(&n.name)))
    }

    /// The renderer can wait synchronously for a --still. The desktop never
    /// blocks while parsing directories or streaming compressed TAR headers.
    pub fn open_archive(&mut self,id:Id,wait:bool)->Result<(),String>{
        if !self.can_open_archive(id) || self.busy() || self.pending_refresh || self.monitor.is_some()
            || self.insights.is_some() || self.guide.is_some() || self.demo_picker.is_some()
            || self.dialog!=Dialog::None {return Err(tr!(ArchiveChoose).into())}
        let mut session=Session{
            tree:None,pending:None,progress:Arc::default(),
            back:Back{folder:self.folder,tab:self.tab,selected:self.selected,scroll:self.scroll,
                side:self.side,cam:self.cam,target:self.target,zoom:self.zoom,over:self.over,dragged:self.dragged,
                flat:self.flat,homing:self.homing,shown:self.shown}
        };
        if wait{
            session.tree=Some(crate::archive::read(&self.live,id,&session.progress)?);
        }else{
            let progress=session.progress.clone();
            let tree=self.live.clone();
            let language=crate::lang::current();
            let (send,recv)=mpsc::channel();
            std::thread::Builder::new().name("archive-index".into()).spawn(move||{
                crate::lang::set(language);
                let _=send.send(crate::archive::read(&tree,id,&progress));
            }).map_err(|_|tr!(ArchiveFailed))?;
            session.pending=Some(recv);
        }
        self.wake();self.stop();self.hide=false;self.zones.clear();self.hover=None;
        self.archive=Some(session);
        if wait{self.enter_archive()}
        Ok(())
    }

    fn enter_archive(&mut self){
        self.folder=0;self.side=true;self.tab=Tab::Files;
        self.over=false;self.homing=false;self.zoom=HOME_ZOOM;
        if !self.calm{self.cam.zoom=HOME_ZOOM*0.68;}
        self.rebuild();
        self.zones.clear();
    }

    pub(super) fn poll_archive(&mut self){
        let Some(view)=&mut self.archive else{return};
        let Some(rx)=&view.pending else{return};
        match rx.try_recv(){
            Err(mpsc::TryRecvError::Empty)=>return,
            Ok(Ok(tree))=>{
                view.tree=Some(tree);
                view.pending=None;
                self.enter_archive();
            }
            result=>{
                self.archive=None;
                self.zones.clear();
                self.say(if let Ok(Err(e))=result{e}else{tr!(ArchiveFailed).into()});
            }
        }
    }

    fn leave_archive(&mut self){
        let Some(view)=self.archive.take() else{return};
        self.zones.clear();
        if view.tree.is_none(){return}
        let b=&view.back;
        self.folder=b.folder;self.tab=b.tab;
        self.rebuild();self.select(b.selected);
        self.side=b.side;self.scroll=b.scroll;self.cam=b.cam;
        self.target=b.target;self.zoom=b.zoom;self.over=b.over;self.dragged=b.dragged;
        self.flat=b.flat;self.homing=b.homing;self.shown=b.shown;
        self.built=self.time-3.;
    }

    /// Use a whitelist. No virtual path ever reaches a live watcher, history,
    /// duplicate scan, report, file manager, clip exporter or deletion request.
    pub(super) fn archive_action(&mut self,act:Action){
        use Action::*;
        self.wake();
        match act{
            Close=>self.quit=true,
            Cancel|Archive=>self.leave_archive(),
            _ if self.busy()=>{},
            Choose(i)=>self.select(i),
            Dive if self.id()!=0 && self.tree().at(self.id()).dir()=>{
                self.folder=self.id();self.rebuild();
            }
            Parent if self.folder==0=>self.leave_archive(),
            Parent=>self.archive_action(Jump(self.tree().at(self.folder).parent)),
            Jump(to) if self.tree().contains(to,self.folder)=>{
                let mut from=self.folder;
                while from!=to && self.tree().at(from).parent!=to{from=self.tree().at(from).parent}
                self.folder=to;self.rebuild();
                if let Some(i)=self.ids.iter().position(|&id|id==from){self.select(i)}
            }
            Full=>self.full=!self.full,
            Overhead=>{self.over=!self.over;self.dragged=false;}
            Less=>self.zoom=(self.zoom/1.17).max(6.),
            More=>self.zoom=(self.zoom*1.17).min(70.),
            Light(p)=>self.phase=p,
            Rotate=>self.cam.angle+=0.45,
            Reset=>{
                self.target=grid(self.selected%self.page_size());
                self.zoom=HOME_ZOOM;self.over=false;self.dragged=false;self.homing=true;
            }
            _=>{}
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{draw::Art,input::key};
    use std::{fs,io::Write};

    #[test]
    fn archive_help_owns_input_and_preserves_virtual_navigation(){
        let root=crate::tests::fixture("archive-guide");
        let path=root.join("study.zip");
        let mut zip=zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let options=zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("nested/report.txt",options).unwrap();
        zip.write_all(b"example").unwrap();
        drop(zip.finish().unwrap());
        let mut a=App::new();
        a.install(scan_with(&root,Default::default(),1).unwrap());
        a.open_archive(1,true).unwrap();
        key(&mut a,13);
        assert_eq!(a.tree().at(a.id()).title(),"report.txt");
        let position=(a.folder,a.id(),a.cam.angle,a.time);
        let mut art=Art::default();
        art.begin(Art::fit(960,600));a.paint(&mut art);
        assert!(a.zones.iter().any(|z|z.4==Action::Guide));
        key(&mut a,112);
        assert_eq!(a.guide,Some(GuidePage::Colors));
        key(&mut a,39);
        assert_eq!(a.guide,Some(GuidePage::Tools));
        art.begin(Art::fit(960,600));a.paint(&mut art);
        assert!(a.zones.iter().any(|z|z.4==Action::GuideTab(GuidePage::Tools)));
        assert!(!a.zones.iter().any(|z|z.4==Action::Parent));
        a.action(Action::Parent);
        a.advance(1.);
        key(&mut a,27);
        assert!(a.guide.is_none()&&a.archive.is_some());
        assert_eq!(position,(a.folder,a.id(),a.cam.angle,a.time));
        a.action(Action::Guide);key(&mut a,112);
        assert!(a.guide.is_none()&&a.archive.is_some());
        key(&mut a,8);assert_eq!(a.folder,0);
        key(&mut a,27);assert!(a.archive.is_none());
        assert_eq!(a.tree().at(a.id()).title(),"study.zip");
        assert_eq!(fs::read_dir(&root).unwrap().count(),1);
        fs::remove_dir_all(root).unwrap();
    }
}
