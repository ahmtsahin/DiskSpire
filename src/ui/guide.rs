//! A nonblocking first view and a context-sensitive legend. Neither opens
//! a filesystem path or starts collecting measurements.
use super::*;
use crate::app::insights::Content;

const LILAC:u32=0xd4a0ff;
const CORAL:u32=0xff9065;

impl Paint<'_>{
    pub(super) fn guide_icon(&mut self,x:f32,y:f32) {
        let hot=self.over(x,y,60.,42.);
        self.a.round(x,y,60.,42.,11.,if hot{0x225256}else{INK},0.98);
        self.a.outline(x,y,60.,42.,11.,1.2,MINT,if hot{1.}else{0.6});
        self.text(x+10.,y+29.,22.,MINT,"?");
        self.text(x+30.,y+26.,14.,WHITE,"F1");
        self.zone(x,y,60.,42.,Guide);
    }

    /// Word wrapping for the text in the guide. Unbroken CJK strings can
    /// break at a character boundary. Never lose a line to an ellipsis.
    pub(super) fn prose(&mut self,x:f32,y:f32,w:f32,h:f32,size:f32,c:u32,body:&str){
        let mut sz=size;
        loop {
            let mut rows=Vec::new();
            let mut line=String::new();
            for word in body.split_whitespace(){
                let piece=if line.is_empty(){word.to_owned()}else{format!("{line} {word}")};
                if self.a.width(&piece,sz)<=w {line=piece;continue}
                if !line.is_empty(){rows.push(std::mem::take(&mut line));}
                let mut split=path_lines(self.a,word,w,sz);
                line=split.pop().unwrap_or_default();
                rows.extend(split);
            }
            if !line.is_empty(){rows.push(line);}
            let step=sz*1.29;
            let height=step*rows.len()as f32;
            if height<=h || sz<=12. {
                let baseline=y+(h-height)*0.5+sz;
                for(i,row)in rows.iter().enumerate(){self.text(x,baseline+i as f32*step,sz,c,row);}
                break
            }
            sz-=0.5;
        }
    }

    pub(super) fn welcome(&mut self) {
        let (w,h)=(self.a.w,self.a.h);
        let x=54.;let y=(h-515.)*0.5;
        // Keep the skyline exposed. There is no countdown and the rest of
        // the scene can already be clicked, dragged or zoomed.
        self.a.fade(quad(0.,0.,975.,h),BG,[0.98,0.,0.,0.98]);
        self.a.fade(quad(0.,0.,718.,h),BG,[0.97,0.,0.,0.97]);
        self.a.fade(quad(0.,0.,w,120.),BG,[0.48,0.44,0.,0.]);
        self.a.fade(quad(0.,h-138.,w,138.),BG,[0.,0.,0.65,0.82]);
        self.a.glow(x+24.,59.,65.,64.,MINT,0.17);
        self.cube(x+24.,59.,24.,MINT);
        self.text(x+66.,71.,37.,WHITE,"DiskSpire");
        self.pane(w-349.,32.,300.,53.,14.,0.95);
        self.key_button(w-349.,32.,300.,53.,Guide,&format!("?   {}",tr!(GuideColors)),"F1",MINT,false);
        let unread=self.s.alerts.unread();
        if unread>0{self.button(w-630.,32.,264.,53.,Alerts,&msg!(AlertNew,unread),GOLD,true);}

        self.pane(x-6.,y,558.,515.,24.,0.94);
        self.zone(x-6.,y,558.,515.,Nothing);
        let left=x+24.;
        self.a.disc(left+6.,y+43.,5.5,GOLD,1.);
        self.bounded(left+22.,y+50.,19.,GOLD,tr!(GuideSample),473.);
        self.bounded(left,y+119.,51.,WHITE,tr!(GuideStart),496.);
        self.prose(left,y+137.,496.,59.,21.,MUTE,tr!(GuideAction));
        self.key_button(left,y+211.,316.,58.,Folder,tr!(PickFolder),"O",MINT,true);
        self.key_button(left+330.,y+211.,166.,58.,Disks,tr!(Disks),"D",WHITE,false);
        self.a.rect(left,y+295.,496.,1.,LINE,0.82);
        self.button(left,y+322.,496.,51.,Explore,tr!(GuideExplore),WHITE,false);
        self.key_button(left,y+385.,496.,51.,Demos,tr!(CityDemo),"B",MINT,false);
        self.prose(left,y+444.,496.,53.,17.,MUTE,tr!(GuideDemos));

        // The labels are a second entry to the same guide as the F1 button.
        let width=(w-108.).min(1090.);
        let at=h-94.;
        self.pane(x,at,width,61.,15.,0.94);
        self.zone(x,at,width,61.,Guide);
        let mut start=x+22.;
        for (i,class) in Class::ALL.into_iter().enumerate(){
            let room=width*[0.17,0.17,0.27,0.21][i];
            self.a.glow(start+5.,at+30.,22.,22.,class.neon(),0.20);
            self.a.round(start,at+23.,14.,14.,4.,class.neon(),1.);
            self.bounded(start+24.,at+37.,18.,WHITE,class.name(),room-33.);
            start+=room;
        }
        self.a.rect(start-7.,at+15.,1.,31.,LINE,0.85);
        self.bounded(start+13.,at+37.,17.,MINT,&format!("{} (F1)",tr!(Guide)),width*0.18-50.);
        let right=w-(x+width)-77.;
        if right>255.{self.prose(x+width+28.,at,right,61.,17.,WHITE,tr!(GuideSize));}
    }

    // Miniature roof, two shaded walls and the relevant category light.
    // Each swatch is also named, so hue is never the only indication.
    fn tower_icon(&mut self,x:f32,y:f32,class:Class){
        let c=class.neon();
        let cube=|a:&mut Art,x:f32,y:f32,r:f32,h:f32|{
            let p=|i:f32,j:f32|(x+r*i,y+r*j);
            let (left,front,right,back)=(p(-1.,0.),p(0.,0.46),p(1.,0.),p(0.,-0.46));
            let base=|q:Pt|(q.0,q.1+h);
            a.shape([left,front,base(front),base(left)],[(0.,0.);4],mix(INK,c,0.34),1.,0.);
            a.shape([front,right,base(right),base(front)],[(0.,0.);4],mix(INK,c,0.13),1.,0.);
            a.shape([left,back,right,front],[(0.,0.);4],mix(INK,c,0.58),1.,0.);
            for (p,q) in [(left,back),(back,right),(right,front),(front,left),(front,base(front)),(base(left),base(front)),(base(front),base(right))]{
                a.line(p,q,1.35,c,0.95);
            }
            let step=if class==Class::File{5.5}else{9.};
            let mut offset=step;
            while offset<h-1.{
                let at=|p:Pt|(p.0,p.1+offset);
                a.line(at(left),at(front),1.6,c,0.90);
                a.line(at(front),at(right),1.4,c,0.68);
                offset+=step;
            }
        };
        self.a.glow(x,y,43.,44.,c,0.20);
        match class{
            Class::Cache=>{
                cube(self.a,x,y,23.,15.);
                cube(self.a,x-7.,y-20.,4.,20.);
                cube(self.a,x+5.,y-26.,4.,26.);
            }
            Class::Folder=>{
                cube(self.a,x-5.,y-19.,16.,34.);
                cube(self.a,x+11.,y-2.,11.,21.);
            }
            Class::Old=>{
                cube(self.a,x,y-14.,19.,31.);
                for (i,j,r) in [(-8.,-20.,6.),(2.,-17.,5.),(8.,-11.,4.),(10.,-3.,3.5),(7.,3.,3.)]{
                    self.a.disc(x+i,y+j,r,0x93bd57,1.);
                }
            }
            Class::File=>cube(self.a,x,y-19.,18.,38.),
        }
    }
    fn light(&mut self,x:f32,y:f32,c:u32,description:&str){
        if c==0{
            self.prose(x-23.,y-36.,471.,72.,19.,MUTE,description);
            return
        }
        let corners=[(x-22.,y),(x,y-11.),(x+22.,y),(x,y+11.)];
        self.a.glow(x,y,44.,31.,c,0.24);
        for i in 0..4 {
            let(a,b)=(corners[i],corners[(i+1)%4]);
            self.a.line(a,b,7.,c,0.19);self.a.line(a,b,2.4,c,1.);
        }
        self.prose(x+45.,y-32.,421.,64.,19.,WHITE,description);
    }

    fn guide_colors(&mut self,x:f32,y:f32){
        let s=self.s;
        let tool=s.insights.as_ref().map(|p|&p.content);
        let forecast=matches!(tool,Some(Content::Future(_)));
        let right=x+590.;
        self.text(x+39.,y+44.,23.,WHITE,if forecast{tr!(ForecastTitle)}else{tr!(GuideCategory)});
        self.a.rect(x+555.,y+16.,1.,397.,LINE,0.8);
        if forecast {
            self.tower_icon(x+77.,y+124.,Class::File);
            self.prose(x+125.,y+76.,399.,97.,20.,WHITE,tr!(ForecastCity));
            self.tower_icon(x+77.,y+253.,Class::Cache);
            self.prose(x+125.,y+176.,398.,146.,20.,WHITE,tr!(GuideForecast));
            self.prose(x+41.,y+340.,478.,77.,18.,MUTE,tr!(GuideForecastTip));
            self.text(right,y+44.,23.,WHITE,tr!(ForecastSpace));
            for(i,(color,text))in [(MINT,tr!(GuideMeasured)),(GOLD,tr!(GuideProjected))].into_iter().enumerate(){
                let top=y+103.+i as f32*93.;
                if i==0{
                    self.a.line((right,top-5.),(right+45.,top+5.),3.,color,1.);
                    self.a.disc(right,top-5.,4.,color,1.);
                    self.a.disc(right+45.,top+5.,4.,color,1.);
                }else{
                    for j in 0..4{
                        let left=right+12.*j as f32;
                        self.a.line((left,top-5.+j as f32*3.),(left+8.,top-3.+j as f32*3.),3.,color,1.);
                    }
                }
                self.prose(right+67.,top-43.,406.,86.,19.,WHITE,text);
            }
            self.a.rect(right,y+245.,480.,1.,LINE,0.8);
            self.prose(right,y+266.,476.,96.,19.,MUTE,tr!(ForecastNeed));
            self.bounded(right,y+398.,18.,MINT,&format!("P   ·   {}   /   {}",tr!(Settings),tr!(AutoScans)),468.);
            return
        }else{
            for(i,(class,txt)) in [(Class::Folder,tr!(GuideFolder)),(Class::File,tr!(GuideFile)),
                (Class::Cache,tr!(GuideCache)),(Class::Old,tr!(GuideOld))].into_iter().enumerate(){
                let top=y+65.+i as f32*86.;
                self.tower_icon(x+74.,top+42.,class);
                self.prose(x+120.,top,399.,84.,19.,WHITE,txt);
            }
        }
        let (heading,primary,second,tip)=if let Some(mode)=tool {
            match mode {
                Content::Find(_)=>(tr!(SearchFiles),(MINT,tr!(GuideSearch)),(0,tr!(GuideSearchTip)),tr!(GuideDecor)),
                Content::Copies(_)=>(tr!(Copies),(LILAC,tr!(GuideCopies)),(0,tr!(GuideCopiesTip)),tr!(GuideDecor)),
                Content::Photos(_)=>(tr!(SimilarPhotos),(LILAC,tr!(PhotoGuide)),(0,tr!(PhotoBody)),tr!(LiveReadOnly)),
                Content::Future(_)=>return,
            }
        }else if let Some(session)=&s.monitor {
            if session.analysis().is_some(){
                (tr!(Analyze),(MINT,tr!(GuideGrowth)),(CORAL,tr!(GuideLoss)),if s.dates.is_some(){tr!(GuideHistory)}else{tr!(RangeHint)})
            }else if session.view.previewing(){
                (tr!(Preview),(CORAL,tr!(GuidePreview)),(0,tr!(GuideSim)),tr!(LiveReadOnly))
            }else{
                (if session.replaying(){tr!(BuildReplay)}else{tr!(LiveCity)},(GOLD,tr!(GuideLiveFocus)),(0,tr!(GuideLive)),tr!(GuideDecor))
            }
        }else if s.fx.is_some(){
            (tr!(Preview),(CORAL,tr!(GuidePreview)),(0,tr!(GuideSim)),tr!(GuideDecor))
        }else{
            (tr!(GuideLight),(GOLD,tr!(GuideFocus)),(MINT,tr!(GuideHover)),tr!(GuideDecor))
        };
        self.bounded(right,y+44.,23.,WHITE,heading,476.);
        self.light(right+24.,y+105.,primary.0,primary.1);
        self.light(right+24.,y+193.,second.0,second.1);
        self.a.rect(right,y+245.,480.,1.,LINE,0.8);
        self.prose(right,y+261.,476.,70.,19.,MINT,tr!(GuideSize));
        self.prose(right,y+338.,476.,70.,18.,MUTE,tip);
    }

    fn guide_tools(&mut self,x:f32,y:f32){
        let rows=[
            (tr!(SearchFiles),MINT,tr!(GuideSearch)),
            (tr!(Copies),LILAC,tr!(GuideCopies)),
            (tr!(ForecastTitle),GOLD,tr!(GuideForecast)),
            (tr!(LiveCity),MINT,tr!(GuideLive)),
            (tr!(Analyze),CORAL,tr!(GuideGrowth)),
            (tr!(Preview),GOLD,tr!(GuidePreview)),
            (tr!(SpaceTitle),MINT,tr!(MissingTip)),
            (tr!(AlertsTitle),GOLD,tr!(AlertsTip)),
        ];
        self.a.rect(x+555.,y+17.,1.,399.,LINE,0.78);
        for(i,(title,color,body))in rows.into_iter().enumerate(){
            let left=x+42.+(i/4)as f32*551.;
            let top=y+4.+(i%4)as f32*106.;
            self.a.round(left,top+12.,5.,22.,2.,color,1.);
            self.bounded(left+17.,top+30.,22.,if i==4{WHITE}else{color},title,449.);
            let label=if i==4{format!("{} {}",body,tr!(GuideLoss))}else{body.to_owned()};
            self.prose(left,top+33.,475.,64.,17.5,WHITE,&label);
            if i%4!=3{self.a.rect(left,top+103.,471.,1.,LINE,0.62);}
        }
    }

    fn guide_keys(&mut self,x:f32,y:f32){
        self.prose(x+40.,y+8.,1027.,53.,20.,WHITE,tr!(GuideSelect));
        self.prose(x+40.,y+61.,1027.,48.,18.,MUTE,tr!(GuideMove));
        self.a.rect(x+40.,y+122.,1030.,1.,LINE,0.9);
        let archive=self.s.archive.is_some();
        let archive_keys=[
            ("Enter",tr!(Enter)),("Backspace",tr!(Back)),("Esc",tr!(ArchiveExit)),
            ("↑",tr!(Previous)),("↓",tr!(Next)),
            ("2",tr!(TopView)),("0",tr!(Center)),("F11",tr!(Fullscreen)),("F1",tr!(GuideColors)),
        ];
        let explorer_keys=[
            ("O",tr!(PickFolder)),("D",tr!(Disks)),("B",tr!(CityDemo)),("V",tr!(LiveCity)),("T",tr!(CompareDates)),
            ("M",tr!(SpaceTitle)),("J",tr!(AlertsTitle)),
            ("K",tr!(SearchFiles)),("U",tr!(Copies)),("Y",tr!(ForecastTitle)),("P",tr!(Settings)),("F1",tr!(GuideColors)),
            ("I",tr!(ArchiveCity)),("X",tr!(ReportsTitle)),("Z",tr!(VaultTitle)),
        ];
        let shortcuts=if archive{&archive_keys[..]}else{&explorer_keys[..]};
        let (step,width)=if archive{(521.,126.)}else{(348.,61.)};
        for (i,(key,label)) in shortcuts.iter().enumerate(){
            let left=x+42.+(i/5)as f32*step;
            let top=y+145.+(i%5)as f32*54.;
            self.a.round(left,top,width,41.,9.,INK,1.);
            self.a.outline(left,top,width,41.,9.,1.2,LINE,1.);
            self.cn(left+width*0.5,top+28.,19.,MINT,key);
            self.bounded(left+width+17.,top+28.,19.,WHITE,label,step-width-37.);
        }
    }
    pub(super) fn guide(&mut self,page:GuidePage){
        let(w,h)=(self.a.w,self.a.h);let x=((w-1114.)*0.5).round();let y=((h-664.)*0.5).round();
        self.z.clear();self.zone(0.,0.,w,h,Cancel);
        self.a.rect(0.,0.,w,h,0x020817,0.70);
        self.pane(x,y,1114.,664.,24.,0.985);
        self.zone(x,y,1114.,664.,Nothing);
        self.cube(x+57.,y+50.,18.,MINT);
        self.bounded(x+90.,y+60.,26.,WHITE,&format!("DiskSpire   /   {}",tr!(Guide)),264.);
        let colors=page==GuidePage::Colors;
        self.button(x+372.,y+26.,221.,48.,GuideTab(GuidePage::Colors),tr!(GuideColors),MINT,colors);
        self.button(x+603.,y+26.,151.,48.,GuideTab(GuidePage::Tools),tr!(GuideTools),MINT,page==GuidePage::Tools);
        self.button(x+764.,y+26.,166.,48.,GuideTab(GuidePage::Controls),tr!(GuideKeys),MINT,page==GuidePage::Controls);
        self.button(x+952.,y+26.,122.,48.,Cancel,"Esc    ×",WHITE,false);
        self.a.rect(x+40.,y+98.,1034.,1.,LINE,1.);
        match page{
            GuidePage::Colors=>self.guide_colors(x,y+111.),
            GuidePage::Tools=>self.guide_tools(x,y+111.),
            GuidePage::Controls=>self.guide_keys(x,y+111.),
        }
        self.a.round(x+36.,y+554.,1042.,76.,14.,0x14283c,0.9);
        self.a.round(x+36.,y+569.,4.,46.,2.,GOLD,1.);
        let note=if self.s.archive.is_some(){tr!(ArchiveScope)}else if colors{tr!(GuideSafety)}else{tr!(GuideSim)};
        self.prose(x+56.,y+558.,726.,67.,18.,GOLD,note);
        self.button(x+805.,y+569.,253.,46.,Cancel,tr!(GuideReturn),MINT,false);
    }
}
