//! A/B comparison of retained measurements. Timeline positions are wall time.
use super::*;
use crate::live::{analysis::{Analysis, Command as Cmd, ROWS}, Recording, Session, PANEL as LEFT};

fn signed(value: i128) -> String {
    let sign=if value>0 {"+"} else if value<0 {"−"} else {""};
    format!("{sign}{}",size(value.unsigned_abs() as u64))
}
fn comparison(a:u64, b:u64) -> String {
    let (left,right)=(size(a),size(b));
    if a!=b && left==right {
        format!("{} B   →   {} B",num(a),num(b))
    }else{
        format!("{left}   →   {right}")
    }
}
fn timestamp(seconds:f32) -> String {
    let ms=(seconds as f64*1000.).round() as u64;
    crate::lang::decimal(&format!("{:02}:{:02}.{:03}",ms/60000,ms/1000%60,ms%1000))
}

impl Paint<'_> {
    pub(super) fn analysis(&mut self, s:&Session, a:&Analysis) {
        let rec=s.recording();
        let w=self.a.w;
        let h=self.a.h;
        let tint=if a.net<0 { LOSS } else { MINT };
        self.zone(0.,0.,LEFT,h,Nothing);
        self.a.rect(0.,0.,LEFT,h,BG,0.97);
        self.a.rect(LEFT,0.,1.,h,LINE,0.85);
        self.cube(45.,43.,18.,MINT);
        self.bounded(77.,53.,30.,WHITE,"DiskSpire",148.);
        self.bounded(241.,49.,18.,GOLD,tr!(Analyze),145.);
        self.guide_icon(395.,21.);
        let name=if let Some(kind)=rec.scenario{format!("{}   /   {}",kind.title(),s.root.display()).into()}else{s.root.to_string_lossy()};
        let title=tail(self.a,&name,409.,19.);
        self.text(28.,94.,19.,MUTE,&title);
        self.a.rect(27.,116.,414.,1.,LINE,0.9);

        self.bounded(28.,155.,21.,MUTE,tr!(RangeNet),242.);
        if a.partial || a.incomplete {self.bounded(270.,155.,17.,GOLD,tr!(RangePartial),172.);}
        else {
            let bytes=format!("{}{} B",if a.net<0{"−"}else if a.net>0{"+"}else{""},num(a.net.unsigned_abs() as u64));
            let width=self.a.width(&bytes,17.);
            if width<212. {self.end(437.,155.,17.,MUTE,&bytes);}
        }
        self.bounded(24.,224.,64.,tint,&signed(a.net),413.);
        let before=&rec.frames[a.start];
        let after=&rec.frames[a.end];
        self.bounded(29.,262.,21.,WHITE,&comparison(before.total,after.total),405.);
        self.bounded(29.,299.,18.,MUTE,tr!(RangeFiles),240.);
        let sign=if a.files>0 {"+"}else if a.files<0 {"−"}else{""};
        self.end(437.,299.,20.,WHITE,&format!("{sign}{}",num(a.files.unsigned_abs())));
        if a.incomplete {
            self.bounded(29.,401.,20.,GOLD,tr!(RangePartial),400.);
        } else {
            for (add,x,total,c,key) in [(true,24.,a.gains,MINT,tr!(RangeGains)),(false,238.,a.losses,LOSS,tr!(RangeLosses))] {
                let active=a.positive==add;
                let action=if total==0 {Nothing}else{Range(Cmd::Gains(add))};
                let fill=if active {0x214052}else if self.over(x,325.,205.,76.){0x1b3550}else{INK};
                self.a.round(x,325.,205.,76.,12.,fill,0.95);
                if active {self.a.outline(x,325.,205.,76.,12.,1.6,c,0.92);}
                self.bounded(x+14.,352.,18.,if active{WHITE}else{MUTE},key,176.);
                self.bounded(x+14.,387.,25.,if total==0 {FAINT}else{c},&size(total),176.);
                self.zone(x,325.,205.,76.,action);
            }
            self.range_rows(a,h);
        }

        // Stay in the same scene. Only an entry's own measured change determines
        // its color, even when it moved to another plot between the endpoints.
        let top=28.;
        self.pane(LEFT+22.,top-8.,w-LEFT-44.,66.,14.,0.93);
        self.zone(LEFT+22.,top-8.,w-LEFT-44.,66.,Nothing);
        if self.s.dates.is_some() {
            self.button(LEFT+34.,top+2.,254.,45.,CompareDates,&format!("‹  {}",tr!(CompareReturn)),WHITE,false);
            self.bounded(LEFT+323.,top+32.,22.,MINT,tr!(CompareDates),354.);
        }else{
            self.button(LEFT+34.,top+2.,210.,45.,Analyze,&format!("‹  {}",tr!(RangeBack)),WHITE,false);
            self.button(LEFT+262.,top+2.,197.,45.,Range(Cmd::Whole),tr!(RangeWhole),WHITE,false);
            self.button(LEFT+470.,top+2.,220.,45.,if rec.spike().is_some(){Range(Cmd::Spike)}else{Nothing},tr!(RangeSpike),GOLD,false);
        }
        self.button(w-445.,top+2.,126.,45.,Reset,tr!(Center),WHITE,false);
        self.button(w-306.,top+2.,130.,45.,Range(Cmd::Side(false)),tr!(RangeBefore),GOLD,!a.after);
        self.button(w-165.,top+2.,130.,45.,Range(Cmd::Side(true)),tr!(RangeAfter),MINT,a.after);

        if let Some(item)=a.item() {
            if let Some(i)=item.slot(a.after) {
                if let Some(&(_, (x,y)))=self.s.scene.labels.iter().find(|(id,_)|*id==s.view.ids[i]) {
                    if x>LEFT && x<w && y>70. && y<h-170. {
                        let n=s.view.tree.at(s.view.ids[i]);
                        let c=if item.delta>0 {MINT}else{LOSS};
                        callout(self.a,[LEFT+13.,105.,w-14.,h-202.],(x,y),&n.title(),
                            &format!("{}   ·   {}",size(n.bytes),signed(item.delta)),23.,c);
                    }
                }
            } else {
                let message=if !a.after && item.before.is_none(){tr!(RangeNew)}
                    else if a.after && item.after.is_none(){tr!(RangeRemoved)}else{tr!(RangeHidden)};
                let name=fit(self.a,&item.name,380.,22.);
                let note=format!("{name}   ·   {message}");
                let length=self.a.width(&note,22.)+46.;
                let x=(w+LEFT-length)*0.5;
                self.pane(x,115.,length,54.,13.,0.95);
                self.text(x+23.,150.,22.,WHITE,&note);
            }
        }
        if let Some(p)=&self.s.dates {self.date_footer(p,a.partial,a.after);}
        else {self.range_timeline(rec,a);}
    }

    fn range_rows(&mut self, a:&Analysis, h:f32) {
        let rows=a.rows();
        let color=if a.positive {MINT}else{LOSS};
        let total=if a.positive {a.gains}else{a.losses};
        if rows.is_empty() {
            let limited=self.s.dates.is_some() && a.partial;
            self.bounded(29.,467.,20.,if limited{GOLD}else{MUTE},
                if limited{tr!(RangePartial)}else{tr!(RangeNoChange)},400.);
            return
        }
        let max=rows[0].delta.unsigned_abs() as f32;
        for (i,row) in rows.iter().enumerate().skip(a.offset).take(ROWS) {
            let y=419.+(i-a.offset) as f32*54.;
            let active=a.selected==i;
            if active || self.over(22.,y,418.,52.) {
                self.a.round(22.,y,418.,52.,9.,if active{0x234559}else{0x18344b},0.95);
            }
            let label=fit(self.a,&row.name,243.,20.);
            self.text(35.,y+26.,20.,if active{WHITE}else{MUTE},&label);
            self.end(428.,y+26.,20.,color,&signed(row.delta));
            self.a.round(36.,y+37.,391.,4.,2.,LINE,0.6);
            let len=391.*row.delta.unsigned_abs() as f32/max;
            self.a.round(36.,y+37.,len.max(3.),4.,1.5,color,1.);
            self.zone(22.,y,418.,52.,Range(Cmd::Pick(i)));
        }
        if rows.len()>ROWS {
            let track=266.;
            let length=(track*ROWS as f32/rows.len() as f32).max(13.);
            let y=419.+(track-length)*a.offset as f32/(rows.len()-ROWS) as f32;
            self.a.round(449.,419.,4.,track,2.,LINE,0.7);
            self.a.round(449.,y,4.,length,2.,color,0.9);
            self.bounded(26.,710.,16.,MUTE,&format!("{}–{} / {}",a.offset+1,a.offset+ROWS,rows.len()),204.);
            self.button(314.,692.,58.,34.,if a.offset>0{Range(Cmd::Scroll(-(ROWS as i32)))}else{Nothing},"‹",WHITE,false);
            self.button(381.,692.,58.,34.,if a.offset+ROWS<rows.len(){Range(Cmd::Scroll(ROWS as i32))}else{Nothing},"›",WHITE,false);
        }
        if let Some(item)=a.item() {
            self.a.rect(27.,h-193.,414.,1.,LINE,0.95);
            let label=fit(self.a,&item.name,403.,22.);
            self.text(29.,h-154.,22.,WHITE,&label);
            let values=match (item.before,item.after) {
                (Some(x),Some(y))=>comparison(x,y),
                (None,Some(y))=>format!("{}   →   {}",tr!(RangeNew),size(y)),
                (Some(x),None)=>format!("{}   →   {}",size(x),tr!(RangeRemoved)),
                _=>String::new(),
            };
            self.bounded(29.,h-118.,20.,MUTE,&values,409.);
            let share=crate::lang::percent(format!("{:.1}",item.delta.unsigned_abs() as f64*100./total as f64));
            self.bounded(29.,h-77.,18.,MUTE,if a.positive{tr!(RangeShare)}else{tr!(RangeLosses)},270.);
            self.end(437.,h-77.,22.,color,&share);
            let exact=format!("{}{} B",if item.delta>0{"+"}else{"−"},num(item.delta.unsigned_abs() as u64));
            self.bounded(29.,h-34.,21.,color,&exact,400.);
        }
    }

    fn range_timeline(&mut self, rec:&Recording, a:&Analysis) {
        let w=self.a.w;
        let top=self.a.h-181.;
        self.pane(LEFT+22.,top,w-LEFT-44.,160.,14.,0.96);
        self.zone(LEFT+22.,top,w-LEFT-44.,160.,Nothing);
        for (end,i,x,c,key) in [(false,a.start,LEFT+40.,GOLD,tr!(RangeStart)),(true,a.end,w-366.,MINT,tr!(RangeEnd))] {
            let minus=if end {a.end>a.start+1}else{a.start>0};
            let plus=if end {a.end+1<rec.frames.len()}else{a.start+1<a.end};
            self.button(x,top+13.,41.,40.,if minus {Range(Cmd::Step(end,-1))}else{Nothing},"‹",WHITE,false);
            let letter=if end {"B"} else {"A"};
            self.bounded(x+53.,top+40.,21.,c,&format!("{letter}  {key}   {}",timestamp(rec.frames[i].elapsed)),221.);
            self.button(x+285.,top+13.,41.,40.,if plus {Range(Cmd::Step(end,1))}else{Nothing},"›",WHITE,false);
        }
        let hint=fit(self.a,tr!(RangeHint),w-LEFT-761.,17.);
        self.cn((LEFT+w)*0.5,top+40.,17.,MUTE,&hint);
        let x0=LEFT+61.;
        let width=w-LEFT-122.;
        let left=x0+width*rec.time_fraction(a.start);
        let right=x0+width*rec.time_fraction(a.end);
        let y=top+66.;
        let low=rec.frames.iter().map(|s|s.total).min().unwrap_or(0);
        let span=(rec.peak-low).max(1) as f64;
        let point=|i:usize|(x0+width*rec.time_fraction(i),y+68.-((rec.frames[i].total-low) as f64/span) as f32*66.);
        self.a.rect(x0,y+68.,width,1.,LINE,1.);
        self.a.rect(left,y-2.,(right-left).max(1.),76.,MINT,0.10);
        let mut last=point(0);
        for i in 1..rec.frames.len() {
            let p=point(i);
            let active=i>a.start && i<=a.end;
            self.a.line(last,p,if active{3.}else{2.},if active{MINT}else{FAINT},1.);
            if rec.frames.len()<120 {self.a.disc(p.0,p.1,2.4,WHITE,0.8);}
            last=p;
        }
        self.zone(x0,y-7.,width,94.,RangeTrack);
        // Stagger the handles vertically so adjacent samples remain reachable.
        for (i,x,cy,c,text,end) in [(a.start,left,y+9.,GOLD,"A",false),(a.end,right,y+63.,MINT,"B",true)] {
            self.a.rect(x-1.,y-2.,2.,76.,c,1.);
            self.a.disc(x,cy,15.,c,1.);
            self.cn(x,cy+6.,17.,BG,text);
            self.zone(x-19.,cy-19.,38.,38.,Range(Cmd::Marker(end,(rec.time_fraction(i)*10000.).round() as u16)));
        }
    }
}
