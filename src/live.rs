//! A live capture is independent of the explorer's Tree. Neither a recording
//! nor the temporary geometry used for playback can become a cleanup plan.
use crate::{
    camera::Camera, city::{self, Growth, Map, World, LIMIT}, clip, draw::{Art, Pt, W, H},
    gpu::Gpu, mood, scan::{self, Id, Node, Tree}, watcher,
};
use std::{
    collections::HashMap, ffi::OsString, io::Write, path::PathBuf,
    sync::Arc, time::Instant,
};

const MAX_SAMPLES: usize = 1200;
mod ledger;
mod demo;
mod scenarios;
mod tour;
pub use scenarios::Scenario;
pub mod analysis;
pub const PANEL: f32 = 468.;
const SPEEDS: [f32; 7] = [0.25, 0.5, 1., 2., 4., 8., 16.];
const DEMO_SPEEDS: [f32; 5] = [0.5, 1., 1.5, 2., 4.];
const DEMO_NORMAL:usize=1;
const DEMO_HOLD:f32=4.;
/// Seconds a replay takes to build what was there before the recording.
const OPENING: f32 = 2.6;

/// A relative scale would make the largest download its final height at
/// the first byte. Use an absolute log scale, independent of other files.
/// npm creates every package folder before it writes to any of them, so an
/// empty item stays a marked plot and gets its ground floor with the first byte.
fn tower(bytes: u64) -> f32 {
    if bytes == 0 { return 0. }
    (1.0 + 0.77 * (1.0 + bytes as f64 / 6000.).log2()).min(21.) as f32
}

#[derive(Clone)]
struct Parcel {
    name: Arc<OsString>,
    bytes: u64,
    dir: bool,
    cache: u8,
    // Anonymous videos strip all names, but still distinguish a replacement.
    generation: u64,
    /// Measured at session start, even if this entry was outside the map.
    baseline: u64,
}

#[derive(Clone)]
pub struct Sample {
    pub elapsed: f32,
    // Playback compresses idle gaps but preserves actual sample timestamps.
    tick: f32,
    pub total: u64,
    pub files: u32,
    pub skipped: u32,
    pub count: usize,
    plots: Vec<Option<Parcel>>,
    pub recent: Vec<usize>,
    /// The recent change worth looking at. Not a lock file after 500 MB of packages.
    lead: Option<usize>,
    changes: ledger::Changes,
}

fn largest(s: &Sample) -> Vec<usize> {
    let mut lots:Vec<_>=s.plots.iter().enumerate().filter_map(|(i,p)|Some((p.as_ref()?.bytes,i))).collect();
    lots.sort_unstable_by(|a,b|b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    lots.into_iter().take(8).map(|(_,i)|i).collect()
}

#[derive(Clone, Default)]
pub struct Recording {
    pub frames: Vec<Arc<Sample>>,
    pub peak: u64,
    /// Demos retain their original clock and framing even in anonymous clips.
    pub(crate) scenario:Option<Scenario>,
}

impl Recording {
    pub fn ready(&self) -> bool { self.frames.len() >= 2 }
    pub fn duration(&self) -> f32 { self.frames.last().map_or(0., |s| s.tick) }
    pub fn movie_duration(&self,speed:f32)->f32 {
        if self.scenario.is_some() {self.duration()} else {(self.duration()/speed).clamp(4.,15.)}
    }
    pub fn export_tail(&self,preview:bool)->f32 {
        if !preview {1.} else if self.scenario.is_some() {DEMO_HOLD+crate::fx::LENGTH+0.7} else {5.}
    }
    fn preview_time(&self,finished_for:f32)->Option<f32>{
        let (delay,scale)=if self.scenario.is_some(){(DEMO_HOLD,1.)}else{(0.65,2.1)};
        (finished_for>=delay).then_some((finished_for-delay)*scale)
    }
    pub fn baseline(&self) -> u64 { self.frames.first().map_or(0, |s| s.total) }
    /// Every replay starts on empty land. Content that was there before the
    /// recording is built first. An empty folder needs no such opening.
    pub fn opening(&self) -> f32 { if self.baseline() == 0 { 0. } else { OPENING } }
    /// Visible lots that grew during this capture, and by how many bytes.
    fn growth(&self) -> Vec<(usize,u64)> {
        let Some(last)=self.frames.last() else { return vec![] };
        last.plots.iter().enumerate().filter_map(|(i,plot)| {
            let p=plot.as_ref()?;
            (p.bytes>p.baseline).then(||(i,p.bytes-p.baseline))
        }).collect()
    }
    // Only these lots participate in the simulated demolition.
    // This is a visual effect, never a set of filesystem paths.
    fn grown(&self) -> Vec<Id> {
        self.growth().into_iter().map(|(i,_)|i as Id+1).collect()
    }
    /// Where the camera stands once a replay is over: the middle of everything
    /// that grew, and a zoom that fits it. The last file to change is often a
    /// small one at the edge of the city. npm ends with .package-lock.json.
    fn finale(&self) -> Option<(Pt,f32)> {
        let lots:Vec<Pt>=self.growth().into_iter().map(|(i,_)|city::grid(i)).collect();
        if lots.is_empty() {return None}
        let span=|axis:fn(&Pt)->f32| {
            let (low,high)=lots.iter().map(axis).fold((f32::MAX,f32::MIN),|(a,b),v|(a.min(v),b.max(v)));
            ((low+high)*0.5,(high-low)*0.5+6.)
        };
        let ((x,w),(y,h))=(span(|p|p.0),span(|p|p.1));
        Some(((x,y),(420./w.max(h)).clamp(5.,20.5)))
    }
    /// The eight largest items at the end carry signs, so they never change hands.
    fn signs(&self) -> Vec<usize> {
        let Some(last)=self.frames.last() else { return vec![] };
        largest(last)
    }
    /// Size of a sample relative to the largest one.
    fn share(&self, sample: &Sample) -> f32 {
        (sample.total as f64 / self.peak.max(1) as f64) as f32
    }
    pub fn fraction(&self, sample: &Sample) -> f32 {
        sample.tick / self.duration().max(0.001)
    }
    fn index(&self, tick: f32) -> usize {
        self.frames.partition_point(|s| s.tick <= tick).saturating_sub(1)
    }
    fn push(&mut self, mut sample: Sample) {
        if self.scenario.is_some() {
            sample.tick=sample.elapsed;
        }else if let Some(last) = self.frames.last() {
            sample.tick = last.tick + (sample.elapsed - last.elapsed).clamp(0.25, 2.);
        }
        self.peak = self.peak.max(sample.total);
        // Keep the first frame and thin old measurements before sacrificing
        // recent detail. A replay already opened owns its own frozen sequence.
        if self.frames.len() >= MAX_SAMPLES {
            for i in (1..MAX_SAMPLES/2).step_by(2) {
                let merged=self.frames[i].changes.followed_by(&self.frames[i+1].changes);
                Arc::make_mut(&mut self.frames[i+1]).changes=merged;
            }
            let mut i = 0;
            self.frames.retain(|_| {
                let keep = i >= MAX_SAMPLES / 2 || i % 2 == 0;
                i += 1;
                keep
            });
        }
        self.frames.push(Arc::new(sample));
    }

    /// Remove names before passing a recording to the encoder thread.
    pub fn anonymous(&self) -> Self {
        let blank = Arc::new(OsString::new());
        let frames = self.frames.iter().map(|s| {
            let plots = s.plots.iter().map(|p| p.as_ref().map(|p| Parcel {
                name: blank.clone(), ..p.clone()
            })).collect();
            Arc::new(Sample {
                plots, recent: s.recent.clone(), elapsed: s.elapsed, tick: s.tick,
                total: s.total, files: s.files, skipped: s.skipped, count: s.count, lead: s.lead,
                changes:ledger::Changes::default(),
            })
        }).collect();
        Self { frames, peak: self.peak, scenario:self.scenario }
    }
}

#[derive(Default)]
struct Capture {
    first: Option<Instant>,
    index: ledger::Index,
    recording: Recording,
}

impl Capture {
    fn append(&mut self, tree: Tree, when: Instant) {
        self.push_measurement(tree,when,false);
    }

    fn push_measurement(&mut self, tree:Tree, when:Instant, retain_unchanged:bool) {
        let elapsed = when.saturating_duration_since(*self.first.get_or_insert(when)).as_secs_f32();
        let root = tree.at(0);
        let last = self.recording.frames.last();
        let (changes, deltas) = self.index.update(&tree, last.is_none());
        if !retain_unchanged && last.is_some_and(|s| s.total==root.bytes && s.files==root.files && s.skipped==root.skipped)
            && changes.entries.is_empty() && !changes.incomplete {return}
        let mut old = HashMap::new();
        if let Some(s) = last {
            for (i, plot) in s.plots.iter().enumerate() {
                if let Some(p) = plot { old.insert(p.generation, i); }
            }
        }
        let count = root.children().len();
        let mut candidates = Vec::with_capacity(count);
        for id in root.children() {
            let n = tree.at(id);
            let key=self.index.get(&n.name).generation;
            let delta=deltas.get(&key);
            candidates.push((id, delta.is_some(), delta.copied().unwrap_or(0), old.contains_key(&key)));
        }
        // Changes take precedence over large static files, even in a full
        // Downloads directory. Unchanged residents keep their existing lots.
        let cmp = |a: &(Id,bool,u64,bool), b: &(Id,bool,u64,bool)| {
            let (x,y) = (tree.at(a.0),tree.at(b.0));
            (b.1,b.2,b.3,y.bytes).cmp(&(a.1,a.2,a.3,x.bytes)).then_with(|| x.name.cmp(&y.name))
        };
        if candidates.len() > LIMIT {
            candidates.select_nth_unstable_by(LIMIT, cmp);
            candidates.truncate(LIMIT);
        }
        candidates.sort_unstable_by(cmp);
        let mut plots = vec![None; last.map_or(0, |s| s.plots.len())];
        let mut assignments = Vec::new();
        for &(id, changed, _, _) in &candidates {
            let n = tree.at(id);
            let p=self.index.get(&n.name);
            let slot = old.get(&p.generation).map(|&i| {
                plots[i] = Some(p.clone());
                i
            });
            assignments.push((id,changed,slot));
        }
        let mut recent = Vec::new();
        for (id, changed, slot) in assignments {
            let n = tree.at(id);
            let i = slot.unwrap_or_else(|| {
                let i = plots.iter().position(Option::is_none).unwrap_or(plots.len());
                if i == plots.len() { plots.push(None); }
                plots[i] = Some(self.index.get(&n.name).clone());
                i
            });
            if changed { recent.push(i); }
        }
        if let Some(s) = last {
            for &i in &s.recent {
                if recent.len() >= 5 { break }
                if !recent.contains(&i) && plots[i].as_ref().is_some_and(|p|
                    s.plots[i].as_ref().is_some_and(|q| q.generation == p.generation)) {
                    recent.push(i);
                }
            }
        }
        recent.truncate(5);
        let floor=last.map_or(0,|_|root.bytes.abs_diff(self.recording.baseline()))/1000;
        let lead=recent.iter().copied().find(|&i|plots[i].as_ref().is_some_and(|p|p.bytes>=floor))
            .or(recent.first().copied());
        self.recording.push(Sample {
            elapsed, tick:0., total:root.bytes, files:root.files, skipped:root.skipped,
            count, plots, recent, lead, changes
        });
    }
}

/// Display-only projection. Nodes are allocated only on sample transitions.
/// Frame-rate interpolation affects geometry, never byte counts or labels.
#[derive(Default)]
pub struct View {
    pub(crate) shot:Option<tour::Shot>,
    pub tree: Tree,
    pub ids: Vec<Id>,
    heights: Vec<f32>,
    target: Vec<f32>,
    entering: Vec<Option<city::Class>>,
    /// Share of the surrounding land a replay has not built up yet. 0 when live.
    vacant: f32,
    /// While a replay opens, the share of the starting size built so far.
    pub founding: Option<f32>,
    pub sample: Option<Arc<Sample>>,
    /// Set once a replay has reached its end: where the camera stands, and the
    /// item that grew the most.
    pub finale: Option<(Pt,f32)>,
    star: Option<usize>,
    signs: Vec<usize>,
    emphasis: Option<Vec<i8>>,
    pub selected: Option<usize>,
    preview: Option<(Vec<Id>,f32)>,
}

impl View {
    pub fn previewing(&self) -> bool { self.preview.is_some() }
    pub fn focus(&self) -> Option<usize> {
        if self.emphasis.is_some() {return self.selected}
        if self.shot.is_some(){return self.selected.or(self.star)}
        self.selected.or(self.star).or_else(|| self.sample.as_ref()?.lead)
            .or_else(|| self.ids.iter().position(|&id| id != 0))
    }
    fn set(&mut self, s: &Arc<Sample>, instantly: bool) {
        self.shot=None;
        self.emphasis=None;
        self.entering.clear();
        self.vacant = 0.;
        self.founding = None;
        self.finale = None;
        self.star = None;
        self.signs = largest(s);
        if self.sample.as_ref().is_some_and(|old| Arc::ptr_eq(old,s)) { return }
        if self.selected.is_some_and(|i|i>=s.plots.len()) { self.selected=None; }
        self.tree.historical = true;
        self.tree.nodes.clear();
        self.ids.clear();
        self.target.clear();
        self.heights.resize(s.plots.len(), 0.);
        for (i,p) in s.plots.iter().enumerate() {
            let prev = self.sample.as_ref().and_then(|f| f.plots.get(i)).and_then(Option::as_ref);
            let same = p.as_ref().zip(prev).is_some_and(|(p,q)|p.generation==q.generation);
            if !same {
                self.heights[i] = 0.;
                if self.selected == Some(i) { self.selected = None; }
            }
            if let Some(p) = p {
                // In this view a nonzero id is always its plot index + 1.
                self.ids.push(i as Id + 1);
                self.target.push(tower(p.bytes));
            } else {
                self.ids.push(0);
                self.target.push(0.);
            }
        }
        let empty = || Node {
            name: OsString::new(), bytes:0, attr:0, cache:0, modified:0, accessed:0,
            guarded:true, parent:0, sig:0, skipped:0, start:0, end:0, files:0,
        };
        self.tree.nodes.push(Node { bytes:s.total, files:s.files, skipped:s.skipped, ..empty() });
        self.tree.nodes.extend(s.plots.iter().map(|p| match p {
            Some(p) => Node { name:(*p.name).clone(), bytes:p.bytes, attr:if p.dir{16}else{0}, cache:p.cache, ..empty() },
            None => empty(),
        }));
        if instantly { self.heights.clone_from(&self.target); }
        self.sample = Some(s.clone());
    }
    fn animate(&mut self, dt: f32, calm: bool) {
        for (h, target) in self.heights.iter_mut().zip(&self.target) {
            *h += (target - *h) * (1. - (-8. * dt).exp());
            if calm || (*h - target).abs() < 0.001 { *h = *target; }
        }
    }
    fn at(&mut self, rec: &Recording, tick: f32, calm: bool) {
        let i = rec.index(tick);
        let s = &rec.frames[i];
        self.set(s, true);
        self.heights.clone_from(&self.target);
        self.shot=rec.shot(tick);
        if let Some(shot)=self.shot {
            self.star=shot.focus;
            for (height,plot) in self.heights.iter_mut().zip(&s.plots) {
                *height=plot.as_ref().map_or(0.,|p|rec.height(p.bytes));
            }
        }
        for (k,(id,p)) in self.ids.iter_mut().zip(&s.plots).enumerate() {
            *id = if p.is_some() { k as Id + 1 } else { 0 };
        }
        // Reserve every lot this recording will use, so the island keeps its
        // size and the first building rises from empty land. Slots are never
        // removed, which makes the last sample the longest.
        self.entering.resize(rec.frames.last().map_or(0, |f| f.plots.len()), None);
        self.vacant = 1. - rec.share(s);
        self.signs = rec.signs();
        if tick >= rec.duration() {
            self.finale = rec.finale();
            self.star = rec.growth().into_iter().max_by_key(|g|g.1).map(|g|g.0);
        }
        if calm { return }
        if let Some(next) = rec.frames.get(i+1) {
            // Only changes are sampled, so a long gap means the disk was idle.
            // Hold the scene and let it grow just before the next measurement.
            let rise = (next.tick-s.tick).min(1.2);
            let fraction=((tick-next.tick+rise)/rise).clamp(0.,1.);
            let blend=if matches!(rec.scenario,Some(Scenario::Game|Scenario::Zip)){fraction}else{city::smooth(fraction)};
            if blend == 0. {return}
            self.vacant += (rec.share(s) - rec.share(next)) * blend;
            self.heights.resize(next.plots.len().max(s.plots.len()),0.);
            for (k,h) in self.heights.iter_mut().enumerate() {
                let prev=s.plots.get(k).and_then(Option::as_ref);
                let after=next.plots.get(k).and_then(Option::as_ref);
                let grow=match (prev,after) {
                    (Some(p),Some(q)) if p.generation==q.generation=>{
                        *h += (rec.height(q.bytes)-*h)*blend;
                        continue
                    }
                    // In a full city a newcomer takes over a lot. The old
                    // building comes down before the new one starts to rise.
                    (Some(_),Some(_)) if blend<0.5=>{*h *= 1.-2.*blend;continue}
                    (Some(_),Some(_))=>{self.ids[k]=0;2.*blend-1.}
                    (Some(_),None)=>{*h *= 1.-blend;continue}
                    _=>blend,
                };
                if let Some(q)=after {
                    // Keep incoming geometry separate from selectable
                    // measurements. No fictitious byte count or filename.
                    self.entering[k]=Some(if q.cache!=0 {city::Class::Cache}
                        else if q.dir {city::Class::Folder}else{city::Class::File});
                    *h=rec.height(q.bytes)*grow;
                }
            }
        }
    }
    /// The opening of a replay, with `lead` seconds to go: empty land, then the
    /// city that was there before rises in a wave from the centre. Only geometry
    /// moves. The sample keeps its measured sizes.
    fn open(&mut self, rec: &Recording, lead: f32, calm: bool) {
        self.at(rec, 0., calm);
        if lead <= 0. {return}
        let t = if calm {0.} else {OPENING-lead};
        self.founding = Some(city::smooth((t-0.4)/(OPENING-0.8)));
        for (i,h) in self.heights.iter_mut().enumerate() {
            let (x,y) = city::grid(i);
            let start = 0.4+(x*x+y*y).sqrt()/120.+city::rnd(i as u32)*0.15;
            *h *= city::smooth(t-start);
            if t <= start { self.ids[i]=0; }
        }
        self.vacant = 1.-(1.-self.vacant)*city::smooth((t-0.9)/(OPENING-0.9));
    }
    pub fn draw(&self, world: &mut World, cam: Camera, dims: Pt, time: f32, hour: f32, low: f32) {
        let selection = self.focus().map_or(0, |i| i as Id + 1);
        let removed=self.preview.as_ref().map_or(&[][..],|(ids,_)|ids.as_slice());
        let preview=self.preview.as_ref().map(|(_,t)|*t);
        world.draw_growth(Map {
            tree:&self.tree, items:&self.ids, selection, hover:None, baseline:0,
            removed, revived:&[], since:0., preview, time, cam, view:dims,
            rise:9., mood:mood::at(hour), low, shift:0.22,
        }, Growth {heights:&self.heights, entering:&self.entering, vacant:self.vacant,
            signs:Some(&self.signs),emphasis:self.emphasis.as_deref()});
    }
}

struct Playback {
    recording: Recording,
    tick: f32,
    playing: bool,
    speed: usize,
    /// Seconds left of the opening.
    lead: f32,
    /// Only a hands-off demo adds the simulated ending automatically.
    demo_tail: Option<f32>,
    analysis: Option<analysis::Analysis>,
}

pub struct Session {
    pub root: PathBuf,
    pub demo: bool,
    pub view: View,
    pub error: Option<String>,
    watcher: Option<watcher::Watcher>,
    workers: usize,
    capture: Capture,
    player: Option<Playback>,
}

impl Session {
    /// Two actual scan dates are always two measurements, even with no change.
    /// A missing top-512 entry is not evidence that it was created or removed.
    pub fn saved_pair(first:(Tree,bool),last:(Tree,bool))->Option<Self> {
        let ((before,full_a),(after,full_b))=(first,last);
        if !before.historical || !after.historical || before.root!=after.root ||
            before.as_of>after.as_of || before.nodes.is_empty() || after.nodes.is_empty() {return None}
        let root=before.root.clone();
        let gap=std::time::Duration::from_secs((after.as_of-before.as_of).max(1));
        let start=Instant::now();
        let mut capture=Capture::default();
        let partial=!full_a || !full_b;
        let mut common=std::collections::HashSet::new();
        if partial {
            // A suffix-based download rename cannot prove identity when
            // either snapshot omitted entries. Only use shared, readable names.
            let names: std::collections::HashSet<_>=before.nodes[1..].iter()
                .filter(|n|n.skipped==0).map(|n|&n.name).collect();
            for n in &after.nodes[1..] {
                if n.skipped==0 && names.contains(&n.name) {common.insert(n.name.clone());}
            }
        }
        capture.push_measurement(before,start,true);
        capture.push_measurement(after,start.checked_add(gap)?,true);
        if partial {
            let frame=Arc::make_mut(&mut capture.recording.frames[1]);
            frame.changes.entries.retain(|d| d.before.is_some() && d.after.is_some() &&
                common.contains(d.name.as_ref()));
        }
        let mut session=Self{root,demo:false,watcher:None,workers:1,capture,player:None,
            error:None,view:View::default()};
        if !session.analyze() {return None}
        if partial {
            session.player.as_mut()?.analysis.as_mut()?.partial=true;
        }
        Some(session)
    }

    pub fn start(root: PathBuf, workers: usize) -> Self {
        let watcher = Some(watcher::start(root.clone(), workers));
        Self { root, demo:false, watcher, workers, error:None, capture:Capture::default(), player:None, view:View::default() }
    }
    pub fn recording(&self) -> &Recording {
        self.player.as_ref().map_or(&self.capture.recording, |p| &p.recording)
    }
    pub fn replaying(&self) -> bool { self.player.is_some() }
    pub fn playing(&self) -> bool { self.player.as_ref().is_some_and(|p|p.playing) }
    pub fn elapsed(&self) -> f32 {
        if let Some(p)=self.player.as_ref().filter(|p|self.demo&&p.analysis.is_none()){
            return p.tick
        }
        if self.watcher.is_some() && self.player.is_none() {
            self.capture.first.map_or(0.,|t|t.elapsed().as_secs_f32())
        }else{self.view.sample.as_ref().map_or(0.,|s|s.elapsed)}
    }
    fn speeds(&self)->&'static [f32]{if self.demo{&DEMO_SPEEDS}else{&SPEEDS}}
    pub fn speed(&self) -> f32 { self.player.as_ref().map_or(1.,|p|self.speeds()[p.speed]) }
    pub fn countdown(&self)->Option<u32>{
        let p=self.player.as_ref()?;
        if p.playing || p.tick<p.recording.duration(){return None}
        p.demo_tail.map(|seconds|seconds.ceil() as u32)
    }
    pub fn fraction(&self) -> f32 {
        self.player.as_ref().map_or(1.,|p|p.tick/p.recording.duration())
    }
    pub fn poll(&mut self) -> bool {
        let Some((at, result)) = self.watcher.as_ref().and_then(|w|w.poll()) else {return false};
        match result {
            Ok(tree) => {
                self.capture.append(tree, at);
                if self.player.is_none() {
                    self.view.set(self.capture.recording.frames.last().unwrap(), false);
                }
            }
            Err(e) => { self.error = Some(e); self.watcher = None; }
        }
        true
    }
    pub fn replay(&mut self) -> bool {
        if !self.capture.recording.ready() {return false}
        let recording = self.capture.recording.clone();
        let speed=if self.demo {DEMO_NORMAL}
            else if recording.duration()<2. {0}
            else if recording.duration()<4. {1}
            else {SPEEDS.iter().position(|&rate| recording.duration()/rate<=16.).unwrap_or(SPEEDS.len()-1).max(2)};
        self.view.preview=None;
        self.view.selected=None;
        let lead=recording.opening();
        self.view.open(&recording, lead, false);
        self.player=Some(Playback {recording, tick:0., playing:true, speed, lead, demo_tail:self.demo.then_some(DEMO_HOLD),analysis:None});
        true
    }
    pub fn back(&mut self) {
        self.view.preview=None;
        self.player=None;
        self.view.selected=None;
        if let Some(last)=self.capture.recording.frames.last() { self.view.set(last,true); }
        self.view.heights.clone_from(&self.view.target);
    }
    pub fn toggle(&mut self) {
        self.view.preview=None;
        if let Some(p)=&mut self.player {
            // Playing from either end builds the city from empty land again.
            if !p.playing && p.lead==0. && (p.tick==0. || p.tick >= p.recording.duration()) {
                p.tick=0.;
                p.lead=p.recording.opening();
                if self.demo{p.speed=DEMO_NORMAL;}
                p.demo_tail=self.demo.then_some(DEMO_HOLD);
            }
            p.playing = !p.playing;
        }
    }
    pub fn cycle_speed(&mut self) {
        let n=self.speeds().len();
        if let Some(p)=&mut self.player {p.speed=(p.speed+1)%n;}
    }
    pub fn seek(&mut self, fraction:f32, calm:bool) {
        self.view.preview=None;
        if self.player.is_none() && !self.replay() {return}
        let p=self.player.as_mut().unwrap();
        p.playing=false;
        p.demo_tail=None;
        p.lead=0.;
        p.tick=p.recording.duration()*fraction.clamp(0.,1.);
        self.view.at(&p.recording,p.tick,calm);
    }
    /// Drive the same UI and camera as interactive playback during --movie.
    pub fn movie_time(&mut self, seconds:f32, duration:f32, preview:bool) {
        let played=seconds-self.recording().opening();
        self.seek(played/duration,false);
        if let Some(p)=&mut self.player {
            p.playing=played<duration;
            p.lead=(-played).max(0.);
            if p.lead>0. {self.view.open(&p.recording,p.lead,false);}
        }
        if preview && self.can_preview() {
            if let Some(t)=self.recording().preview_time(played-duration){
                self.view.preview=Some((self.recording().grown(),t));
            }
        }
    }
    pub fn advance(&mut self, dt:f32, calm:bool) {
        if let Some((_,t))=&mut self.view.preview { *t+=dt; }
        let speed=self.speed();
        if let Some(p)=&mut self.player {
            let mut wall=dt;
            if p.playing && p.lead>0. {
                wall=(dt-p.lead).max(0.);
                p.lead=(p.lead-dt).max(0.);
                self.view.open(&p.recording,p.lead,calm);
                if wall==0. {return}
            }
            if p.playing {
                let end=p.recording.duration();
                let left=(end-p.tick)/speed;
                p.tick=if wall>=left {end} else {(p.tick+wall*speed).min(end)};
                p.playing=p.tick<end;
                self.view.at(&p.recording,p.tick,calm);
                // Only the part of this frame after the final measurement
                // counts towards the real-time pause, regardless of speed.
                wall=(wall-left).max(0.);
            }
            if !p.playing && p.tick>=p.recording.duration() && !calm {
                if let Some(wait)=&mut p.demo_tail {
                    *wait-=wall;
                    if *wait<=0. {
                        let elapsed=-*wait;
                        p.demo_tail=None;
                        self.view.preview=Some((p.recording.grown(),elapsed));
                    }
                }
            }
        } else { self.view.animate(dt,calm); }
    }
    pub fn can_preview(&self) -> bool {
        self.replaying() && self.fraction()>=1. && !self.recording().grown().is_empty()
    }
    pub fn toggle_preview(&mut self) {
        if let Some(p)=&mut self.player { p.demo_tail=None; }
        if self.view.preview.take().is_none() && self.can_preview() {
            self.view.preview=Some((self.recording().grown(),0.));
        }
    }
    pub fn preview_moving(&self) -> bool {
        self.view.preview.as_ref().is_some_and(|(_,t)|*t<crate::fx::LENGTH+1.)
    }
}

pub fn seconds(args: &[String], default: f32) -> Result<f32,String> {
    match args.iter().find_map(|s|s.strip_prefix("--seconds=")) {
        Some(s) => s.parse::<f32>().ok().filter(|v| (0.25..=3600.).contains(v))
            .ok_or_else(|| tr!(BadTime).into()),
        None => Ok(default),
    }
}

/// Headless recording starts the clock once the baseline is available. Drop
/// the watcher before encoding, so output cannot feed back into the capture.
pub fn wait_for_capture(session: &mut Session, seconds: f32) -> Result<(),String> {
    let start = Instant::now();
    loop {
        session.poll();
        if let Some(error) = &session.error {return Err(error.clone())}
        match session.capture.first {
            Some(at) if at.elapsed().as_secs_f32() >= seconds => break,
            None if start.elapsed().as_secs() > 300 => return Err(tr!(LiveError).into()),
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
    session.watcher=None;
    if seconds>0. {
        let last=watcher::final_sample(&session.root,session.workers)?;
        session.capture.append(last,Instant::now());
        session.view.set(session.capture.recording.frames.last().unwrap(),true);
    }
    session.view.animate(1.,true);
    Ok(())
}

// The source label is independent of file names and of the optional
// demolition. Keep it visible throughout a shared anonymous video.
fn clip_source(rec:&Recording)->String {
    match rec.scenario {
        Some(kind)=>format!("{}  ·  {}",kind.title(),kind.source()),
        None=>tr!(BuildReplay).to_owned(),
    }
}

pub fn write_clip(rec: &Recording, include_preview: bool, mut out: impl Write) -> Result<(),String> {
    if !rec.ready() {return Err(tr!(LiveNoData).into())}
    let mut gpu = pollster::block_on(Gpu::new(Default::default(),clip::WIDTH,clip::HEIGHT,false,0))?;
    let dims = Art::fit(clip::WIDTH,clip::HEIGHT);
    let mut world = World::default();
    world.pixel_scale=dims.2;
    let mut view=View::default();
    let duration=if rec.scenario.is_some() {rec.duration()}else{rec.duration().clamp(5.,14.)};
    let opening=rec.opening();
    let mint=0x65f7cc;
    let mut follow=(0.,0.);
    let mut zoom=20.5;
    let include_preview=include_preview && !rec.grown().is_empty();
    let tail=rec.export_tail(include_preview);
    let source=clip_source(rec);
    let source_size=25f32.min(670./gpu.art.width(&source,1.).max(1.));
    let badge_width=(206.+gpu.art.width(&source,source_size)).max(426.);
    for i in 0..((opening+duration+tail)*clip::FPS as f32) as u32 {
        let time=i as f32/clip::FPS as f32;
        let t=time-opening;
        let progress=(t/duration).clamp(0.,1.);
        view.at(rec,rec.duration()*progress,false);
        if t<0. {view.open(rec,-t,false);}
        if include_preview {
            if let Some(elapsed)=rec.preview_time(t-duration){
                let preview=view.preview.get_or_insert_with(||(rec.grown(),0.));
                preview.1=elapsed;
            }
        }
        let sample=view.sample.as_ref().unwrap();
        let k=view.focus().unwrap_or(0);
        let (goal,scale,angle,rate)=if let Some(shot)=view.shot{
            (shot.target,shot.zoom,shot.angle,1.-(-2.2/clip::FPS as f32).exp())
        }else{
            let (goal,scale)=view.finale.unwrap_or((city::grid(k),20.5));
            (goal,scale,0.22+progress*0.42,0.22)
        };
        follow.0+=(goal.0-follow.0)*rate;
        follow.1+=(goal.1-follow.1)*rate;
        zoom+=(scale-zoom)*if view.shot.is_some(){rate}else{0.18};
        let cam=Camera{cx:1030.,cy:587.,x:follow.0,y:follow.1,zoom,pitch:0.58,angle};
        view.draw(&mut world,cam,(W,H),time,19.3,0.);
        let art=&mut gpu.art;
        art.begin(dims);
        // An anonymous recording has no names left to show. See anonymous().
        if let Some(&id)=view.ids.get(k).filter(|&&id|id!=0&&view.founding.is_none()) {
            let item=view.tree.at(id);
            // A folder that is still empty while its building rises would read "0 B".
            let shown=!item.name.is_empty() && item.bytes>0;
            if let Some(&(_,at))=world.labels.iter().find(|l|l.0==id&&shown) {
                crate::ui::callout(art,[30.,112.,W-30.,640.],at,&item.title(),&scan::size(item.bytes),27.,mint);
            }
        }
        art.glass(30.,32.,badge_width,64.,16.,0x071325,0.93);
        art.label(54.,74.,29.,mint,"DiskSpire");
        art.label(212.,74.,source_size,0xffffff,&source);
        if view.previewing() {
            let msg=tr!(Simulation);
            let size=23f32.min((W-badge_width-130.)/art.width(msg,1.).max(1.));
            let width=art.width(msg,size)+50.;
            art.glass(W-width-30.,32.,width,64.,16.,0x071325,0.93);
            art.label(W-width-5.,74.,size,0xffca79,msg);
        }
        art.glass(30.,663.,508.,238.,20.,0x071325,0.93);
        let caption=if view.founding.is_some(){tr!(InitialState)}else{tr!(LiveTotal)};
        let clock=if rec.scenario.is_some(){t.clamp(0.,duration)}else{sample.elapsed};
        art.label(56.,713.,25.,0xffffff,&format!("{}  ·  {}",caption,duration_label(clock)));
        art.label(52.,794.,74.,mint,&scan::size(sample.total));
        art.label(56.,842.,24.,0xcfe0f5,&msg!(FileCount,crate::ui::num(sample.files as u64)));
        art.round(56.,865.,448.,7.,3.,0x395265,1.);
        art.round(56.,865.,(448.*progress).max(5.),7.,3.,mint,1.);
        if !gpu.render(&mut world)? {return Err(tr!(NoFrame).into())}
        let mut result=Ok(());
        gpu.capture(|data| if result.is_ok() {result=out.write_all(data)});
        result.map_err(|e|e.to_string())?;
    }
    Ok(())
}

pub fn duration_label(seconds:f32)->String {
    let deci=(seconds*10.).round() as u64;
    crate::lang::decimal(&format!("{:02}:{:02}.{}",deci/600,(deci/10)%60,deci%10))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn clip_source_survives_anonymization_and_discloses_simulations(){
        let prior=crate::lang::selected();
        for language in 0..crate::lang::CODES.len(){
            crate::lang::set(language);
            for kind in Scenario::ALL {
                let rec=Recording{scenario:Some(kind),..Default::default()};
                let label=clip_source(&rec.anonymous());
                assert_eq!(label,clip_source(&rec));
                assert!(label.contains(kind.title()));
                assert!(label.contains(if kind==Scenario::Npm{tr!(DemoRecorded)}else{tr!(DemoSim)}));
            }
            assert_eq!(clip_source(&Recording::default()),tr!(BuildReplay));
        }
        crate::lang::set(prior);
    }

    fn snapshot(items: &[(&str,u64)]) -> Tree {
        let mut tree=Tree {historical:true,..Tree::default()};
        let mut node=Node{
            name:"root".into(),parent:0,start:1,end:items.len() as u32+1,bytes:items.iter().map(|p|p.1).sum(),
            files:items.len() as u32,attr:16,modified:0,accessed:0,sig:0,skipped:0,cache:0,guarded:true
        };
        tree.nodes.push(node.clone());
        node.start=0;
        node.end=0;
        for &(name,bytes) in items {
            node.name=name.into();
            node.bytes=bytes;
            node.cache=scan::kind(&node.name);
            tree.nodes.push(node.clone());
        }
        tree
    }
    fn test_session()->Session {
        Session{root:"example".into(),demo:false,watcher:None,workers:1,view:View::default(),capture:Capture::default(),player:None,error:None}
    }

    #[test]
    fn growth_never_rescales_neighbors_or_moves_a_tracked_name() {
        let mut c=Capture::default();
        let now=Instant::now();
        c.append(snapshot(&[("a",50000),("b",4000)]),now);
        c.append(snapshot(&[("b",10_000_000),("a",50000)]),now+Duration::from_secs(2));
        let mut v=View::default();
        v.at(&c.recording,0.,false);
        let old=v.heights.clone();
        v.at(&c.recording,1.,false);
        assert!(v.heights[1]>old[1]);
        assert_eq!(v.tree.at(2).bytes,4000);
        v.at(&c.recording,2.,false);
        assert_eq!(v.heights[0],old[0]);
        assert_eq!(v.tree.at(2).name,"b");
        assert_eq!(v.focus(),Some(1));
        assert_eq!(v.tree.at(2).bytes,10_000_000);
        assert!(v.tree.historical);
        assert!(crate::shell::plan(&v.tree,&[2]).is_err());
    }

    #[test]
    fn new_building_rises_in_two_sample_clip_and_redaction_removes_names() {
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&[]),now);
        s.capture.append(snapshot(&[("confidential.bin",8_000_000)]),now+Duration::from_secs(20));
        let clip=s.recording().anonymous();
        assert_eq!(clip.duration(),2.);
        assert!(clip.frames[1].plots[0].as_ref().unwrap().name.is_empty());
        assert!(s.replay());
        s.seek(0.5,false);
        assert!(s.view.heights[0]>0. && s.view.heights[0]<tower(8_000_000));
        assert!(s.view.focus().is_none());
        assert_eq!(s.view.sample.as_ref().unwrap().total,0);
        s.seek(1.,false);
        s.view.selected=Some(0);
        s.seek(0.,false);
        assert!(s.view.selected.is_none());
        s.seek(1.,false);
        assert_eq!(s.view.tree.at(1).bytes,8_000_000);
        assert_eq!(s.view.tree.at(1).name,"confidential.bin");
    }

    #[test]
    fn frozen_replay_survives_writes_pause_speed_scrubbing_and_return() {
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&[("node_modules",0)]),now);
        assert!(!s.replay());
        s.capture.append(snapshot(&[("node_modules",3000)]),now+Duration::from_secs(1));
        assert!(s.replay());
        let rate=s.speed();
        s.cycle_speed();
        assert_ne!(s.speed(),rate);
        s.advance(0.1,false);
        assert!(s.fraction()>0.);
        s.toggle();
        let at=s.fraction();
        s.advance(1.,false);
        assert_eq!(s.fraction(),at);
        s.capture.append(snapshot(&[("node_modules",4000)]),now+Duration::from_secs(2));
        s.seek(1.,false);
        assert_eq!(s.view.tree.at(1).bytes,3000);
        s.toggle();
        s.advance(100.,false);
        assert!(!s.playing());
        s.back();
        assert_eq!(s.view.tree.at(1).bytes,4000);
        assert_eq!(s.recording().frames.len(),3);
    }

    #[test]
    fn new_download_is_visible_even_with_more_than_one_page() {
        let names:Vec<_>=(0..300).map(|i|format!("old-{i}.txt")).collect();
        let mut items:Vec<_>=names.iter().map(|s|(s.as_str(),100_000)).collect();
        let mut c=Capture::default();
        let now=Instant::now();
        c.append(snapshot(&items),now);
        items.push(("new.crdownload",10));
        c.append(snapshot(&items),now+Duration::from_secs(1));
        let s=c.recording.frames.last().unwrap();
        assert_eq!(s.count,301);
        assert_eq!(s.total,30_000_010);
        assert_eq!(s.plots.len(),LIMIT);
        assert_eq!(s.plots[s.recent[0]].as_ref().unwrap().name.as_ref().as_os_str(),"new.crdownload");
    }

    #[test]
    fn reentering_the_map_does_not_invent_growth() {
        let names: Vec<_>=(0..=LIMIT).map(|i|format!("f{i:03}")).collect();
        let baseline:Vec<_>=names.iter().map(|n|(n.as_str(),100u64)).collect();
        for size in [50,100,120] {
            let mut s=test_session();
            let t=Instant::now();
            s.capture.append(snapshot(&baseline),t);
            let mut after=baseline[1..].to_vec();
            after.last_mut().unwrap().1=size;
            s.capture.append(snapshot(&after),t+Duration::from_secs(1));
            s.seek(1.,false);
            let expected=if size==120 {vec![(0,20)]}else{vec![]};
            assert_eq!(s.recording().growth(),expected);
            assert_eq!(s.recording().anonymous().growth(),expected);
            assert_eq!(s.can_preview(),size==120);
        }
    }

    #[test]
    fn renamed_files_keep_their_baseline_and_plot() {
        for (old,new,id) in [("temp.crdownload","temp",0),("a.bin","b.bin",123)] {
            let mut s=test_session();
            let start=Instant::now();
            for (i,(name,size)) in [(old,10),(new,10),(new,25)].into_iter().enumerate() {
                let mut tree=snapshot(&[(name,size)]);
                tree.nodes[1].attr=0;
                tree.nodes[1].sig=id;
                s.capture.append(tree,start+Duration::from_secs(i as u64));
                if i==1 { assert!(s.recording().grown().is_empty()); }
            }
            assert_eq!(s.recording().growth(),vec![(0,15)]);
            assert_eq!(s.recording().frames.len(),3);
            assert_eq!(s.recording().frames[1].plots[0].as_ref().unwrap().name.as_os_str(),new);
        }
    }

    #[test]
    fn bounded_recording_keeps_start_and_newest_sample() {
        let mut c=Capture::default();
        let now=Instant::now();
        for i in 0..2500 {
            c.append(snapshot(&[("test",i)]),now+Duration::from_secs(i));
        }
        assert!(c.recording.frames.len()<=MAX_SAMPLES);
        assert_eq!(c.recording.baseline(),0);
        assert_eq!(c.recording.frames.last().unwrap().total,2499);
        assert_eq!(c.recording.peak,2499);
        assert!(c.recording.frames.windows(2).all(|p|p[0].tick<p[1].tick));
    }

    #[test]
    fn preview_marks_only_growing_buildings_and_is_reset_on_seek() {
        let mut s=test_session();
        let start=Instant::now();
        s.capture.append(snapshot(&[("src",900),("node_modules",10)]),start);
        s.capture.append(snapshot(&[("src",800),("node_modules",1_000_000),("new",50)]),
            start+Duration::from_secs(2));
        s.replay();
        assert!(!s.can_preview());
        s.seek(1.,false);
        assert!(s.can_preview());
        assert_eq!(s.recording().grown(),vec![2,3]);
        assert_eq!(s.recording().anonymous().grown(),vec![2,3]);
        s.toggle_preview();
        s.advance(1.5,false);
        assert!(s.view.previewing() && s.preview_moving());
        let mut world=World::default();
        s.view.draw(&mut world,Camera::default(),(W,H),12.,19.3,0.);
        assert_eq!(s.view.tree.at(2).bytes,1_000_000);
        s.seek(0.,false);
        assert!(!s.view.previewing());
    }

    // Surface ids and shore of one drawn frame: scenery blocks, planted leaves, island.
    fn scenery(view: &View) -> (usize, usize, [f32;4]) {
        use crate::parts::kind::DECOR;
        let mut world=World::default();
        // Far enough out for the whole island to be in view.
        let cam=Camera{zoom:5.,pitch:0.9,..Camera::default()};
        view.draw(&mut world,cam,(W,H),12.,19.3,0.);
        let blocks=world.fixed.cube.iter().filter(|b|b.base[3]==DECOR).count();
        (blocks,world.fixed.leaf.len(),world.frame.land)
    }

    #[test]
    fn replay_starts_on_empty_land_and_ends_like_the_live_city() {
        let names:Vec<_>=(0..60).map(|i|format!("package-{i}")).collect();
        let part=|n:usize| snapshot(&names[..n].iter().map(|s|(s.as_str(),500_000)).collect::<Vec<_>>());
        let mut s=test_session();
        let now=Instant::now();
        for (i,n) in [0,8,20,40,60].into_iter().enumerate() {
            s.capture.append(part(n),now+Duration::from_secs(i as u64));
        }
        s.back();
        let live=scenery(&s.view);
        assert!(live.0>0 && live.1>0);

        assert!(s.replay());
        let (blocks,leaves,land)=scenery(&s.view);
        assert_eq!((blocks,leaves),(0,0),"nothing may stand before the first byte");
        // Every later lot is reserved, so the shore never moves during playback.
        assert_eq!(land,live.2);
        let mut last=0;
        for fraction in [0.25,0.5,0.75,1.] {
            s.seek(fraction,false);
            let (blocks,_,shore)=scenery(&s.view);
            assert_eq!(shore,land);
            assert!(blocks>=last,"{fraction}: {last} -> {blocks}");
            last=blocks;
        }
        assert_eq!(scenery(&s.view),live);
        // Reduced motion follows the samples without blending, from the same start.
        s.seek(0.,true);
        assert_eq!(scenery(&s.view).0,0);
        s.back();
        assert_eq!(scenery(&s.view),live);
    }

    // Measured items with parts taller than the street lamps, which stand on bare land too.
    fn standing(view: &View) -> usize {
        let mut world=World::default();
        view.draw(&mut world,Camera{zoom:5.,pitch:0.9,..Camera::default()},(W,H),12.,19.3,0.);
        let p=&world.fixed;
        let tall:Vec<_>=p.cube.iter().chain(&p.tube).chain(&p.leaf).filter(|b|b.base[2]+b.dim[2]>1.15).collect();
        (0..view.heights.len()).filter(|&i| {
            let (x,y)=city::grid(i);
            tall.iter().any(|b|(b.base[0]-x).abs()<5.&&(b.base[1]-y).abs()<5.)
        }).count()
    }

    #[test]
    fn idle_time_holds_the_empty_land() {
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&[]),now);
        // Typing the command took a while. Playback keeps two seconds of it.
        s.capture.append(snapshot(&[("react",9_000_000)]),now+Duration::from_secs(9));
        s.capture.append(snapshot(&[("react",9_500_000)]),now+Duration::from_millis(9400));
        s.replay();
        let duration=s.recording().duration();
        for tick in [0.,0.4,0.79] {
            s.seek(tick/duration,false);
            assert_eq!(standing(&s.view),0,"{tick}");
            assert_eq!(scenery(&s.view).0,0,"{tick}");
        }
        s.seek(1.6/duration,false);
        assert_eq!(standing(&s.view),1);
        // Short gaps during the install still grow from start to end.
        s.seek(2.2/duration,false);
        assert!(s.view.heights[0]>tower(9_000_000) && s.view.heights[0]<tower(9_500_000));
    }

    #[test]
    fn empty_folders_are_plots_until_their_first_byte() {
        let names:Vec<_>=(0..40).map(|i|format!("package-{i}")).collect();
        let all=|bytes:u64| snapshot(&names.iter().map(|s|(s.as_str(),bytes)).collect::<Vec<_>>());
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&[]),now);
        s.capture.append(all(0),now+Duration::from_secs(1));
        s.capture.append(all(1),now+Duration::from_secs(2));
        s.replay();
        assert_eq!(standing(&s.view),0);
        for fraction in [0.25,0.5] {
            s.seek(fraction,false);
            assert_eq!(s.view.sample.as_ref().unwrap().total,0);
            assert_eq!(standing(&s.view),0,"{fraction}: an empty folder is not a building");
        }
        assert_eq!(s.view.ids.iter().filter(|&&id|id!=0).count(),40);
        s.seek(1.,false);
        assert_eq!(standing(&s.view),40);
        // The live view uses the same scale.
        let mut live=test_session();
        live.capture.append(all(0),now);
        live.back();
        assert_eq!((live.view.heights.len(),standing(&live.view)),(40,0));
    }

    #[test]
    fn replay_of_a_full_folder_also_starts_on_empty_land() {
        // A download into a folder that already fills the whole map.
        let names:Vec<_>=(0..300).map(|i|format!("old-{i}.zip")).collect();
        let mut items:Vec<_>=names.iter().map(|s|(s.as_str(),230_000_000)).collect();
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&items),now);
        items.push(("new.crdownload",40_000_000));
        s.capture.append(snapshot(&items),now+Duration::from_secs(5));
        s.seek(0.,false);
        let before=(scenery(&s.view),standing(&s.view));
        let full=before.1;
        assert!(full>160,"nearly every lot is in view: {full}");
        s.back();

        assert!(s.replay());
        assert_eq!((scenery(&s.view).0,scenery(&s.view).1,standing(&s.view)),(0,0,0));
        assert_eq!(s.view.founding,Some(0.));
        // The measurement itself is never rewritten.
        assert_eq!(s.view.sample.as_ref().unwrap().total,69_000_000_000);
        assert_eq!((s.fraction(),s.elapsed()),(0.,0.));
        let (mut last,mut share)=(0,0.);
        for _ in 0..12 {
            s.advance(0.1,false);
            let (n,k)=(standing(&s.view),s.view.founding.unwrap());
            assert!(n>=last && k>=share);
            (last,share)=(n,k);
        }
        assert!(last>0 && last<full && share>0. && share<1.,"{last} {share}");
        // Space pauses the opening and resumes it where it was.
        s.toggle();
        s.advance(5.,false);
        assert_eq!((standing(&s.view),s.view.founding),(last,Some(share)));
        s.toggle();
        for _ in 0..15 { s.advance(0.1,false); }
        assert!(s.view.founding.is_none() && s.playing());
        s.seek(0.,false);
        assert_eq!((scenery(&s.view),standing(&s.view)),before);
        // Playing from the start, or again after the end, opens on empty land.
        for fraction in [0.,1.] {
            s.seek(fraction,false);
            assert!(s.view.founding.is_none());
            s.toggle();
            s.advance(0.01,false);
            assert_eq!((standing(&s.view),s.playing(),s.fraction()),(0,true,0.),"{fraction}");
        }
        // Without motion the land stays empty until the city is there.
        s.advance(1.5,true);
        assert_eq!((standing(&s.view),s.view.founding),(0,Some(0.)));
        s.advance(1.5,true);
        assert_eq!((standing(&s.view),s.view.founding),(full,None));
    }

    #[test]
    fn a_newcomer_in_a_full_city_rises_from_the_ground() {
        let names:Vec<_>=(0..300).map(|i|format!("old-{i}.zip")).collect();
        let mut items:Vec<_>=names.iter().map(|s|(s.as_str(),5_000_000)).collect();
        let mut s=test_session();
        let now=Instant::now();
        s.capture.append(snapshot(&items),now);
        items.push(("new.crdownload",40_000_000));
        s.capture.append(snapshot(&items),now+Duration::from_secs(1));
        s.replay();
        let k=s.recording().frames[1].recent[0];
        assert!(s.recording().frames[0].plots[k].is_some(),"the lot was taken");
        let mut heights=vec![];
        for i in 0..=20 {
            s.seek(i as f32/20.,false);
            heights.push(s.view.heights[k]);
            assert_eq!(s.view.ids[k]!=0,i<10||i==20,"{i}");
        }
        assert_eq!((heights[0],heights[10],heights[20]),(tower(5_000_000),0.,tower(40_000_000)));
        assert!(heights[..11].windows(2).all(|h|h[0]>=h[1]) && heights[10..].windows(2).all(|h|h[0]<=h[1]),"{heights:?}");
        // Scrubbing back brings the first owner back.
        s.seek(0.,false);
        assert_eq!((s.view.ids[k],s.view.heights[k]),(k as Id+1,tower(5_000_000)));
    }

    #[test]
    fn a_finished_replay_frames_everything_that_grew() {
        let now=Instant::now();
        for count in [1,2,9,30,125,LIMIT-1] {
            let names:Vec<_>=(0..count).map(|i|format!("package-{i:03}")).collect();
            let mut items:Vec<_>=names.iter().enumerate().map(|(i,s)|(s.as_str(),1_000_000+i as u64)).collect();
            let mut s=test_session();
            s.capture.append(snapshot(&[]),now);
            s.capture.append(snapshot(&items),now+Duration::from_secs(1));
            // npm writes its lock file last, on the outermost lot.
            items.push((".package-lock.json",900));
            s.capture.append(snapshot(&items),now+Duration::from_secs(2));
            s.replay();
            assert!(s.view.finale.is_none());
            s.seek(1.,false);
            let ((x,y),zoom)=s.view.finale.unwrap();
            // Both the window, with its panel, and the exported clip show every roof.
            for (cx,left) in [((W+PANEL)*0.5,PANEL),(1030.,0.)] {
                let cam=Camera{x,y,zoom,cx,cy:588.,..Camera::default()};
                for (i,_) in s.recording().growth() {
                    let (px,py)=city::grid(i);
                    let (u,v)=cam.project(px,py,tower(1_000_000));
                    assert!(u>left && u<W && v>0. && v<H,"{count}: lot {i} at {u} {v}");
                }
            }
            // The label names the item that grew the most, not the lock file.
            let star=s.view.focus().unwrap();
            assert_eq!(s.view.tree.at(star as Id+1).name.to_str(),names.last().map(String::as_str));
            s.seek(0.5,false);
            assert!(s.view.finale.is_none());
        }
    }

    #[test]
    fn the_camera_skips_trivial_changes_but_follows_small_folders() {
        let now=Instant::now();
        let mut s=test_session();
        let at=|s:&mut Session,i:u64,items:&[(&str,u64)]| {
            s.capture.append(snapshot(items),now+Duration::from_secs(i));
            s.back();
            s.view.focus().map(|k|s.view.tree.at(k as Id+1).name.to_string_lossy().into_owned())
        };
        // A new empty folder is the only news in an old 68 GB folder.
        assert_eq!(at(&mut s,0,&[("old.iso",68_000_000_000)]).as_deref(),Some("old.iso"));
        assert_eq!(at(&mut s,1,&[("old.iso",68_000_000_000),("new",0)]).as_deref(),Some("new"));
        assert_eq!(at(&mut s,2,&[("old.iso",68_000_000_000),("new",9_000_000)]).as_deref(),Some("new"));
        // After that, a 400 byte file is not worth a trip across the city.
        let last=[("old.iso",68_000_000_000),("new",9_000_000),(".bin",400)];
        assert_eq!(at(&mut s,3,&last).as_deref(),Some("new"));
        assert_eq!(s.view.sample.as_ref().unwrap().recent.len(),2,"the list still shows it");
    }

    #[test]
    fn signs_stay_on_the_items_that_end_up_largest() {
        let names:Vec<_>=(0..20).map(|i|format!("p{i:02}")).collect();
        let now=Instant::now();
        let mut s=test_session();
        let sizes=|f:fn(u64)->u64| snapshot(&names.iter().enumerate().map(|(i,n)|(n.as_str(),f(i as u64))).collect::<Vec<_>>());
        s.capture.append(sizes(|i|9_000_000-i),now);
        s.capture.append(sizes(|i|9_000_000+i*1_000_000),now+Duration::from_secs(1));
        s.replay();
        let mut seen=vec![];
        for f in [0.,0.4,1.] { s.seek(f,false); seen.push(s.view.signs.clone()); }
        assert!(seen.iter().all(|v|*v==seen[0]));
        let named:Vec<_>=seen[0].iter().map(|&i|s.view.tree.at(i as Id+1).title()).collect();
        assert_eq!(named,["p19","p18","p17","p16","p15","p14","p13","p12"]);
    }

    #[test]
    fn clips_are_anonymous_until_names_are_switched_on() {
        use crate::{app::{Action,App},clip::Export};
        let now=Instant::now();
        let mut s=test_session();
        s.capture.append(snapshot(&[]),now);
        s.capture.append(snapshot(&[("Gizli proje",4242)]),now+Duration::from_secs(1));
        s.back();
        let mut a=App::new();
        a.monitor=Some(s);
        let names=|a:&mut App| {
            a.action(Action::Clip);
            let Some(Export::Replay{recording,..})=a.movie.take() else { panic!("no clip") };
            let mut view=View::default();
            view.at(&recording,recording.duration(),false);
            (recording.frames[1].plots[0].as_ref().unwrap().name.to_string_lossy().into_owned(),view.tree.at(1).title())
        };
        assert_eq!(names(&mut a),(String::new(),String::new()));
        a.action(Action::ClipNames);
        assert_eq!(names(&mut a),("Gizli proje".into(),"Gizli proje".into()));
        a.action(Action::ClipNames);
        assert_eq!(names(&mut a),(String::new(),String::new()));
        // The choice belongs to one folder. The next one starts anonymous again.
        a.action(Action::ClipNames);
        assert!(a.clip_names);
        a.watch("missing".into());
        assert!(!a.clip_names);
        a.monitor=None;
    }

    #[test]
    fn zooming_takes_the_camera_over_from_the_finale() {
        use crate::app::{Action,App};
        let names:Vec<_>=(0..40).map(|i|format!("p{i}")).collect();
        let now=Instant::now();
        let mut s=test_session();
        s.capture.append(snapshot(&[]),now);
        s.capture.append(snapshot(&names.iter().map(|n|(n.as_str(),5_000_000)).collect::<Vec<_>>()),now+Duration::from_secs(1));
        let mut a=App::new();
        a.monitor=Some(s);
        a.action(Action::Replay);
        let settle=|a:&mut App| for _ in 0..360 {a.advance(1./60.)};
        settle(&mut a); // Also plays the short recording to its end.
        let view=&a.monitor.as_ref().unwrap().view;
        let ((x,y),fit)=view.finale.unwrap();
        assert!((a.cam.x-x).abs()+(a.cam.y-y).abs()<0.1 && (a.cam.zoom-fit).abs()<0.1);
        a.action(Action::More);
        settle(&mut a);
        assert!((a.cam.zoom-fit*1.17).abs()<0.1,"{} {fit}",a.cam.zoom);
        // Center hands the camera back.
        a.action(Action::Reset);
        settle(&mut a);
        assert!((a.cam.zoom-fit).abs()<0.1);
        // Clicking a building is a request to see that building.
        a.action(Action::LiveSelect(3));
        settle(&mut a);
        assert_eq!(a.target,city::grid(3));
        assert!(a.cam.zoom>fit+1.);
        a.monitor=None;
    }

    #[test]
    fn a_folder_without_bytes_replays_safely() {
        let now=Instant::now();
        // A folder that holds no bytes at all must not divide by zero.
        let mut empty=test_session();
        empty.capture.append(snapshot(&[]),now);
        empty.capture.append(snapshot(&[("empty.txt",0)]),now+Duration::from_secs(1));
        assert!(empty.replay());
        empty.seek(0.5,false);
        assert_eq!(scenery(&empty.view).0,0);
    }

    #[test]
    fn app_routes_live_controls_and_never_arms_cleanup() {
        use crate::app::{Action,App,Dialog};
        let now=Instant::now();
        let mut s=test_session();
        s.capture.append(snapshot(&[]),now);
        s.capture.append(snapshot(&[("Downloads",4242)]),now+Duration::from_secs(1));
        s.back();
        let mut a=App::new();
        a.monitor=Some(s);
        let mut ui=Art::default();
        for size in [(960,600),(1920,1080),(3440,1440)] {
            ui.begin(Art::fit(size.0,size.1));
            a.advance(0.01);
            a.paint(&mut ui);
            assert!(a.zones.iter().any(|z|z.4==Action::Replay));
            for z in &a.zones {
                assert!(z.0>=0.&&z.1>=0.&&z.0+z.2<=ui.w+1.&&z.1+z.3<=ui.h+1.);
            }
            let z=a.zones.iter().find(|z|matches!(z.4,Action::LiveSeek(_))).unwrap();
            let seek=a.hit((z.0+z.2*0.5,z.1+1.));
            assert_eq!(seek,Action::LiveSeek(5000));
            a.action(seek);
            for cmd in [Action::Toggle,Action::Stale,Action::Review,Action::Confirm,Action::Cart] {
                a.action(cmd);
            }
            assert!(a.cart.is_empty() && !a.busy() && a.dialog==Dialog::None);
            assert!(a.monitor.as_ref().unwrap().replaying());
            a.action(Action::Cancel);
            assert!(!a.monitor.as_ref().unwrap().replaying());
        }
    }
}
