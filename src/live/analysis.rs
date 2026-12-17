//! Compare two measured instants. Playback's compressed clock and intermediate
//! building heights do not participate in any of these calculations.
use super::{ledger::Change, Recording, Sample, Session, View};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Whole,
    Spike,
    Marker(bool, u16), // false = A, true = B
    Step(bool, i8),
    Side(bool),        // false = before, true = after
    Gains(bool),
    Pick(usize),
    Scroll(i32),
}

pub const ROWS: usize = 5;

#[cfg(test)]
mod tests;

pub struct Row {
    pub name: String,
    pub before: Option<u64>,
    pub after: Option<u64>,
    pub delta: i128,
    pub slots: [Option<usize>; 2],
}

impl Row {
    pub fn slot(&self, after: bool) -> Option<usize> { self.slots[after as usize] }
}

pub struct Analysis {
    pub start: usize,
    pub end: usize,
    pub after: bool,
    pub positive: bool,
    pub net: i128,
    pub files: i64,
    pub partial: bool,
    pub incomplete: bool,
    pub gains: u64,
    pub losses: u64,
    pub offset: usize,
    pub selected: usize,
    up: Vec<Row>,
    down: Vec<Row>,
}

impl Recording {
    pub fn nearest(&self, seconds: f32) -> usize {
        let i=self.frames.partition_point(|s|s.elapsed < seconds);
        if i==0 {return 0}
        if i==self.frames.len() || seconds-self.frames[i-1].elapsed <= self.frames[i].elapsed-seconds {
            i-1
        } else {i}
    }

    pub fn time_fraction(&self, i: usize) -> f32 {
        self.frames[i].elapsed / self.frames.last().unwrap().elapsed.max(0.001)
    }

    pub fn spike(&self) -> Option<usize> {
        // The largest positive net jump between consecutive retained samples.
        self.frames.windows(2).enumerate()
            .filter_map(|(i,s)|s[1].total.checked_sub(s[0].total).filter(|v|*v>0).map(|v|(i,v)))
            .max_by_key(|&(i,v)|(v,std::cmp::Reverse(i))).map(|(i,_)|i)
    }
}

fn slots(sample: &Sample) -> HashMap<u64,usize> {
    sample.plots.iter().enumerate()
        .filter_map(|(i,p)|p.as_ref().map(|p|(p.generation,i))).collect()
}

impl Analysis {
    pub fn between(rec: &Recording, start: usize, end: usize) -> Self {
        debug_assert!(start<end && end<rec.frames.len());
        let a=&rec.frames[start];
        let b=&rec.frames[end];
        let mut result=Self {
            start,end,after:true,positive:true,
            net:b.total as i128-a.total as i128, files:b.files as i64-a.files as i64,
            partial:a.skipped!=0 || b.skipped!=0, incomplete:false,
            gains:0,losses:0,offset:0,selected:0,up:vec![],down:vec![],
        };
        // One entry may grow, shrink, disappear or be renamed many times.
        // Compare its first and last size, not the sum of all writes.
        let mut merged=HashMap::<u64,Change>::new();
        for frame in &rec.frames[start+1..=end] {
            result.partial |= frame.skipped!=0;
            if frame.changes.incomplete {
                result.incomplete=true;
                return result;
            }
            for d in &frame.changes.entries {
                let item=merged.entry(d.id).or_insert_with(||d.clone());
                item.after=d.after;
                item.name=d.name.clone();
            }
        }
        let (left,right)=(slots(a),slots(b));
        for change in merged.into_values() {
            let delta=change.after.unwrap_or(0) as i128-change.before.unwrap_or(0) as i128;
            if delta==0 {continue}
            let row=Row {
                name:change.name.to_string_lossy().into_owned(),before:change.before,
                after:change.after,delta,
                slots:[left.get(&change.id).copied(),right.get(&change.id).copied()],
            };
            if delta>0 {
                result.gains=result.gains.saturating_add(delta as u64);
                result.up.push(row);
            } else {
                result.losses=result.losses.saturating_add((-delta) as u64);
                result.down.push(row);
            }
        }
        for list in [&mut result.up,&mut result.down] {
            list.sort_unstable_by(|a,b| b.delta.abs().cmp(&a.delta.abs()).then(a.name.cmp(&b.name)));
        }
        result.positive=!result.up.is_empty() || result.down.is_empty();
        result.after=result.positive;
        result.pick(0);
        result
    }

    pub fn rows(&self) -> &[Row] { if self.positive {&self.up} else {&self.down} }
    pub fn item(&self) -> Option<&Row> { self.rows().get(self.selected) }
    pub fn anchor(&self) -> Option<usize> {
        let item=self.item()?;
        item.slot(self.after).or_else(||item.slot(!self.after))
    }
    pub fn endpoint(&self) -> usize { if self.after {self.end} else {self.start} }
    pub fn nearest_handle(&self,rec:&Recording,frac:f32)->bool {
        let a=rec.time_fraction(self.start);
        let b=rec.time_fraction(self.end);
        frac>(a+b)*0.5
    }
    fn pick(&mut self, i: usize) {
        if i>=self.rows().len() {return}
        self.selected=i;
        if self.rows()[i].slot(self.after).is_none() && self.rows()[i].slot(!self.after).is_some() {
            self.after=!self.after;
        }
        if i<self.offset || i>=self.offset+ROWS {self.offset=i;}
        self.offset=self.offset.min(self.rows().len().saturating_sub(ROWS));
    }
    pub fn focus_lot(&mut self, slot:usize) {
        for positive in [true,false] {
            let rows=if positive {&self.up} else {&self.down};
            if let Some(i)=rows.iter().position(|r| r.slot(self.after)==Some(slot)) {
                self.positive=positive;
                self.pick(i);
                return;
            }
        }
    }
    fn marker(&mut self,rec:&Recording,end:bool,i:usize) {
        let (a,b)=if end {
            (self.start,i.clamp(self.start+1,rec.frames.len()-1))
        }else{
            (i.min(self.end-1),self.end)
        };
        if (a,b)!=(self.start,self.end) {
            let mut updated=Self::between(rec,a,b);
            updated.after=self.after;
            if (self.positive && !updated.up.is_empty()) || (!self.positive && !updated.down.is_empty()) {
                updated.positive=self.positive;
            }
            *self=updated;
        }
    }
    fn handle(&mut self,rec:&Recording,cmd:Command) {
        match cmd {
            Command::Whole=>*self=Self::between(rec,0,rec.frames.len()-1),
            Command::Spike=>if let Some(i)=rec.spike() {*self=Self::between(rec,i,i+1)},
            Command::Marker(end,q)=>{
                let seconds=rec.frames.last().unwrap().elapsed*q as f32/10000.;
                self.marker(rec,end,rec.nearest(seconds));
            }
            Command::Step(end,by)=>{
                let i=if end {self.end}else{self.start};
                self.marker(rec,end,i.saturating_add_signed(by as isize));
            }
            Command::Side(after)=>self.after=after,
            Command::Gains(positive)=>{
                self.positive=positive;
                self.offset=0;
                self.selected=0;
                self.pick(0);
            }
            Command::Pick(i)=>self.pick(i),
            Command::Scroll(by)=>{
                let last=self.rows().len().saturating_sub(ROWS);
                self.offset=self.offset.saturating_add_signed(by as isize).min(last);
            }
        }
    }
    fn apply(&self, rec:&Recording, view:&mut View) {
        let s=&rec.frames[self.endpoint()];
        view.at(rec,s.tick,true);
        view.finale=None;
        view.shot=None;
        view.star=None;
        view.selected=self.item().and_then(|r|r.slot(self.after));
        // Reserve stable plots at both endpoints. Unchanged buildings are
        // dimmed by the renderer; no synthetic building is added for a deletion.
        let mut emphasis=vec![0;s.plots.len()];
        view.signs.clear();
        for row in self.up.iter().chain(&self.down) {
            if let Some(i)=row.slot(self.after) {
                emphasis[i]=if row.delta>0 {1}else{-1};
                if view.signs.len()<8 {view.signs.push(i);}
            }
        }
        view.emphasis=Some(emphasis);
    }
}

impl Session {
    pub fn analysis(&self) -> Option<&Analysis> {self.player.as_ref()?.analysis.as_ref()}
    pub fn analyze_seconds(&mut self, start: f32, end: f32) -> bool {
        if !self.recording().ready() || !start.is_finite() || !end.is_finite() || start<0. || start>=end {
            return false
        }
        let rec=self.recording();
        if end>rec.frames.last().unwrap().elapsed+0.001 {return false}
        let (a,b)=(rec.nearest(start),rec.nearest(end));
        if a==b {return false}
        self.begin_analysis(a,b)
    }
    pub fn analyze(&mut self) -> bool {
        let len=self.recording().frames.len();
        len>=2 && self.begin_analysis(0,len-1)
    }
    fn begin_analysis(&mut self,a:usize,b:usize) -> bool {
        if self.player.is_none() && !self.replay() {return false}
        let p=self.player.as_mut().unwrap();
        p.playing=false;
        p.lead=0.;
        p.demo_tail=None;
        self.view.preview=None;
        let analysis=Analysis::between(&p.recording,a,b);
        analysis.apply(&p.recording,&mut self.view);
        p.analysis=Some(analysis);
        true
    }
    pub fn edit_analysis(&mut self,cmd:Command) {
        if let Some(p)=&mut self.player {
            if let Some(a)=&mut p.analysis {
                a.handle(&p.recording,cmd);
                if !matches!(cmd,Command::Scroll(_)) {a.apply(&p.recording,&mut self.view);}
            }
        }
    }
    pub fn select_lot(&mut self, i:usize) {
        if let Some(p)=&mut self.player {
            if let Some(a)=&mut p.analysis {
                a.focus_lot(i);
                a.apply(&p.recording,&mut self.view);
            }
        }
    }
    pub fn end_analysis(&mut self) {
        if let Some(p)=&mut self.player {
            if let Some(a)=p.analysis.take() {
                p.tick=p.recording.frames[a.endpoint()].tick;
                self.view.selected=None;
                self.view.at(&p.recording,p.tick,true);
            }
        }
    }
}
