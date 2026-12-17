//! Pick existing measurements, including multiple scans on one calendar day.
use super::*;
use crate::dates::{Command, Picker, PAGE};

impl Paint<'_> {
    pub(super) fn date_picker(&mut self) {
        let Some(p)=&self.s.dates else {return};
        let (w,h)=(1160.,854.);
        let (x,y)=((self.a.w-w)*0.5,(self.a.h-h)*0.5);
        let (l,r)=(x+34.,x+w-34.);
        self.pane(x,y,w,h,22.,0.96);
        self.text(l,y+53.,32.,WHITE,tr!(CompareDates));
        self.end(r,y+50.,19.,MINT,tr!(History30));
        let path=tail(self.a,&p.root.to_string_lossy(),w-70.,20.);
        self.text(l,y+88.,20.,MUTE,&path);
        self.a.rect(l,y+111.,w-68.,1.,LINE,0.82);
        if p.loading() || p.entries.is_empty() {
            let note=if p.loading(){tr!(CompareLoading)}else{&p.message};
            self.cn(x+w*0.5,y+400.,24.,if p.loading(){MINT}else{GOLD},note);
        } else {
            self.a.rect(x+w*0.5,y+134.,1.,558.,LINE,0.75);
            for side in 0..2 {
                self.date_column(p,side,l+side as f32*562.,y);
            }
        }
        let message=if !p.message.is_empty()&&!p.entries.is_empty(){&p.message}
            else if p.ready(){tr!(ComparePick)}else{""};
        self.bounded(l,y+745.,19.,if p.message.is_empty(){MUTE}else{GOLD},message,w-80.);
        self.a.rect(l,y+763.,w-68.,1.,LINE,0.9);
        if p.ready() {
            let [a,b]=p.selected.map(|i|p.entries[i].total);
            let d=if b>=a{"+"}else{"−"};
            self.bounded(l,y+817.,22.,if b>=a{MINT}else{GOLD},
                &format!("{}   ·   {d}{}",tr!(RangeNet),size(a.abs_diff(b))),568.);
        }
        self.button(r-479.,y+783.,213.,48.,Cancel,tr!(Back),WHITE,false);
        self.button(r-250.,y+783.,250.,48.,if p.ready(){Dates(Command::Compare)}else{Nothing},
            tr!(CompareRun),MINT,true);
    }

    fn date_column(&mut self,p:&Picker,side:usize,x:f32,y:f32) {
        let (label,key,color)=if side==0 {("A",tr!(CompareA),GOLD)}else{("B",tr!(CompareB),MINT)};
        let current=p.selected[side];
        let n=p.entries.len();
        self.a.disc(x+17.,y+150.,16.,color,1.);
        self.cn(x+17.,y+156.,17.,BG,label);
        self.bounded(x+44.,y+157.,21.,color,key,211.);
        self.end(x+528.,y+157.,20.,WHITE,&p.entries[current].stamp);
        // Calendar chips jump directly to a day; the list below selects the time.
        for (i,d) in p.days.iter().enumerate().take(32) {
            let active=(d.first..=d.last).contains(&current);
            let target=if side==0 {d.first}else{d.last};
            let action=if p.column_ok(side,target){Dates(Command::Day(side,i))}else{Nothing};
            self.button(x+(i%8)as f32*67.,y+182.+(i/8)as f32*38.,61.,33.,
                action,&d.label,if active{color}else{WHITE},active);
        }
        let start=p.offset[side];
        let finish=(start+PAGE).min(n);
        self.a.rect(x,y+345.,528.,1.,LINE,0.85);
        for (row,k) in (start..finish).enumerate() {
            let i=n-1-k;
            let e=&p.entries[i];
            let top=y+355.+row as f32*43.;
            let active=current==i;
            let can=p.column_ok(side,i);
            let tint=if active {0x214052}else if can && self.over(x,top,528.,40.) {0x243b52}else{INK};
            self.a.round(x,top,528.,40.,9.,tint,if can{0.95}else{0.36});
            if active {self.a.outline(x,top,528.,40.,9.,1.4,color,1.);}
            self.bounded(x+12.,top+26.,16.,if active{color}else{FAINT},&format!("#{}",i+1),69.);
            self.text(x+90.,top+26.,18.5,if can{WHITE}else{FAINT},&e.stamp);
            self.end(x+513.,top+26.,19.,if active{color}else if can{WHITE}else{FAINT},&size(e.total));
            self.zone(x,top,528.,40.,if can{Dates(Command::Choose(side,i))}else{Nothing});
        }
        self.bounded(x+4.,y+694.,17.,MUTE,&format!("#{}–{} / {n}",n-finish+1,n-start),180.);
        self.button(x+204.,y+668.,156.,39.,if start>0{Dates(Command::Page(side,-(PAGE as i32)))}else{Nothing},
            tr!(SchedulePrev),WHITE,false);
        self.button(x+370.,y+668.,158.,39.,if finish<n{Dates(Command::Page(side,PAGE as i32))}else{Nothing},
            tr!(ScheduleNext),WHITE,false);
    }

    pub(super) fn date_footer(&mut self,p:&Picker,partial:bool,after:bool) {
        let w=self.a.w;
        let y=self.a.h-181.;
        let left=crate::live::PANEL+22.;
        let width=w-left-22.;
        let half=(width-70.)*0.5;
        self.pane(left,y,width,160.,16.,0.96);
        self.zone(left,y,width,160.,Nothing);
        for (side,i) in p.selected.into_iter().enumerate() {
            let x=left+22.+side as f32*(half+26.);
            let active=(side==1)==after;
            let e=&p.entries[i];
            let (label,color)=if side==0 {("A",GOLD)}else{("B",MINT)};
            let caption=format!("{label}   {}   ·   #{}",e.stamp,i+1);
            let action=Range(crate::live::analysis::Command::Side(side==1));
            self.button(x,y+20.,half,61.,action,&format!("{caption}    {}",size(e.total)),color,active);
        }
        let text=if partial {tr!(CompareTop)} else {tr!(LiveReadOnly)};
        self.bounded(left+25.,y+124.,19.,if partial{GOLD}else{MUTE},text,width-48.);
    }
}
