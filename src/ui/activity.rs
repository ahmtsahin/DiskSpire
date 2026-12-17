//! Read-only HUD shared by the live feed and the frozen replay.
use super::*;
use crate::live::{duration_label, Session, PANEL as LEFT};

impl Paint<'_> {
    pub(super) fn activity(&mut self, session:&Session) {
        let w=self.a.w;
        let h=self.a.h;
        let recording=session.recording();
        let example=recording.scenario;
        let replay=session.replaying();
        let ready=recording.ready();
        let sample=session.view.sample.as_deref();
        let color=if replay {GOLD} else {MINT};

        self.zone(0.,0.,LEFT,h,Nothing);
        self.a.rect(0.,0.,LEFT,h,BG,0.96);
        self.a.rect(LEFT,0.,1.,h,LINE,0.9);
        self.a.glow(48.,46.,58.,54.,MINT,0.15);
        self.cube(48.,46.,20.,MINT);
        self.bounded(83.,57.,34.,WHITE,"DiskSpire",167.);
        let status=if session.error.is_some() && !replay {tr!(Failed)}
            else if let Some(kind)=example {kind.source()}
            else if replay {tr!(BuildReplay)}
            else if sample.is_some() {tr!(LiveRecord)} else {tr!(Scanning)};
        let mark=if session.error.is_some()&&!replay {GOLD}else{color};
        self.a.disc(267.,46.,5.,mark,1.);
        self.bounded(283.,53.,20.,mark,status,103.);
        self.guide_icon(395.,25.);
        self.a.rect(26.,91.,416.,1.,LINE,0.85);

        self.bounded(28.,134.,19.,MUTE,example.map_or(tr!(LiveFolder),|kind|kind.title()),if example.is_some(){290.}else{405.});
        let path=tail(self.a,&session.root.to_string_lossy(),405.,22.);
        self.text(28.,170.,22.,WHITE,&path);
        let total=sample.map_or(0,|s|s.total);
        if example.is_some(){
            let share=(total as f64/recording.peak.max(1)as f64).clamp(0.,1.);
            let label=crate::lang::percent(format!("{}",(share*100.).floor()as u32));
            self.end(437.,134.,19.,color,&label);
            self.a.round(28.,185.,409.,5.,2.5,LINE,0.65);
            if share>0.{self.a.round(28.,185.,409.*share as f32,5.,2.5,color,1.);}
        }
        let heading=match example{
            Some(crate::live::Scenario::Game|crate::live::Scenario::Zip)=>tr!(Total),
            _ if session.view.founding.is_some()=>tr!(InitialState),
            _=>tr!(LiveTotal)
        };
        self.bounded(28.,222.,20.,MUTE,heading,405.);
        // Only the geometry is animated during the opening.
        let founding=session.view.founding;
        let value=if sample.is_some(){size(total)}else{"…".to_string()};
        self.bounded(25.,304.,74.,color,&value,409.);
        let baseline=recording.baseline();
        let diff=if total>=baseline {"+"}else{"–"};
        self.bounded(29.,351.,19.,MUTE,tr!(LiveChange),230.);
        self.end(437.,351.,21.,WHITE,&format!("{diff}{}",size(total.abs_diff(baseline))));
        self.bounded(29.,389.,19.,MUTE,tr!(LivePeak),230.);
        self.end(437.,389.,21.,WHITE,&size(recording.peak));
        let files=sample.map_or(0,|s|s.files);
        self.text(29.,427.,19.,MUTE,&crate::lang::heading(tr!(Files)));
        self.end(437.,427.,21.,WHITE,&num(files as u64));

        self.a.rect(26.,462.,416.,1.,LINE,0.85);
        let recent=sample.is_some_and(|s|!s.recent.is_empty());
        self.bounded(29.,504.,21.,MUTE,if recent{tr!(LiveActive)}else{tr!(BySize)},400.);
        if let Some(s)=sample {
            let view=&session.view;
            let mut list=s.recent.clone();
            if !recent {
                list.extend(view.ids.iter().enumerate().filter(|(_,id)|**id!=0).map(|(i,_)|i));
                list.sort_unstable_by_key(|&i| std::cmp::Reverse(view.tree.at(i as Id+1).bytes));
            }
            for (row,&i) in list.iter().take(5).enumerate() {
                let n=view.tree.at(i as Id+1);
                let y=522.+row as f32*49.;
                if view.focus()==Some(i) || self.over(19.,y,429.,45.) {
                    self.a.round(19.,y,429.,45.,9.,0x203d54,0.88);
                }
                self.a.disc(37.,y+22.,5.,Class::of(n,0).neon(),1.);
                let name=fit(self.a,&n.title(),244.,20.);
                self.text(55.,y+29.,20.,WHITE,&name);
                self.end(436.,y+29.,19.,color,&size(n.bytes));
                self.zone(19.,y,429.,45.,LiveSelect(i));
            }
            if s.count==0 {self.bounded(29.,561.,20.,WHITE,tr!(LiveEmpty),405.);}
            if s.count>crate::city::LIMIT {
                self.bounded(28.,h-148.,17.,GOLD,&msg!(LiveLimited,crate::city::LIMIT,num(s.count as u64)),405.);
            }
            if s.skipped!=0 {
                self.bounded(28.,h-118.,17.,GOLD,&msg!(SpaceSkipped,num(s.skipped as u64)),405.);
            }
        }
        self.bounded(28.,h-75.,18.,MINT,tr!(LiveReadOnly),409.);
        self.bounded(28.,h-36.,17.,MUTE,tr!(PanHelp),409.);

        self.pane(LEFT+22.,21.,379.,65.,15.,0.92);
        self.button(LEFT+32.,31.,145.,45.,LiveBack,tr!(LiveCity),MINT,!replay);
        let switch=if session.demo{tr!(SwitchDemo)}else{tr!(BuildReplay)};
        self.key_button(LEFT+185.,31.,204.,45.,if session.demo{Demos}else if ready{Replay}else{Nothing},switch,"B",GOLD,replay);
        self.key_button(w-765.,31.,238.,45.,if ready{Analyze}else{Nothing},tr!(Analyze),"T",MINT,ready);
        if session.can_preview() {
            let label=if let Some(sec)=session.countdown().filter(|_|!self.s.calm){
                format!("{} · {sec} s",tr!(Preview))
            }else if session.view.previewing(){tr!(Rebuild).into()}else{tr!(PreviewBtn).into()};
            self.button(w-765.,84.,238.,38.,LivePreview,&label,MINT,false);
        }
        self.button(w-515.,31.,109.,45.,Reset,tr!(Center),WHITE,false);
        self.button(w-394.,31.,237.,45.,if ready&&!self.s.exporting{Clip}else{Nothing},
            if self.s.exporting{tr!(Preparing)}else{tr!(LiveExport)},WHITE,false);
        // Off by default. Names in the watched folder can be private.
        let names=self.s.clip_names;
        self.button(w-394.,84.,237.,34.,ClipNames,&format!("{}  ·  {}",tr!(LiveNames),if names{tr!(On)}else{tr!(Off)}),
            if names{GOLD}else{WHITE},names);
        self.button(w-145.,31.,120.,45.,if session.demo{Cancel}else{Live},tr!(LiveExit),WHITE,false);

        let note=if self.s.time<self.s.until {Some(self.s.message.clone())}
            else if let Some(error)=&session.error {Some(format!("{}  {}",tr!(LiveError),error))}
            else if session.view.previewing(){Some(tr!(Simulation).to_string())}
            else if !ready && sample.is_some() {Some(tr!(LiveHint).to_string())}
            else {None};

        // Labels refer to the displayed measurement, never to the running
        // capture while a previous build is playing.
        let view=&session.view;
        if let Some(k)=view.focus().filter(|_|founding.is_none()) {
            if let Some(&(_, (x,y)))=self.s.scene.labels.iter().find(|(id,_)|*id==view.ids[k]) {
                let n=view.tree.at(view.ids[k]);
                // The note below would cover the label or its pointer.
                let floor=if note.is_some(){h-214.}else{h-122.};
                if x>LEFT && x<w && y>79. && y<floor {
                    callout(self.a,[LEFT+17.,127.,w-15.,floor-28.],(x,y),&n.title(),&size(n.bytes),22.,color);
                }
            }
        }

        if let Some(note)=note {
            let text=fit(self.a,&note,w-LEFT-114.,21.);
            let width=self.a.width(&text,21.)+50.;
            let x=(w+LEFT-width)*0.5;
            self.pane(x,h-206.,width,52.,14.,0.94);
            self.text(x+25.,h-172.,21.,if session.error.is_some(){GOLD}else{WHITE},&text);
        }

        let y=h-123.;
        self.pane(LEFT+22.,y,w-LEFT-44.,103.,16.,0.94);
        self.zone(LEFT+22.,y,w-LEFT-44.,103.,Nothing);
        if replay {
            let title=if session.playing(){tr!(LivePause)}else if session.fraction()>=1.{tr!(LiveAgain)}else{tr!(LivePlay)};
            self.button(LEFT+38.,y+14.,146.,40.,Preview,title,GOLD,true);
            self.button(LEFT+193.,y+14.,84.,40.,LiveSpeed,&format!("{}×",crate::lang::decimal(&session.speed().to_string())),WHITE,false);
            self.button(LEFT+38.,y+61.,239.,30.,LiveBack,if session.demo{tr!(OwnFolder)}else{tr!(LiveBack)},MINT,false);
        } else {
            self.a.disc(LEFT+57.,y+34.,6.,mark,1.);
            self.bounded(LEFT+76.,y+42.,21.,mark,if session.error.is_some(){tr!(Failed)}else if !ready{tr!(LiveWaiting)}else{tr!(LiveWatching)},200.);
            self.bounded(LEFT+49.,y+77.,19.,MUTE,if ready{tr!(LiveSeek)}else if session.error.is_some(){tr!(LiveExit)}else{tr!(LiveNoData)},236.);
        }
        let (x0,x1)=(LEFT+305.,w-192.);
        let x=|fraction:f32|x0+(x1-x0)*fraction;
        let low=recording.frames.iter().map(|f| f.total).min().unwrap_or(0);
        let span=recording.peak.saturating_sub(low).max(1) as f64;
        let point=|s:&crate::live::Sample| (x(recording.fraction(s)),y+80.-(s.total-low)as f32/span as f32*56.);
        self.a.rect(x0,y+80.,x1-x0,1.5,LINE,1.);
        let cutoff=x(session.fraction());
        let seq=&recording.frames;
        for pair in seq.windows(2) {
            let (a,b)=(point(&pair[0]),point(&pair[1]));
            let lit=b.0<=cutoff;
            self.a.fade([a,b,(b.0,y+80.),(a.0,y+80.)],color,if lit{[0.21,0.21,0.,0.]}else{[0.06,0.06,0.,0.]});
            self.a.line(a,b,2.4,if lit{color}else{FAINT},1.);
        }
        if ready {
            self.a.rect(cutoff-1.,y+14.,2.,75.,color,0.86);
            if let Some(s)=sample {self.a.disc(cutoff,point(s).1,5.,color,1.);}
            self.zone(x0,y+5.,x1-x0,93.,LiveSeek(0));
        }
        self.end(w-44.,y+43.,26.,WHITE,&duration_label(session.elapsed()));
        if replay {
            self.end(w-44.,y+75.,18.,MUTE,&format!("/ {}",duration_label(seq.last().map_or(0.,|s|s.elapsed))));
        }
    }
}
