use super::{Analysis, Command, Session};
use crate::{city::LIMIT, live::{Capture, MAX_SAMPLES}, scan::{Node, Tree}};
use std::time::{Duration, Instant};

/// Immediate children, each with a simulated stable file ID.
fn snapshot(items: &[(&str, u64, u64)]) -> Tree {
    let root = Node {
        name: "test".into(), start: 1, end: items.len() as u32 + 1, parent: 0,
        files: items.len() as u32, bytes: items.iter().map(|x| x.1).sum(),
        attr: 16, guarded: true, sig: 0, modified: 0, accessed: 0, skipped: 0, cache: 0,
    };
    let mut nodes = vec![root.clone()];
    nodes.extend(items.iter().map(|&(name, bytes, sig)| Node {
        name: name.into(), bytes, sig, start: 0, end: 0, attr: 0, files: 1, ..root.clone()
    }));
    Tree { nodes, historical: true, ..Tree::default() }
}

#[test]
fn npm_window_matches_the_raw_trace_and_spike() {
    let mut s = Session::npm_demo();
    assert!(!s.analyze_seconds(1., 1.));
    assert!(!s.analyze_seconds(0., 0.001)); // both snap to the first sample
    assert!(!s.analyze_seconds(0., 30.));
    assert!(s.analyze_seconds(14.412, 15.213));
    assert!(!s.playing());
    let a = s.analysis().unwrap();
    assert_eq!((a.net, a.files, a.losses), (69_747_430, 991, 0));
    let rows: Vec<_> = a.rows().iter().map(|r| (r.name.as_str(), r.delta)).collect();
    assert_eq!(rows, [("next", 50_095_082), ("lucide-react", 19_573_910), ("date-fns", 78_438)]);
    s.edit_analysis(Command::Side(false));
    assert_eq!(s.view.sample.as_ref().unwrap().total, 301_451_845);
    s.edit_analysis(Command::Spike);
    let spike = s.analysis().unwrap();
    assert_eq!((spike.start, spike.end, spike.net), (12, 13, 114_596_654));
    assert_eq!(spike.item().unwrap().name, "@next");
    s.edit_analysis(Command::Whole);
    assert_eq!(s.analysis().unwrap().net, 422_458_740);
    s.end_analysis();
    assert!(s.analysis().is_none() && s.view.emphasis.is_none());
}

#[test]
fn compares_endpoints_across_rename_transient_writes_and_deletion() {
    let mut c = Capture::default();
    let t = Instant::now();
    c.append(snapshot(&[("a.part", 20, 1), ("gone", 9, 2)]), t);
    let mut mid = snapshot(&[("a", 100, 1), ("scratch", 500, 3)]);
    mid.nodes[0].skipped = 1;
    c.append(mid, t + Duration::from_secs(1));
    c.append(snapshot(&[("a", 35, 1)]), t + Duration::from_secs(2));
    let mut a = Analysis::between(&c.recording, 0, 2);
    assert!(a.partial);
    assert_eq!((a.net, a.files, a.gains, a.losses), (6, -1, 15, 9));
    let row = a.item().unwrap();
    assert_eq!((row.name.as_str(), row.before, row.after), ("a", Some(20), Some(35)));
    a.handle(&c.recording, Command::Gains(false));
    assert_eq!(a.item().unwrap().name, "gone");
    assert_eq!(a.endpoint(), 0); // deletion has no plot at B
}

#[test]
fn interval_counts_changes_that_never_fit_on_the_map() {
    let names: Vec<_> = (0..=LIMIT).map(|i| format!("file-{i}")).collect();
    let items = |k: u64| snapshot(&names.iter().enumerate()
        .map(|(i, n)| (n.as_str(), (i as u64 + 1) * k, i as u64 + 1)).collect::<Vec<_>>());
    let mut c = Capture::default();
    let t = Instant::now();
    c.append(items(1), t);
    c.append(items(2), t + Duration::from_secs(1));
    let a = Analysis::between(&c.recording, 0, 1);
    assert_eq!(a.rows().len(), LIMIT + 1);
    assert_eq!(a.rows().iter().map(|r| r.delta).sum::<i128>(), a.net);
    let last = a.rows().last().unwrap();
    assert_eq!((last.delta, last.slots), (1, [None, None]));
}

#[test]
fn markers_use_wall_time_and_never_cross() {
    let mut c = Capture::default();
    let t = Instant::now();
    for secs in [0, 1, 99, 100] {
        c.append(snapshot(&[("x", secs, 1)]), t + Duration::from_secs(secs));
    }
    let rec = &c.recording;
    let mut a = Analysis::between(rec, 0, 3);
    a.handle(rec, Command::Marker(false, 3000));
    a.handle(rec, Command::Side(false));
    a.handle(rec, Command::Marker(true, 7000));
    assert!(!a.after);
    assert_eq!((a.start, a.end, a.net), (1, 2, 98));
    a.handle(rec, Command::Step(false, 5));
    a.handle(rec, Command::Marker(true, 0));
    assert_eq!((a.start, a.end), (1, 2));
}

#[test]
fn returning_ntfs_entry_recovers_its_original_size() {
    let mut c=Capture::default();
    let t=Instant::now();
    c.append(snapshot(&[("a",120,987)]),t);
    c.append(snapshot(&[]),t+Duration::from_secs(1));
    c.append(snapshot(&[("b",120,987)]),t+Duration::from_secs(2));
    let a=Analysis::between(&c.recording,0,2);
    assert_eq!((a.gains,a.losses,a.net),(0,0,0));
    assert!(c.recording.grown().is_empty());
    assert_eq!(Analysis::between(&c.recording,1,2).gains,120);
}

#[test]
fn downsampling_preserves_changes_exclusive_to_the_discarded_frame() {
    let mut c = Capture::default();
    let t = Instant::now();
    for i in 0..=MAX_SAMPLES as u64 {
        let all = [("a", i, 1), ("only-added-once", 7, 2)];
        c.append(snapshot(if i == 0 { &all[..1] } else { &all }), t + Duration::from_secs(i));
    }
    let rec = &c.recording;
    assert_eq!(rec.frames[1].elapsed, 2.);
    let a = Analysis::between(rec, 0, 1);
    assert_eq!((a.gains, a.losses, a.net), (9, 0, 9));
    assert_eq!(a.item().unwrap().name, "only-added-once");
}

#[test]
fn mouse_controls_and_escape_work_in_every_locale() {
    use crate::{app::{Action, App, Dialog}, draw::Art, lang};
    use Action::*;
    fn click(app: &mut App, art: &mut Art, action: Action) {
        art.begin(Art::fit(1280,720));
        app.paint(art);
        let zone=app.zones.iter().find(|z|z.4==action).expect("missing control");
        let hit=app.hit((zone.0+zone.2/2.,zone.1+zone.3/2.));
        assert_eq!(hit,action);
        app.action(hit);
    }
    let saved=lang::selected();
    let mut art=Art::default();
    let mut app=App::new();
    for (i,_) in lang::CODES.iter().enumerate() {
        lang::set(i);
        app.action(Demo);
        click(&mut app,&mut art,Demos);
        click(&mut app,&mut art,PlayDemo(crate::live::Scenario::Npm));
        click(&mut app,&mut art,Analyze);
        click(&mut app,&mut art,Range(Command::Spike));
        assert_eq!(app.monitor.as_ref().unwrap().analysis().unwrap().net,114_596_654);
        click(&mut app,&mut art,Range(Command::Side(false)));
        assert!(!app.monitor.as_ref().unwrap().analysis().unwrap().after);
        click(&mut app,&mut art,Range(Command::Side(true)));
        click(&mut app,&mut art,Range(Command::Pick(1)));
        assert_eq!(app.monitor.as_ref().unwrap().analysis().unwrap().selected,1);
        click(&mut app,&mut art,Range(Command::Whole));
        for (w,h) in [(960,600),(1920,1080),(3440,1440)] {
            art.begin(Art::fit(w,h));
            app.paint(&mut art);
            for z in &app.zones {
                assert!(z.0>=0. && z.1>=0. && z.0+z.2<=art.w+1. && z.1+z.3<=art.h+1.);
            }
            let bar=app.zones.iter().find(|z|z.4==RangeTrack).unwrap();
            let at=|q|app.hit((bar.0+q*bar.2,bar.1+bar.3/2.));
            assert_eq!(at(0.25),Range(Command::Marker(false,2500)));
            assert_eq!(at(0.75),Range(Command::Marker(true,7500)));
        }
        for cmd in [Toggle, Cart, Review, Confirm, Clip] {app.action(cmd);}
        assert!(app.cart.is_empty() && app.dialog==Dialog::None && !app.busy() && app.movie.is_none());
        app.action(Cancel);
        assert!(app.monitor.as_ref().unwrap().analysis().is_none());
        app.action(Cancel);
        assert!(app.monitor.is_none() && !app.busy());
    }
    lang::set(saved);
}

#[test]
fn analysis_stays_frozen_while_live_capture_continues() {
    let mut s=Session {
        root:"project".into(),demo:false,watcher:None,workers:1,
        view:Default::default(),capture:Capture::default(),player:None,error:None,
    };
    let t=Instant::now();
    s.capture.append(snapshot(&[("open",100,1)]),t);
    assert!(!s.analyze());
    s.capture.append(snapshot(&[("open",160,1)]),t+Duration::from_secs(1));
    s.back();
    assert!(s.analyze());
    s.capture.append(snapshot(&[("open",250,1)]),t+Duration::from_secs(2));
    s.advance(1.,false);
    assert_eq!(s.analysis().unwrap().net,60);
    assert_eq!(s.view.tree.at(1).bytes,160);
    s.end_analysis();
    s.back();
    assert_eq!(s.view.tree.at(1).bytes,250);
    assert!(s.analyze());
    assert_eq!(s.analysis().unwrap().net,150);
}

#[test]
fn missing_item_details_never_create_a_partial_ranking() {
    let mut c=Capture::default();
    let t=Instant::now();
    let names:Vec<_>=(0..4097).map(|i|format!("package-{i}")).collect();
    let items:Vec<_>=names.iter().map(|name|(name.as_str(),10u64,0u64)).collect();
    c.append(snapshot(&[]),t);
    c.append(snapshot(&items),t+Duration::from_secs(1));
    let a=Analysis::between(&c.recording,0,1);
    assert!(a.incomplete && a.rows().is_empty());
    assert_eq!(a.net,40970);
    assert!(c.recording.anonymous().frames.iter().all(|s|s.changes.entries.is_empty()));
}
