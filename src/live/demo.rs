//! Recorded on Windows, not a command runner. This goes through exactly the
//! same capture, replay, selection and export paths as a watched folder.
use super::{Capture, Session};
use crate::scan::{Id, Node, Tree};
use std::time::{Duration, Instant};

const INSTALL: &str = include_str!("../../demo/npm-install.tsv");

fn recording() -> Capture {
    let mut lines = INSTALL.lines();
    let names: Vec<_> = lines.next().unwrap().split('\t').skip(2).collect();
    let start = Instant::now();
    let mut capture = Capture::default();
    capture.recording.scenario=Some(super::Scenario::Npm);
    for row in lines {
        let mut cols = row.split('\t');
        let ms = cols.next().unwrap().parse::<u64>().expect("npm sample time");
        let files = cols.next().unwrap().parse::<u32>().expect("npm sample count");
        let root = Node {
            name: "node_modules".into(), parent: 0, start: 1, end: 1, bytes: 0,
            files, modified: 0, accessed: 0, sig: 0, skipped: 0, attr: 16, cache: 0, guarded: true,
        };
        let mut nodes = vec![root];
        for &name in &names {
            let value = cols.next().expect("npm sample column");
            if value == "-" { continue }
            let bytes = value.parse::<u64>().expect("npm sample size");
            nodes[0].bytes += bytes;
            nodes.push(Node {
                name: name.into(), start: 0, end: 0, bytes, files: 0,
                attr: if name == ".package-lock.json" { 0 } else { 16 },
                ..nodes[0].clone()
            });
        }
        assert!(cols.next().is_none(), "extra npm sample column");
        nodes[0].end = nodes.len() as Id;
        capture.append(Tree { nodes, sample: true, historical: true, ..Tree::default() },
            start + Duration::from_millis(ms));
    }
    capture
}

impl Session {
    pub fn npm_demo() -> Self {
        let mut session = Self {
            root: "node_modules".into(), demo: true, watcher: None, workers: 1,
            error: None, capture: recording(), view: Default::default(), player: None,
        };
        assert!(session.replay(), "empty npm recording");
        session
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Scenario;
    use crate::app::{Action, App};

    #[test]
    fn bundled_trace_is_complete_and_disconnected() {
        let mut s = Session::npm_demo();
        assert!(s.demo && s.playing() && s.watcher.is_none());
        let data = s.recording();
        assert_eq!(s.speed(),1.);
        assert_eq!(data.duration(),24.964);
        assert_eq!(data.frames.len(), 42);
        assert_eq!(data.baseline(), 0);
        let last = data.frames.last().unwrap();
        assert_eq!((last.total, last.files, last.count), (422_458_740, 24_046, 33));
        assert_eq!(last.elapsed, 24.964);
        for pair in data.frames.windows(2) {
            assert!(pair[0].elapsed < pair[1].elapsed);
        }
        for frame in &data.frames {
            assert_eq!(frame.tick,frame.elapsed);
            assert_eq!(frame.total,frame.plots.iter().flatten().map(|p|p.bytes).sum::<u64>());
        }
        for _ in 0..1800 {s.advance(1./60.,false);}
        assert!(!s.playing() && s.view.previewing());
        assert_eq!(s.view.tree.at(s.view.focus().unwrap() as u32+1).name,"next");
    }

    #[test]
    fn finished_city_stays_visible_for_four_unscaled_seconds() {
        let mut s=Session::npm_demo();
        let duration=s.recording().duration();
        s.advance(duration,false);
        assert_eq!((s.playing(),s.countdown(),s.view.previewing()),(false,Some(4),false));
        assert!(s.view.finale.is_some());
        for sec in (1..=3).rev(){
            s.advance(1.,false);
            assert_eq!(s.countdown(),Some(sec));
            assert!(!s.view.previewing());
        }
        s.advance(1.,false);
        assert!(s.view.previewing() && s.countdown().is_none());
        s.toggle();
        assert!(s.playing() && !s.view.previewing());
        assert_eq!((s.elapsed(),s.speed()),(0.,1.));
        s.advance(duration+3.99,false);
        assert!(!s.view.previewing());
        s.advance(0.02,false);
        assert!(s.view.previewing());
    }

    #[test]
    fn demo_speed_choices_do_not_accelerate_the_wait_or_change_the_next_run(){
        let mut s=Session::npm_demo();
        for speed in [1.5,2.,4.,0.5,1.,1.5,2.]{
            s.cycle_speed();
            assert_eq!(s.speed(),speed);
        }
        s.advance(s.recording().duration()/2.,false);
        assert_eq!(s.countdown(),Some(4));
        s.advance(3.5,false);
        assert_eq!(s.countdown(),Some(1));
        s.advance(0.5,false);
        assert!(s.view.previewing());
        s.toggle();
        assert_eq!(s.speed(),1.);
        s.cycle_speed();assert!(s.replay());
        assert_eq!(s.speed(),1.);
    }

    #[test]
    fn seek_analysis_calm_mode_and_guide_respect_the_ending(){
        let mut a=App::new();
        a.action(Action::PlayDemo(Scenario::Npm));
        let end=a.monitor.as_ref().unwrap().recording().duration();
        a.advance(end+1.);
        a.action(Action::Guide);a.advance(12.);a.action(Action::Cancel);
        assert_eq!(a.monitor.as_ref().unwrap().countdown(),Some(3));
        a.advance(3.);
        assert!(a.monitor.as_ref().unwrap().view.previewing());
        let mut s=Session::npm_demo();
        s.advance(end+5.,true);
        assert!(!s.view.previewing());
        s.seek(1.,false);s.advance(6.,false);
        assert!(s.countdown().is_none()&&!s.view.previewing());
        s.replay();s.advance(end+1.,false);
        assert!(s.analyze());s.end_analysis();s.advance(5.,false);
        assert!(!s.view.previewing());
        s.replay();s.advance(end+1.,false);s.toggle_preview();s.toggle_preview();s.advance(7.,false);
        assert!(!s.view.previewing());
    }

    #[test]
    fn movie_and_anonymous_mp4_retain_demo_clock_and_wait(){
        let mut s=Session::npm_demo();
        let anon=s.recording().anonymous();
        let duration=anon.movie_duration(s.speed());
        assert_eq!(duration,24.964);
        assert_eq!(anon.preview_time(3.999),None);
        assert_eq!(anon.preview_time(4.),Some(0.));
        assert!(duration+anon.export_tail(true)<=36.);
        s.movie_time(duration+3.99,duration,true);
        assert!(!s.view.previewing());
        s.movie_time(duration+4.01,duration,true);
        assert!(s.view.previewing());
        s.movie_time(duration+5.,duration,false);
        assert!(!s.view.previewing());
    }

    #[test]
    fn picker_exits_without_a_real_scan() {
        let mut app = App::new();
        app.open_show();
        let mut ui = crate::draw::Art::default();
        ui.begin(crate::draw::Art::fit(1280,720));
        app.paint(&mut ui);
        let z=app.zones.iter().find(|z|z.4==Action::Demos).unwrap();
        let hit=app.hit((z.0+z.2/2.,z.1+z.3/2.));
        assert_eq!(hit,Action::Demos);
        app.action(hit);
        assert_eq!(app.demo_picker,Some(Scenario::Game));
        app.action(Action::PlayDemo(Scenario::Npm));
        assert!(app.monitor.as_ref().unwrap().demo && !app.clip_names);
        app.action(Action::Cancel);
        assert!(app.monitor.is_none() && !app.busy() && app.live.sample);
        app.action(Action::Replay);
        assert_eq!(app.demo_picker,Some(Scenario::Game));
        crate::input::key(&mut app,b'3');
        assert!(app.monitor.as_ref().unwrap().demo);
    }
}
