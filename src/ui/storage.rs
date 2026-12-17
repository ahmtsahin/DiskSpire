//! Two read-only reports in the explorer. The allocation report always refers
//! to the original scan root, even after navigating into a child folder.
use super::*;
use crate::schedule::alerts::Log;

const BLUE: u32 = 0x7bbaff;
const LILAC: u32 = 0xc6a0fa;

impl Paint<'_> {
    pub(super) fn report_frame(&mut self, title: &str, sample: bool) -> (f32,f32) {
        let x=((self.a.w-1120.)*0.5).round();
        let y=((self.a.h-706.)*0.5).round();
        self.pane(x,y,1120.,706.,24.,0.975);
        self.a.glow(x+58.,y+53.,51.,51.,MINT,0.12);
        self.cube(x+57.,y+52.,17.,MINT);
        self.bounded(x+90.,y+63.,33.,WHITE,title,626.);
        if sample {
            self.a.round(x+734.,y+31.,194.,42.,10.,GOLD,0.10);
            let label=fit(self.a,tr!(Data),183.,17.);
            self.cn(x+831.,y+58.,17.,GOLD,&label);
        }
        self.key_button(x+944.,y+30.,136.,45.,Cancel,tr!(Back),"Esc",WHITE,false);
        (x+40.,y)
    }

    pub(super) fn space_report(&mut self) {
        let tree=&self.s.live;
        let space=tree.space;
        let (x,y)=self.report_frame(tr!(SpaceTitle),tree.sample);
        let (total,free)=self.s.cap;
        let gap=space.difference((total,free));
        let used=total.saturating_sub(free);
        let path=tail(self.a,&tree.root.to_string_lossy(),760.,18.);
        let location=format!("{}   ·   {path}",tr!(SpaceFolder));
        // The extra index measurement is a logical total, not a component of
        // the allocation chart or a difference to add to the visible scan.
        if let Some(total)=tree.admin_bytes {
            self.bounded(x,y+105.,18.,MUTE,&location,295.);
            let note=msg!(MftCoverage,size(total));
            let sz=17.5f32.min(718./self.a.width(&note,1.).max(1.));
            self.end(x+1040.,y+105.,sz,GOLD,&note);
        }else{
            self.bounded(x,y+105.,18.,MUTE,&location,1040.);
        }
        let over=gap.is_some_and(|v|v<0);
        let name=if over {tr!(SpaceOver)}else if space.full_volume{tr!(SpaceRest)}else{tr!(SpaceOutside)};
        let unmeasured=||tr!(NoReading).to_owned();
        let disk=gap.map_or_else(unmeasured,|_|size(used));
        let allocated=if space.unavailable>0 && space.unavailable>=tree.at(0).files as u64 {
            unmeasured()
        }else{size(space.allocated)};
        let rest=gap.map_or_else(unmeasured,|v|size(v.unsigned_abs().min(u64::MAX as u128) as u64));
        for (i,(caption,value,color)) in [
            (tr!(SpaceDrive),disk,WHITE),(tr!(SpaceAllocated),allocated,MINT),(name,rest,GOLD)
        ].into_iter().enumerate(){
            let l=x+i as f32*352.;
            self.a.round(l,y+131.,336.,103.,13.,color,0.063);
            self.bounded(l+19.,y+163.,18.,MUTE,caption,299.);
            self.bounded(l+18.,y+213.,38.,color,&value,299.);
        }
        let line_y=y+260.;
        self.a.round(x,line_y,1040.,14.,7.,LINE,0.65);
        if gap.is_some(){
            // The denominator includes free space and never clips a measured
            // excess into a negative or overflowing rectangle.
            let parts=[(space.allocated,MINT),(space.reserved,LILAC),
                (gap.unwrap_or_default().max(0) as u64,GOLD),(free,BLUE)];
            let sum=parts.iter().map(|(v,_)|*v as f64).sum::<f64>().max(1.);
            let mut l=x;
            for (v,c) in parts {
                let w=(1040.*v as f64/sum) as f32;
                if w>0.5 {self.a.round(l,line_y,w,14.,7f32.min(w*0.5),c,0.96);}
                l+=w;
            }
        }
        self.bounded(x,y+306.,18.,WHITE,tr!(SpaceClusters),360.);
        if space.reserved>0 {
            self.bounded(x+373.,y+306.,17.,LILAC,&format!("{}   {}",tr!(SpaceReserved),size(space.reserved)),367.);
        }
        if gap.is_some(){self.end(x+1040.,y+306.,17.,BLUE,&msg!(Free,size(free)));}
        self.a.rect(x,y+328.,1040.,1.,LINE,0.85);
        let rows=[
            (tr!(SpacePaths).to_owned(),size(space.paths),WHITE),
            (format!("{}  ({})",tr!(SpaceLinks),num(space.aliases)),format!("− {}",size(space.repeated)),BLUE),
            (tr!(SpaceUnique).to_owned(),size(space.unique()),MINT),
            (tr!(SpaceSavings).to_owned(),format!("− {}",size(space.savings)),BLUE),
            (tr!(SpaceSlack).to_owned(),format!("+ {}",size(space.slack)),WHITE),
            (tr!(SpaceUnknown).to_owned(),format!("− {}",size(space.unknown)),if space.unavailable>0{GOLD}else{MUTE}),
        ];
        for (i,(label,value,c)) in rows.into_iter().enumerate(){
            let at=y+368.+i as f32*40.;
            self.bounded(x,at,18.5,if i==2{MINT}else{MUTE},&label,395.);
            self.end(x+550.,at,19.,c,&value);
        }
        self.a.rect(x+579.,y+352.,1.,226.,LINE,0.8);
        let l=x+611.;
        self.bounded(l,y+370.,23.,WHITE,tr!(SpaceIntro),429.);
        let note=if gap.is_none(){tr!(SpaceMissing)}else if space.full_volume||over{tr!(SpaceWhole)}else{tr!(SpaceNote)};
        self.prose(l,y+384.,429.,92.,18.,MUTE,note);
        let missing=space.unavailable;
        let skipped=tree.at(0).skipped;
        let failed=space.drive_errors;
        // The third row is there only when it matters.
        let step=if failed>0{32.}else{40.};
        let mut line=y+if failed>0{506.}else{514.};
        self.bounded(l,line,18.,if missing>0{GOLD}else{MUTE},&msg!(SpaceUnverified,num(missing)),429.);
        line+=step;
        self.bounded(l,line,18.,if skipped>0{GOLD}else{MUTE},&msg!(SpaceSkipped,num(skipped as u64)),429.);
        if failed>0{self.bounded(l,line+step,18.,LOSS,&msg!(DriveErrors,num(failed.into())),429.);}
        self.a.rect(x,y+600.,1040.,1.,LINE,0.85);
        self.bounded(x,y+641.,18.,GOLD,tr!(SpaceEstimate),602.);
        self.bounded(x,y+670.,17.,MUTE,tr!(HardWarning),602.);
        self.button(x+627.,y+628.,125.,49.,Disks,tr!(Disks),WHITE,false);
        self.button(x+764.,y+628.,276.,49.,SystemSpace,tr!(SystemSpaceTitle),MINT,true);
    }

    pub(super) fn system_report(&mut self){
        use crate::space::{Reading,Status};
        let panel=&self.s.system_space;
        let t=&self.s.live;
        let d=&panel.details;
        let (x,y)=self.report_frame(tr!(SystemSpaceTitle),t.sample);
        let path=tail(self.a,&t.root.to_string_lossy(),760.,18.);
        self.bounded(x,y+104.,18.,MUTE,&format!("{}   ·   {path}",tr!(SpaceFolder)),1040.);
        let starting=panel.pending()&&panel.status==Status::Normal;
        let retrying=panel.status==Status::Waiting;
        let show_retry=panel.can_retry()&&!t.sample;
        let status_area=show_retry || panel.status!=Status::Normal;
        let mut rows=Vec::new();
        let cap=self.s.cap.0;
        let bytes=|n:Reading|(n.map(size),n.ok());
        let count=|n:Reading|(n.map(num),None);
        rows.push((tr!(SystemTrash),bytes(d.trash)));
        rows.push((tr!(SpaceReserved),bytes(d.reserve)));
        if cfg!(windows) {
            rows.push((tr!(SystemFiles),bytes(d.system)));
            rows.push((tr!(SystemShadows),bytes(d.snapshots)));
            rows.push((tr!(SystemRestore),count(d.restore_points)));
        }
        if cfg!(target_os="macos") {rows.push((tr!(SystemShared),bytes(d.shared)));}
        if !cfg!(target_os="linux") {rows.push((tr!(SystemSnapshots),count(d.snapshot_count)));}
        if cfg!(target_os="linux") {rows.push((tr!(SystemHeld),bytes(d.held)));}
        if !cfg!(target_os="linux") {
            let (n,b)=if t.sample{(18,6_400_000_000)}else{(t.space.offline_files,t.space.offline)};
            rows.push((tr!(SystemOffline),(Ok(format!("{}   ·   {}",num(n),size(b))),None)));
        }
        let h=((if status_area{363.}else{436.})/rows.len() as f32).min(78.);
        self.a.rect(x,y+125.,1040.,1.,LINE,0.8);
        for (i,(label,(value,amount))) in rows.into_iter().enumerate(){
            let at=y+141.+i as f32*h;
            if i%2==0{self.a.round(x,at,1040.,h-3.,9.,INK,0.68);}
            self.bounded(x+19.,at+h*0.5+5.,19.,WHITE,label,479.);
            let value=match value{
                Ok(text)=>text,
                Err(reason)=>{
                    let text=if starting{"…".to_owned()}else{reason.label()};
                    let size=18f32.min(482./self.a.width(&text,1.).max(1.));
                    let color=if starting||reason==crate::space::Issue::SystemOnly{FAINT}else{GOLD};
                    self.end(x+1019.,at+h*0.5+5.,size,color,&text);
                    continue
                }
            };
            let c=if amount.is_some(){MINT}else{BLUE};
            if let Some(b)=amount.filter(|_|cap>0){
                self.a.round(x+516.,at+h*0.5-6.,293.,9.,4.,LINE,0.75);
                let width=293.*(b as f64/cap as f64).min(1.) as f32;
                if width>0.{self.a.round(x+516.,at+h*0.5-6.,width.max(4.),9.,2.,MINT,1.);}
            }
            let label=fit(self.a,&value,197.,19.);
            self.end(x+1019.,at+h*0.5+5.,19.,c,&label);
        }
        if status_area{
            self.a.round(x,y+514.,1040.,99.,13.,INK,0.88);
            let (title,color)=match panel.status{
                Status::Normal=>(tr!(SpaceOneShot).to_owned(),WHITE),
                Status::Waiting=>(tr!(SpaceWaiting).to_owned(),MINT),
                Status::Canceled=>(tr!(SpaceCanceled).to_owned(),GOLD),
                Status::Done=>(tr!(SpaceGranted).to_owned(),MINT),
                Status::Partial=>(tr!(SpaceIncomplete).to_owned(),GOLD),
                Status::Failed(e)=>(format!("{}  ·  {}",e.label(),tr!(SpaceAdminError)),GOLD),
            };
            let span=if show_retry||retrying{585.}else{996.};
            self.prose(x+18.,y+519.,span,43.,18.,color,&title);
            let hint=format!("Windows PowerShell   ·   {}",tr!(SpaceAdminHint));
            self.prose(x+18.,y+561.,span,46.,16.,MUTE,&hint);
            if show_retry||retrying{
                self.button(x+626.,y+538.,396.,51.,if retrying{Nothing}else{RetrySystemSpace},
                    tr!(SpaceAdmin),MINT,true);
            }
            self.prose(x,y+624.,1040.,64.,17.,MUTE,tr!(SystemOverlap));
        }else{
            self.a.rect(x,y+591.,1040.,1.,LINE,0.8);
            self.prose(x,y+603.,1040.,84.,18.,GOLD,tr!(SystemOverlap));
        }
    }

    pub(super) fn growth_alerts(&mut self) {
        let log=&self.s.alerts;
        let (x,y)=self.report_frame(tr!(AlertsTitle),log.sample);
        let tone=if log.error||log.sample{GOLD}else if log.enabled{MINT}else{MUTE};
        let state=if log.error{tr!(AlertUnavailable).to_owned()}else if log.enabled{
            format!("{}   ·   {}   +{}",if log.sample{tr!(DemoSim)}else{tr!(ScheduleEnabled)},tr!(AlertThreshold),size(log.threshold))
        }else{tr!(AlertDisabled).to_owned()};
        self.a.disc(x+5.,y+111.,5.,tone,1.);
        self.bounded(x+21.,y+118.,20.,tone,&state,1017.);
        let root=&self.s.live;
        let note=if !log.sample&&!root.sample&&root.at(0).skipped>0{
            format!("{}   ·   {}",msg!(SpaceSkipped,num(root.at(0).skipped as u64)),tr!(ReportSkipped))
        }else{tr!(AlertNote).to_owned()};
        self.bounded(x,y+154.,17.5,MUTE,&note,1040.);
        self.a.rect(x,y+178.,1040.,1.,LINE,0.8);
        self.bounded(x,y+211.,19.,WHITE,tr!(AlertLog),377.);
        self.bounded(x+410.,y+211.,17.,MUTE,tr!(AlertDelta),391.);
        if log.unread()>0{self.end(x+1040.,y+211.,17.,GOLD,&msg!(AlertNew,log.unread()));}
        let pages=log.events.len().div_ceil(Log::PAGE);
        let first=log.page*Log::PAGE;
        if log.events.is_empty(){
            self.a.round(x,y+234.,1040.,300.,18.,INK,0.69);
            self.cube(x+520.,y+315.,22.,MINT);
            self.cn(x+520.,y+382.,26.,WHITE,tr!(AlertNone));
            self.cn(x+520.,y+426.,19.,MUTE,tr!(AlertHint));
            self.button(x+417.,y+457.,206.,44.,AlertDemo,tr!(Demo),MINT,false);
        }
        for (i,e) in log.events.iter().enumerate().skip(first).take(Log::PAGE){
            let t=y+227.+(i-first)as f32*69.;
            self.a.round(x,t,1040.,62.,11.,if e.read{INK}else{0x18443f},0.74);
            self.a.disc(x+20.,t+30.,5.,if e.read{FAINT}else{GOLD},1.);
            let root=tail(self.a,&e.root.to_string_lossy(),342.,19.);
            self.text(x+38.,t+25.,19.,WHITE,&root);
            self.text(x+38.,t+48.,15.5,MUTE,&history::full_stamp(e.time));
            let growth=format!("{}   →   {}",size(e.before),size(e.after));
            self.bounded(x+410.,t+38.,19.,MUTE,&growth,222.);
            self.bounded(x+659.,t+40.,25.,MINT,&format!("+{}",size(e.delta())),159.);
            if log.sample {
                let scale=e.after.max(1) as f32;
                self.a.round(x+846.,t+25.,168.,11.,5.,MINT,0.93);
                self.a.round(x+846.,t+25.,168.*(e.before as f32/scale),11.,5.,LINE,1.);
            }else{
                self.button(x+838.,t+10.,188.,42.,AlertReview(i),tr!(ScheduleHistory),WHITE,false);
            }
        }
        if pages>1{
            self.button(x,y+577.,139.,38.,if log.page>0{AlertPage(-1)}else{Nothing},tr!(SchedulePrev),WHITE,false);
            self.cn(x+198.,y+603.,17.,MUTE,&format!("{} / {pages}",log.page+1));
            self.button(x+257.,y+577.,139.,38.,if log.page+1<pages{AlertPage(1)}else{Nothing},tr!(ScheduleNext),WHITE,false);
        }
        self.a.rect(x,y+624.,1040.,1.,LINE,0.85);
        if log.sample{
            self.button(x,y+640.,204.,46.,AlertDemo,tr!(AlertOpen),WHITE,false);
        }else if !log.events.is_empty(){
            let confirm=self.s.clearing_alerts;
            self.button(x,y+640.,219.,46.,if confirm{Cancel}else if log.unread()>0{AlertRead}else{Nothing},
                if confirm{tr!(ScheduleCancel)}else{tr!(AlertRead)},WHITE,false);
            let clear=format!("{}{}",tr!(AlertClear),if confirm{" ?"}else{""});
            self.button(x+231.,y+640.,234.,46.,AlertClear,&clear,GOLD,confirm);
        }
        if !self.s.live.sample && !log.sample{
            self.button(x+477.,y+640.,274.,46.,AlertTrack,tr!(AlertTrack),MINT,false);
        }
        self.button(x+763.,y+640.,277.,46.,Scheduling,
            if log.enabled&&!log.sample{tr!(AlertManage)}else{tr!(AlertSettings)},MINT,true);
    }
}
