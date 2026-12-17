use crate::{app::*,camera::Camera,city::{Map,World},draw::{Art,H,W},fx,mood,scan::*,shell,history};
use std::{fs,path::PathBuf,sync::Arc,time::{UNIX_EPOCH,SystemTime}};
pub(crate) fn fixture(tag:&str)->PathBuf{
    // Parallel test threads can observe the same Windows clock tick.
    static NEXT:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
    let index=NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
    let newdir=std::env::temp_dir().join(format!("DiskSpire-qa-{}-{}-{}-{index}",tag,std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&newdir).unwrap();
    newdir
}
fn scan_it(path:&std::path::Path)->Tree{scan(path,Arc::default()).unwrap()}

fn await_tool(a:&mut App){
    let start=std::time::Instant::now();
    while a.insights.as_ref().is_some_and(|p|p.pending()){
        assert!(start.elapsed()<std::time::Duration::from_secs(8));
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.advance(0.01);
    }
}

#[test]
fn small_wheel_parts_move_a_list_as_far_as_whole_notches(){
    let root=fixture("wheel");
    for i in 0..60{fs::write(root.join(format!("part-{i:02}.bin")),b"x").unwrap();}
    let mut a=App::new();a.install(scan_it(&root));
    // A touchpad sends the same ten notches in forty pieces.
    let ways=[(10,-1.),(40,-0.25)];
    a.side=true;a.mouse=(a.clear()+10.,400.);
    for (parts,delta) in ways{
        a.scroll=0;
        for _ in 0..parts{a.wheel(delta);}
        assert_eq!(a.scroll,30);
    }
    // Turning back starts over instead of paying off the rest first.
    a.wheel(-0.3);a.wheel(0.3);
    assert_eq!(a.scroll,30);
    a.wheel(0.1);
    assert_eq!(a.scroll,29);

    a.action(Action::Search);a.search_text("part");await_tool(&mut a);
    assert_eq!(a.insights.as_ref().unwrap().ids().len(),60);
    a.mouse=(10.,400.);
    for (parts,delta) in ways{
        a.insights.as_mut().unwrap().selected=0;
        for _ in 0..parts{a.wheel(delta);}
        assert_eq!(a.insights.as_ref().unwrap().selected,10);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn explorer_tools_share_one_scan_and_do_not_stage_files(){
    use insights::{Content, Command as Cmd};
    let root=fixture("insights");
    let child=root.join("deep");
    fs::create_dir(&child).unwrap();
    fs::write(root.join("base.ova"),b"clone").unwrap();
    fs::write(child.join("İstanbul.ova"),b"clone").unwrap();
    fs::write(root.join("third.ova"),b"other").unwrap();
    let mut a=App::new();a.install(scan_it(&root));
    crate::input::key(&mut a,b'U');
    let p=a.insights.as_ref().unwrap();
    assert!(p.ids().is_empty() && !p.pending() && Arc::ptr_eq(&p.tree,&a.live));
    a.action(Action::Insight(Cmd::Verify));await_tool(&mut a);
    let p=a.insights.as_ref().unwrap();
    let Content::Copies(c)=&p.content else{panic!()};
    assert_eq!((p.ids().len(),c.extra),(2,5));
    let second=p.ids()[1];
    a.action(Action::Insight(Cmd::Building(second)));
    assert_eq!(a.insights.as_ref().unwrap().selected_id(),Some(second));
    for action in [Action::Toggle,Action::Review,Action::Confirm,Action::Preview,Action::Clip]{
        a.action(action);
    }
    assert!(a.cart.is_empty() && !a.busy() && a.movie.is_none());
    a.action(Action::Search);assert!(a.search_active());
    a.search_text("istanbul ext:ovax");a.search_backspace();await_tool(&mut a);
    let p=a.insights.as_ref().unwrap();
    assert_eq!(p.ids().len(),1);
    a.action(Action::Dive);
    assert!(a.insights.is_none() && a.side);
    assert_eq!(a.live.path(a.id()),child.join("İstanbul.ova"));
    let (selected,folder)=(a.selected,a.folder);
    a.action(Action::Forecast);await_tool(&mut a);
    let Content::Future(f)=&a.insights.as_ref().unwrap().content else{panic!()};
    assert!(f.data.as_ref().unwrap().eta_days.is_none());
    a.action(Action::Cancel);
    assert_eq!((selected,folder),(a.selected,a.folder));
    assert_eq!(fs::read(child.join("İstanbul.ova")).unwrap(),b"clone");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sample_tools_are_clickable_and_forecast_is_bounded(){
    use insights::{Content,Command as Cmd};
    let mut a=App::new();let mut art=Art::default();
    for side in [true,false]{
        a.side=side;art.begin((W,H,1.));a.paint(&mut art);
        for action in [Action::Duplicates,Action::Forecast,Action::Search,Action::CompareDates] {
            let z=a.zones.iter().find(|z|z.4==action).unwrap();
            assert_eq!(a.hit((z.0+z.2*0.5,z.1+z.3*0.5)),action);
        }
    }
    a.action(Action::Duplicates);a.advance(1.);art.begin((W,H,1.));a.paint(&mut art);
    assert!(a.scene.labels.len()>=2);
    a.action(Action::Dive);assert!(a.insights.is_some());
    a.action(Action::Forecast);
    for (i,want)in [(0,6.86),(1,29.4),(2,49.)] {
        a.action(Action::Insight(Cmd::Horizon(i)));
        for _ in 0..50{a.advance(0.05);}
        let Content::Future(f)=&a.insights.as_ref().unwrap().content else{panic!()};
        assert!((f.filled-want).abs()<0.02);
        art.begin((W,H,1.));a.paint(&mut art);
        assert!(a.scene.hit.is_empty());
    }
    a.action(Action::Cancel);
    assert!(a.insights.is_none()&&a.live.sample&&a.cart.is_empty());
}

#[test]
fn search_can_be_closed_before_publication_and_replaced_with_another_scan(){
    let mut a=App::new();
    a.action(Action::Search);a.search_text("unused:180d >1GB");
    a.install(demo());
    assert!(!a.search_active());
    a.action(Action::Search);a.search_text("no-such-item-999");await_tool(&mut a);
    assert!(a.insights.as_ref().unwrap().ids().is_empty());
    a.action(Action::Dive);assert!(a.search_active());
    a.action(Action::Cancel);
    a.action(Action::History(0));
    for action in [Action::Search,Action::Forecast,Action::Duplicates]{a.action(action);}
    assert!(a.past.is_some() && a.insights.is_none());
}

#[test]
fn live_download_lifts_tower_and_keeps_replay_frozen() {
    use std::{io::Write, thread, time::{Duration, Instant}};

    fn wait_until(mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(6);
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for live capture");
            thread::sleep(Duration::from_millis(15));
        }
    }
    fn wait_size(app: &mut App, bytes: u64) {
        wait_until(|| {
            app.advance(1. / 60.);
            let session = app.monitor.as_ref().unwrap();
            assert!(session.error.is_none(), "{:?}", session.error);
            session.view.sample.as_ref().is_some_and(|s| s.total == bytes)
        });
    }
    fn roof(app: &mut App, art: &mut Art, bytes: u64) -> f32 {
        // Settle the height and use exactly the same projection at both sizes.
        for _ in 0..90 { app.advance(1. / 60.); }
        app.cam = Camera::default();
        art.begin((W,H,1.));
        app.paint(art);
        let view = &app.monitor.as_ref().unwrap().view;
        assert_eq!(view.ids, [1]);
        assert_eq!(view.tree.at(1).bytes, bytes);
        assert_eq!(view.tree.at(1).name, "video.crdownload");
        let &(_, (_, y)) = app.scene.labels.iter().find(|(id,_)| *id == 1).unwrap();
        y
    }

    let root = fixture("live-download");
    let file = root.join("video.crdownload");
    let mut app = App::new();
    let mut art = Art::default();
    app.watch(root.clone());
    wait_size(&mut app, 0);
    app.action(Action::Guide);
    assert_eq!(app.guide,Some(GuidePage::Colors));
    let mut writer = fs::File::create(&file).unwrap();
    writer.write_all(&[1; 32_768]).unwrap();
    wait_size(&mut app, 32_768);
    app.action(Action::Cancel);
    assert!(app.guide.is_none() && app.monitor.is_some());
    let small = roof(&mut app, &mut art, 32_768);
    writer.write_all(&vec![2; 1_048_576 - 32_768]).unwrap();
    wait_size(&mut app, 1_048_576);
    let large = roof(&mut app, &mut art, 1_048_576);
    assert!(large < small - 1., "expected roof to rise: {small} -> {large}");

    app.action(Action::Replay);
    assert!(app.monitor.as_ref().unwrap().playing());
    app.action(Action::Preview); // Space pauses the replay.
    assert!(!app.monitor.as_ref().unwrap().playing());
    app.action(Action::LiveSeek(10_000));
    writer.write_all(&[3; 32_768]).unwrap();
    wait_until(|| app.monitor.as_mut().unwrap().poll());
    app.advance(0.1);
    let paused = app.monitor.as_ref().unwrap();
    assert!(paused.replaying() && !paused.playing() && paused.error.is_none());
    assert_eq!(paused.recording().frames.last().unwrap().total, 1_048_576);
    assert_eq!(paused.view.tree.at(1).bytes, 1_048_576);
    app.action(Action::LiveBack);
    let current = app.monitor.as_ref().unwrap();
    assert!(!current.replaying());
    assert_eq!(current.view.tree.at(1).bytes, 1_081_344);
    assert_eq!(current.recording().frames.last().unwrap().total, 1_081_344);
    drop(app); // Do not request an explorer rescan or write scan history.
    drop(writer);
    fs::remove_file(file).unwrap();
    wait_until(|| fs::remove_dir(&root).is_ok());
}

#[test]fn aggregate_and_revalidation(){
    let root=fixture("size");let p=root.join("Örnek");let q=p.join("node_modules");
    fs::create_dir(&p).unwrap();fs::create_dir(&q).unwrap();
    let f=q.join("çöğüş.txt");let g=p.join("yeni.pdf");
    fs::write(&f,b"123456789").unwrap();fs::write(&g,b"1001").unwrap();
    let t=scan_it(&root);assert_eq!((t.at(0).files,t.at(0).bytes),(2,13));
    let caches=t.factories(0);assert_eq!(caches.len(),1);
    let id=caches[0];assert_eq!(t.at(id).bytes,9);assert_eq!(t.path(id),q);
    let items=shell::plan(&t,&[id]).unwrap();
    assert!(shell::plan(&t,&[1,id]).is_err());assert!(shell::plan(&t,&[0]).is_err());
    shell::recheck(&items).unwrap();
    fs::write(&f,b"changed").unwrap();
    assert!(shell::recheck(&items).is_err());
    assert_eq!(fs::read(&g).unwrap(),b"1001");
    fs::remove_file(f).unwrap();fs::remove_file(g).unwrap();fs::remove_dir(q).unwrap();fs::remove_dir(p).unwrap();fs::remove_dir(root).unwrap()
}
#[test]fn history_safe(){
    let root=fixture("history");let base=fixture("record");
    let file=root.join("İstanbul.pdf");fs::write(&file,b"Deneme").unwrap();
    let t=scan_it(&root);
    history::save(&base,&t).unwrap();
    fs::write(&file,b"Yeni dosya").unwrap();
    let snaps=history::list(&base,&root);assert_eq!(snaps.len(),1);
    let old=history::read(&snaps[0],&root).unwrap();
    assert_eq!(old.as_of,snaps[0].time);
    assert_eq!(old.at(1).bytes,6);assert_eq!(old.at(1).title(),"İstanbul.pdf");
    assert!(old.historical);assert!(shell::plan(&old,&[1]).is_err());
    assert!(history::read(&snaps[0],&base).is_none());
    fs::remove_file(&snaps[0].file).unwrap();fs::remove_dir(snaps[0].file.parent().unwrap()).unwrap();
    fs::remove_dir(base).unwrap();fs::remove_file(file).unwrap();fs::remove_dir(root).unwrap();
}
#[test]fn preview_never_mutates(){
    let root=fixture("preview");let f=root.join("data.txt");
    fs::write(&f,b"keep").unwrap();
    let mut a=App::new();a.install(scan_it(&root));
    a.action(Action::Toggle);a.action(Action::Cart);a.action(Action::Preview);
    for _ in 0..(fx::LENGTH*10.)as u32+9{a.advance(0.10)}
    assert!(a.fx.is_some());a.action(Action::Review);assert_eq!(a.dialog,Dialog::Review);
    a.action(Action::Cancel);a.action(Action::Confirm);
    assert!(!a.busy());assert_eq!(fs::read(&f).unwrap(),b"keep");
    fs::remove_file(f).unwrap();fs::remove_dir(root).unwrap();
}
#[test]fn picking_matches_camera(){
    let t=demo();let mut w=World::default();
    for a in 0..6{
        let cam=Camera{angle:a as f32, ..Default::default()};
        w.draw(Map{tree:&t,baseline:0,items:&t.top(0),selection:1,hover:None,removed:&[],revived:&[],since:0.,preview:None,time:0.,cam,view:(W,H),rise:99.,mood:mood::at(19.3),low:0.,shift:0.});
        assert_eq!(w.pick(cam,cam.project(1.24,0.,15.4)),Some(1));
        // Nothing can be picked above the horizon.
        assert_eq!(w.pick(Camera{pitch:0.16,..cam},(800.,-900.)),None);
    }
}
#[test]fn aborted_scan(){
    let root=fixture("cancel");
    let p=Arc::new(Progress::default());p.cancel.store(true,std::sync::atomic::Ordering::Relaxed);
    assert!(scan(&root,p).is_err());fs::remove_dir(root).unwrap()
}
#[test]fn navigation(){
    let mut a=App::new();a.action(Action::Dive);assert_eq!(a.folder,1);a.action(Action::Parent);
    assert_eq!(a.folder,0);a.action(Action::Caches);assert!(a.ids.len()>=3);
    a.action(Action::Toggle);a.action(Action::Stale);assert!(a.cart.is_empty());
    a.action(Action::History(0));assert!(a.tree().historical);a.action(Action::Today);assert!(!a.tree().historical);
}
#[test]fn stress_limits(){
    let mut a=App::new();a.cam.zoom=10.;a.cam.pitch=0.46;
    a.marked=a.ids.clone();a.fx=Some(0.);
    let mut ui=Art::default();
    for t in [0.5,1.5,2.5,4.,7.]{a.time=t;a.paint(&mut ui);assert!(a.scene.count()<100_000,"{} objects at {t}",a.scene.count());}
}
fn ordinary_launch()->App{
    let mut a=App::new();
    crate::input::Options{path:None,full:false,watch:false,example:None,demos:false,compare:false,
        bench:false,measure:false,quality:0,threads:0}.open_scene(&mut a);
    a
}

fn drawn_button(a:&mut App,action:Action){
    let mut ui=Art::default();
    ui.begin(Art::fit(1280,720));
    a.paint(&mut ui);
    let z=a.zones.iter().find(|z|z.4==action).unwrap();
    assert_eq!(a.hit((z.0+z.2*0.5,z.1+z.3*0.5)),action);
}

#[test]
fn welcome_is_actionable_from_first_frame_and_never_plays_a_cleanup(){
    let mut a=ordinary_launch();
    let mut art=Art::default();
    for frame in 0..1200{
        // Check the former intro fade, the transition to orbit and late idle.
        if matches!(frame,0|1|20|52|70|80|92|103|104|105|280|1199){
            art.begin(Art::fit(1280,720));
            a.paint(&mut art);
            assert_eq!(art.fade,1.);
            for action in [Action::Folder,Action::Disks,Action::Explore,Action::Demos,Action::Guide]{
                let z=a.zones.iter().find(|z|z.4==action).unwrap();
                assert_eq!(a.hit((z.0+z.2*0.5,z.1+z.3*0.5)),action);
            }
            assert!(!a.zones.iter().any(|z|matches!(z.4,Action::Preview|Action::Confirm|Action::Toggle)));
        }
        a.advance(0.05);
        assert!(a.welcome&&!a.demo_loop&&a.live.sample&&!a.busy()&&a.monitor.is_none()&&a.fx.is_none());
    }
    crate::input::key(&mut a,27);
    assert!(!a.welcome && !a.demo_loop && a.live.sample);
    drawn_button(&mut a,Action::Search);
    crate::input::key(&mut a,32);
    assert!(a.fx.is_some());
}

fn pose(c:Camera)->[f32;7]{[c.x,c.y,c.cx,c.cy,c.zoom,c.pitch,c.angle]}

#[test]
fn welcome_flight_joins_a_slow_orbit_and_respects_reduced_motion(){
    use crate::camera::{HOME_ANGLE,HOME_PITCH,HOME_ZOOM};
    let mut a=ordinary_launch();
    assert_eq!((a.cam.zoom,a.cam.pitch,a.cam.angle),(9.,0.155,-0.62));
    a.advance(2.6);
    assert!(a.cam.zoom>9.&&a.cam.zoom<HOME_ZOOM&&a.cam.pitch>0.155&&a.cam.pitch<HOME_PITCH);
    a.advance(2.6);
    assert!(a.intro.is_none() && (a.cam.angle-HOME_ANGLE).abs()<0.0001);
    a.advance(0.02);
    assert!((a.cam.angle-HOME_ANGLE).abs()<0.0001);
    a.advance(8.98);
    assert!((a.cam.angle-HOME_ANGLE-0.15).abs()<0.001);
    a.advance(18.);
    assert!((a.cam.angle-HOME_ANGLE+0.15).abs()<0.001);

    let mut calm=App::new();calm.calm=true;calm.welcome();
    let start=pose(calm.cam);
    assert!(calm.intro.is_none() && calm.cam.zoom==HOME_ZOOM && calm.cam.pitch==HOME_PITCH);
    for _ in 0..20{calm.advance(1.);}
    assert_eq!(pose(calm.cam),start);
    assert!(calm.welcome && !calm.demo_loop && calm.fx.is_none());
}

#[test]
fn closing_guide_resumes_the_same_launch_frame(){
    let mut a=ordinary_launch();
    a.advance(1.9);
    let before=pose(a.cam);
    crate::input::key(&mut a,112);
    a.advance(17.);
    drawn_button(&mut a,Action::GuideTab(GuidePage::Tools));
    crate::input::key(&mut a,112);
    assert_eq!(pose(a.cam),before);
    assert!(a.welcome&&a.intro.is_some());
    a.advance(0.1);
    let mut reference=ordinary_launch();
    reference.advance(1.9);
    reference.view=a.view;
    reference.advance(0.1);
    assert_eq!(pose(a.cam),pose(reference.cam));
}

#[test]
fn launch_hands_the_visible_camera_to_explore_controls_and_demo(){
    for action in [Action::Explore,Action::PlayDemo(crate::live::Scenario::Npm)]{
        let mut a=ordinary_launch();a.advance(1.);
        let before=pose(a.cam);
        a.action(action);
        assert!(!a.welcome && a.intro.is_none() && !a.demo_loop);
        assert_eq!(pose(a.cam),before);
        a.advance(1./60.);
        assert!((a.cam.angle-before[6]).abs()<0.1);
        assert!(a.cam.zoom>before[4] && a.cam.zoom<crate::camera::HOME_ZOOM);
        assert_eq!(a.monitor.is_some(),action==Action::PlayDemo(crate::live::Scenario::Npm));
    }
    let mut a=ordinary_launch();a.advance(1.);
    let cam=a.cam;
    a.wheel(1.);
    assert!(!a.welcome && (a.zoom-cam.zoom*1.14).abs()<0.001);
    a.advance(8.);
    assert_eq!((a.cam.pitch,a.cam.angle),(cam.pitch,cam.angle));
    let mut b=ordinary_launch();b.advance(2.);
    b.drag((800.,500.),(830.,510.),true);
    let manual=b.cam;
    b.advance(8.);
    assert!(!b.welcome && b.intro.is_none());
    assert_eq!((b.cam.pitch,b.cam.angle,b.cam.zoom),(manual.pitch,manual.angle,manual.zoom));
}

#[test]
fn guide_is_modal_and_preserves_welcome_playback_and_search(){
    use crate::input::key;
    let mut a=ordinary_launch();
    key(&mut a,112);
    assert_eq!(a.guide,Some(GuidePage::Colors));
    drawn_button(&mut a,Action::GuideTab(GuidePage::Tools));
    let cam=a.cam;
    a.drag((60.,120.),(450.,300.),false);a.wheel(4.);
    a.action(Action::Explore);a.action(Action::PlayDemo(crate::live::Scenario::Npm));key(&mut a,32);
    assert_eq!((a.cam.x,a.cam.y,a.zoom),(cam.x,cam.y,crate::camera::HOME_ZOOM));
    assert!(a.welcome&&a.monitor.is_none()&&a.fx.is_none());
    key(&mut a,39);assert_eq!(a.guide,Some(GuidePage::Tools));
    key(&mut a,39);assert_eq!(a.guide,Some(GuidePage::Controls));
    key(&mut a,37);assert_eq!(a.guide,Some(GuidePage::Tools));
    key(&mut a,27);assert!(a.welcome&&a.guide.is_none());
    key(&mut a,b'B');key(&mut a,b'3');a.advance(0.4);
    let elapsed=a.monitor.as_ref().unwrap().fraction();
    key(&mut a,112);a.advance(5.);
    assert_eq!(a.monitor.as_ref().unwrap().fraction(),elapsed);
    key(&mut a,112);a.advance(0.2);
    assert!(a.monitor.as_ref().unwrap().fraction()>elapsed);
    key(&mut a,27);key(&mut a,b'K');a.search_text("night.zip");await_tool(&mut a);
    key(&mut a,112);assert!(!a.search_active());
    key(&mut a,b'U');key(&mut a,112);
    assert!(a.search_active());
    let insights::Content::Find(q)=&a.insights.as_ref().unwrap().content else{panic!()};
    assert_eq!(q.text,"night.zip");
}

#[test]
fn guide_reaches_every_city_without_losing_the_active_screen(){
    use crate::input::key;
    let mut a=App::new();
    for action in [Action::Search,Action::Duplicates,Action::Forecast,Action::PlayDemo(crate::live::Scenario::Npm),Action::Analyze]{
        if action==Action::PlayDemo(crate::live::Scenario::Npm){a.action(Action::Cancel);}
        a.action(action);a.advance(0.1);
        let view=(a.insights.is_some(),a.monitor.is_some(),a.search_active());
        drawn_button(&mut a,Action::Guide);
        a.action(Action::Guide);
        drawn_button(&mut a,Action::GuideTab(GuidePage::Controls));
        assert!(a.zones.iter().all(|z|matches!(z.4,Action::Nothing|Action::Cancel|Action::GuideTab(_))));
        key(&mut a,27);
        assert_eq!((a.insights.is_some(),a.monitor.is_some(),a.search_active()),view);
    }
    assert!(a.monitor.as_ref().unwrap().analysis().is_some());
}

#[test]
fn all_demos_share_the_picker_and_only_start_on_explicit_selection(){
    use crate::{input::key,live::Scenario};
    let mut a=ordinary_launch();
    let mut art=Art::default();
    key(&mut a,b'B');
    let camera=pose(a.cam);
    for (w,h) in [(940,580),(1280,720),(3440,1440)] {
        art.begin(Art::fit(w,h));a.paint(&mut art);
        for kind in Scenario::ALL {
            let card=a.zones.iter().find(|z|z.4==Action::PlayDemo(kind)&&z.3>300.).unwrap();
            assert_eq!(a.hit((card.0+15.,card.1+23.)),Action::PlayDemo(kind));
            assert!(card.0+card.2<=art.w && card.1+card.3<=art.h);
        }
        assert!(a.zones.iter().all(|z|matches!(z.4,Action::Cancel|Action::PlayDemo(_)|Action::Nothing)));
    }
    key(&mut a,37);
    assert_eq!(a.demo_picker,Some(Scenario::Npm));
    a.wheel(4.);a.drag((30.,50.),(390.,300.),false);a.advance(12.);
    assert_eq!(pose(a.cam),camera);
    key(&mut a,27);assert!(a.welcome&&a.demo_picker.is_none()&&a.monitor.is_none());
    key(&mut a,b'B');key(&mut a,39);key(&mut a,13);
    assert_eq!(a.monitor.as_ref().unwrap().recording().scenario,Some(Scenario::Zip));
    for (i,kind) in Scenario::ALL.into_iter().enumerate(){
        key(&mut a,b'B');key(&mut a,b'1'+i as u8);
        let s=a.monitor.as_ref().unwrap();
        assert_eq!((s.recording().scenario,s.speed(),s.elapsed()),(Some(kind),1.,0.));
        assert!(!a.busy()&&a.cart.is_empty()&&!a.clip_names);
        a.advance(4.);key(&mut a,b'B');a.advance(10.);
        assert_eq!(a.demo_picker,Some(kind));
        key(&mut a,27);
        assert_eq!(a.monitor.as_ref().unwrap().elapsed(),4.);
        key(&mut a,b'T');
        assert!(a.monitor.as_ref().unwrap().analysis().is_some());
        key(&mut a,27);
    }
}

#[test]
fn demo_camera_yields_to_manual_rotation_and_ignores_real_scan(){
    use crate::{input::key,live::Scenario};
    let mut a=App::new();a.action(Action::PlayDemo(Scenario::Game));a.advance(3.);
    a.drag((820.,400.),(920.,410.),true);
    let angle=a.cam.angle;
    for _ in 0..50{a.advance(0.1);}
    assert_eq!(angle,a.cam.angle);
    a.action(Action::Reset);a.advance(1.);
    assert_ne!(angle,a.cam.angle);
    key(&mut a,27);
    let root=fixture("no-demo");
    a.install(scan_it(&root));
    a.action(Action::Demos);a.action(Action::PlayDemo(Scenario::Game));
    assert!(a.monitor.is_none()&&a.demo_picker.is_none()&&!a.live.sample);
    assert_eq!(a.live.root,root);
    fs::remove_dir(root).unwrap();
}

#[test]fn explicit_show_loop_and_opening(){
    let mut a=App::new();a.open_show();assert!(a.lively());
    let mut seen=false;
    for _ in 0..60*24{a.advance(1./60.);seen|=a.fx.is_some();let c=a.cam;assert!(c.zoom>5.&&c.zoom<80.&&c.pitch>0.1&&c.pitch<0.98);}
    assert!(seen&&a.intro.is_none()&&a.demo_loop);
    // Input hands over control and the loop never comes back by itself.
    a.action(Action::Choose(3));for _ in 0..600{a.advance(1./30.)}
    assert!(!a.demo_loop&&a.fx.is_none()&&!a.lively());assert_eq!(a.selected,3);
}
#[test]fn dragging_keeps_the_ground_under_the_pointer(){
    let mut a=App::new();for _ in 0..200{a.advance(1./30.)}
    for(from,to)in[((700.,560.),(760.,530.)),((900.,400.),(640.,690.))]{
        let before=a.cam.ground(from);a.drag(from,to,false);let after=a.cam.ground(to);
        assert!((before.0-after.0).abs()+(before.1-after.1).abs()<0.05,"{before:?} {after:?}");
    }
    // Close to the horizon the city must not jump away.
    a.cam.pitch=0.17;let old=a.target;a.drag((800.,60.),(800.,64.),false);
    assert!((a.target.0-old.0).abs()+(a.target.1-old.1).abs()<8.);
}
#[test]fn layout_fits_other_window_shapes(){
    let mut a=App::new();a.side=true;a.advance(0.1);
    for(w,h)in[(1920,1080),(2560,1600),(3440,1440),(1000,900)]{
        let mut ui=Art::default();let size=Art::fit(w,h);ui.begin(size);a.paint(&mut ui);a.advance(0.02);a.paint(&mut ui);
        for z in &a.zones{assert!(z.0>=-1.&&z.1>=-1.&&z.0+z.2<=size.0+1.&&z.1+z.3<=size.1+1.,"{w}x{h}: {:?} at {} {}",z.4,z.0,z.1);}
        assert!(a.zones.iter().any(|z|matches!(z.4,Action::Review|Action::Caches)));
    }
}
#[test]fn bottom_buttons_never_cover_each_other(){
    let root=fixture("buttons");fs::write(root.join("file"),b"1234").unwrap();
    for real in [false,true]{
        let mut a=App::new();
        if real{a.install(scan_it(&root));}
        // The past hides some of the buttons and adds another one.
        for (side,past) in [(false,false),(true,false),(true,true),(false,true)]{
            a.side=side;
            a.action(if past{Action::History(0)}else{Action::Today});
            for (w,h) in [(1920,1080),(1000,900),(3440,1440)]{
                let mut ui=Art::default();ui.begin(Art::fit(w,h));a.advance(0.02);a.paint(&mut ui);
                let row=a.zones.iter().filter(|z|z.3>=49.&&z.3<=51.&&z.1>=ui.h-140.&&z.1<ui.h-130.).collect::<Vec<_>>();
                assert!(row.len()>=2,"{real} {side} {past} {}",row.len());
                for (i,p) in row.iter().enumerate(){for q in &row[i+1..]{
                    assert!(p.0+p.2<=q.0||q.0+q.2<=p.0,"{w}x{h} real={real} side={side} past={past}: {:?} covers {:?}",p.4,q.4);
                }}
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
}
#[test]fn breadcrumbs_climb(){
    let root=fixture("climb");let deep=root.join("a").join("b").join("c");fs::create_dir_all(&deep).unwrap();fs::write(deep.join("x.bin"),b"123").unwrap();
    let mut a=App::new();a.install(scan_it(&root));
    for _ in 0..3{a.action(Action::Dive);}
    let c=a.folder;assert_eq!(a.live.at(c).title(),"c");
    a.action(Action::Jump(c));assert_eq!(a.folder,c);
    a.action(Action::Jump(0));assert_eq!(a.folder,0);assert_eq!(a.live.at(a.id()).title(),"a");
    fs::remove_dir_all(root).unwrap();
}
#[test]fn timeline_matches_snapshots(){
    let a=App::new();assert_eq!(a.series.len(),31);
    assert_eq!(*a.series.last().unwrap(),a.live.at(0).bytes);assert!(a.series.iter().all(|&v|v>0));
    assert_eq!(a.shares.iter().sum::<u64>(),a.live.at(0).bytes);
    let root=fixture("total");let base=fixture("totals");fs::write(root.join("ğ.bin"),vec![7;4321]).unwrap();
    history::save(&base,&scan_it(&root)).unwrap();let s=history::list(&base,&root);
    assert_eq!(history::total(&s[0],&root),Some(4321));assert_eq!(history::total(&s[0],&base),None);
    fs::remove_dir_all(root).unwrap();fs::remove_dir_all(base).unwrap();
}
#[test]
#[ignore="Explicit QA only: sends one newly generated disposable marker to the Windows Recycle Bin"]
fn recycle_only_own_marker(){
    let root=fixture("recycle");
    let f=root.join("DiskSpire-disposable-test.txt");
    fs::write(&f,b"Disposable test only").unwrap();
    let t=scan_it(&root);
    let jobs=shell::plan(&t,&[1]).unwrap();
    assert_eq!(jobs.len(),1);assert_eq!(jobs[0].path,f);
    assert_eq!(fs::read(&f).unwrap(),b"Disposable test only");
    shell::recycle(&jobs,0).unwrap();
    assert!(!f.exists());fs::remove_dir(root).unwrap();
}
#[test]
fn guarded_subtrees_cannot_be_queued_or_rechecked() {
    let root=fixture("guard");
    let branch=root.join("Proje");
    let safe=root.join("Diger");
    let docker=branch.join("Docker");
    fs::create_dir_all(&docker).unwrap();
    fs::create_dir(&safe).unwrap();
    let t=scan_it(&root);
    let id=t.top(0).into_iter().find(|&v|t.at(v).name=="Proje").unwrap();
    let other=t.top(0).into_iter().find(|&v|t.at(v).name=="Diger").unwrap();
    assert!(shell::plan(&t,&[id]).is_err());
    assert!(shell::plan(&t,&[other]).is_ok());
    let p=t.at(id);
    assert_eq!(t.guarded_path(id).unwrap(),PathBuf::from("Proje").join("Docker").to_string_lossy());
    let entry=shell::Item{path:branch.clone(),signature:p.sig,bytes:p.bytes,count:p.files,dir:true};
    assert!(shell::recheck(&[entry]).is_err());
    fs::remove_dir(docker).unwrap();fs::remove_dir(branch).unwrap();
    fs::remove_dir(safe).unwrap();fs::remove_dir(root).unwrap();
}

#[test]
fn history_legend_includes_omitted_bytes() {
    let mut t=demo();
    t.sample=false;
    t.nodes.truncate(1);
    for i in 0..1024 {
        let mut n=t.at(0).clone();
        n.name=format!("n{i:04}").into();
        n.bytes=1_000_000;
        n.attr=if i<512 {16}else{0};
        n.start=0;
        n.end=0;
        t.nodes.push(n);
    }
    t.nodes[0].start=1;
    t.nodes[0].end=1025;
    t.nodes[0].bytes=1_024_000_000;
    let base=fixture("history-remainder");
    history::save(&base,&t).unwrap();
    let mut a=App::new();
    a.install(t);
    a.snaps=history::list(&base,&a.live.root);
    assert_eq!(a.unlisted_bytes(),0);
    a.action(Action::History(0));
    assert_eq!(a.unlisted_bytes(),512_000_000);
    assert_eq!(a.shares.iter().sum::<u64>()+a.unlisted_bytes(),a.tree().at(0).bytes);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn failed_cleanup_refresh_cannot_expose_the_previous_cart() {
    let mut a=App::new();
    std::sync::Arc::get_mut(&mut a.live).unwrap().sample=false;
    std::sync::Arc::get_mut(&mut a.live).unwrap().root=std::env::temp_dir().join(format!("DiskSpire-absent-{}",std::process::id()));
    assert!(!a.live.root.exists());
    a.cart=vec![1,2];
    a.action(Action::Cart);
    a.marked=a.cart.clone();
    a.fx=Some(a.time);
    a.pending_refresh=true;
    a.advance(fx::LENGTH+0.2);
    assert!(a.live.sample && a.cart.is_empty() && !a.pending_refresh);
    for _ in 0..200 {
        if !a.busy(){break}
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.advance(0.01);
    }
    assert!(!a.busy() && a.live.sample && a.tab==Tab::Files);
    assert!(shell::plan(&a.live,&[1]).is_err());
}

#[test]
fn dense_history_selects_the_same_record_as_hover() {
    let mut a=App::new();std::sync::Arc::get_mut(&mut a.live).unwrap().sample=false;
    a.snaps=(0..401).map(|i|history::Snap{time:now()-500+i,file:PathBuf::new()}).collect();
    a.series=(0..401).map(|i|i*1024).collect();
    let mut ui=Art::default();ui.begin((W,H,1.));a.paint(&mut ui);
    for i in 0..=400{
        let p=(168.+616.*i as f32/400.,905.);
        assert_eq!(crate::ui::point_index(&a,p),Some(i));
        assert_eq!(a.hit(p),if i==400{Action::Today}else{Action::History(i)});
    }
}
#[test]
fn clock_stops_requesting_full_speed_after_transition() {
    for dt in [0.013,1./60.,0.017,0.016,1./30.,0.030,0.100]{
        let mut a=App::new();
        for _ in 0..3{
            a.action(Action::Light(a.phase.next()));
            for _ in 0..(15./dt)as u32{a.advance(dt);}
            assert!(!a.lively(),"clock stays busy at dt={dt}");
        }
    }
}

#[test]
fn history_color_uses_snapshot_age() {
    let mut n=demo().at(2).clone();n.cache=0;
    n.modified=now()-190*DAY;
    assert_eq!(crate::city::Class::of(&n,0),crate::city::Class::Old);
    assert_eq!(crate::city::Class::of(&n,now()-20*DAY),crate::city::Class::Folder);
}

#[test]
fn cart_fits_even_when_files_need_two_pages() {
    let mut a=App::new();
    let first=a.live.at(1).clone();
    let live=std::sync::Arc::get_mut(&mut a.live).unwrap();live.nodes.truncate(1);
    live.nodes.extend(std::iter::repeat(first).take(200));
    live.nodes[0].end=201;
    a.cart=(1..=200).collect();
    a.action(Action::Cart);a.action(Action::Choose(199));a.action(Action::Preview);
    assert_eq!(a.page(),0);assert!(a.page_size()>=a.marked.len());
    assert!(crate::city::rings(a.marked.len())>=7);
}
#[test]
fn growth_fix_tracks_current_subfolder(){
    let root=fixture("alert-target");
    let child=root.join("projects");fs::create_dir(&child).unwrap();
    let mut a=App::new();a.install(scan_it(&root));
    a.action(Action::Dive);
    assert_eq!(a.live.path(a.folder),child);
    a.action(Action::Alerts);a.action(Action::AlertTrack);
    let tracked=a.schedule.draft.folders.last().cloned();
    fs::remove_dir_all(&root).unwrap();
    assert!(tracked==Some(child),"wrong target for tracking");
}
#[test]
fn disk_reports_are_keyboard_accessible_and_cannot_trigger_cleanup(){
    let mut a=App::new();
    let mut ui=Art::default();
    a.welcome();
    crate::input::key(&mut a,b'M');
    assert_eq!(a.dialog,Dialog::Space);
    assert!(!a.welcome);
    a.action(Action::Preview);
    assert!(a.fx.is_none());
    crate::input::key(&mut a,27);
    for (w,h) in [(960,600),(1920,1080),(3440,1440)]{
        for side in [true,false]{
            a.side=side;
            ui.begin(Art::fit(w,h));a.paint(&mut ui);
            for action in [Action::SpaceReport,Action::Alerts,Action::Reports,Action::Vault]{
                let z=a.zones.iter().find(|z|z.4==action).unwrap();
                assert_eq!(a.hit((z.0+z.2*0.5,z.1+z.3*0.5)),action);
            }
        }
    }
    crate::input::key(&mut a,b'J');
    assert_eq!(a.dialog,Dialog::Alerts);
    a.action(Action::AlertDemo);
    assert!(a.alerts.sample);
    a.action(Action::AlertClear);a.action(Action::AlertClear);
    assert_eq!(a.alerts.events.len(),3);
    a.action(Action::AlertReview(0));
    assert!(a.dates.is_none());
    a.action(Action::Toggle);
    assert!(a.cart.is_empty());
    crate::input::key(&mut a,b'J');
    assert_eq!(a.dialog,Dialog::None);
    assert!(!a.alerts.sample);
}
#[test]
fn settings_and_clicks_stay_in_their_mode(){
    let mut a=App::new();let mut ui=Art::default();
    a.action(Action::Settings);
    assert_eq!(a.dialog,Dialog::Settings);
    assert!(!a.auto_clip);
    for(w,h)in [(960,600),(1920,1080),(3440,1440)]{
        ui.begin(Art::fit(w,h));a.paint(&mut ui);
        for cmd in [Action::Quality(1),Action::Quality(2),Action::Threads(6),Action::Threads(12),Action::AutoClip,Action::Cancel]{
            let z=a.zones.iter().find(|z|z.4==cmd).unwrap();
            assert_eq!(a.hit((z.0+z.2*0.5,z.1+z.3*0.5)),cmd);
        }
    }
    a.action(Action::Quality(1));a.action(Action::Threads(12));a.action(Action::AutoClip);
    assert!(a.auto_clip&&a.quality==1&&a.threads==12);
    a.action(Action::Preview);assert!(a.fx.is_none());
    a.action(Action::Cancel);assert_eq!(a.dialog,Dialog::None);
}
#[test]
fn worker_limits_and_same_scan(){
    assert_eq!(workers(0,16,false),12);assert_eq!(workers(0,16,true),6);
    assert_eq!(workers(0,1,false),1);assert_eq!(workers(6,16,false),6);
    let path=std::env::current_dir().unwrap().join("src");
    let a=scan_with(&path,Arc::default(),6).unwrap();
    let b=scan_with(&path,Arc::default(),12).unwrap();
    assert_eq!(a.at(0).files,b.at(0).files);assert_eq!(a.at(0).sig,b.at(0).sig);
}
#[test]
fn geometry_cache_holds_and_invalidates(){
    let mut a=App::new();let mut ui=Art::default();
    ui.begin((W,H,1.));a.time=40.;a.paint(&mut ui);
    let rev=a.scene.revision;
    assert!(!a.scene.fixed.cube.is_empty());
    a.time+=0.1;ui.begin((W,H,1.));a.paint(&mut ui);
    assert_eq!(a.scene.revision,rev);
    a.action(Action::Choose(3));ui.begin((W,H,1.));a.paint(&mut ui);
    assert_ne!(a.scene.revision,rev);
    let next=a.scene.revision;a.action(Action::Preview);a.time+=2.;
    ui.begin((W,H,1.));a.paint(&mut ui);
    assert_ne!(a.scene.revision,next)
}
#[test]
fn file_and_directory_guards_propagate_separately(){
    let root=fixture("guard-levels");
    let safe=root.join("safe");let blocked=root.join("child");
    fs::create_dir(&safe).unwrap();fs::create_dir_all(blocked.join("dir").join(".GiT")).unwrap();
    fs::write(safe.join("ok.bin"),b"sample").unwrap();
    let t=scan_it(&root);
    let a=t.at(0).children().find(|&id|t.at(id).name=="safe").unwrap();
    let b=t.at(0).children().find(|&id|t.at(id).name=="child").unwrap();
    assert!(shell::allowed(&t,a));assert!(!shell::allowed(&t,b));
    assert!(t.at(0).guarded);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn languages_change_only_display_data(){
    use crate::lang;
    let restore=lang::selected();
    let mut a=App::new();a.action(Action::Settings);
    for (i,&tag) in lang::CODES.iter().enumerate(){
        a.action(Action::Languages);
        a.action(Action::Language(i));
        assert_eq!(lang::CODES[lang::current()],tag);
        assert_eq!(a.live.at(0).title(),tr!(Projects));
        assert_eq!(a.live.at(1).title(),"node_modules");
        for (battery,n) in [(true,0),(false,0),(false,6),(true,12)]{
            let note=crate::ui::speed_note(n,battery);
            assert!(note.contains(&worker_count(n,battery).to_string()),"{tag} {note}");
            assert_eq!(note,if n!=0{msg!(ManualNote,n)}else if battery{
                msg!(BatteryNote,worker_count(0,true))
            }else{msg!(AutoNote,worker_count(0,false))});
        }
    }
    a.action(Action::Languages);a.action(Action::Language(lang::AUTO));
    assert_eq!(lang::current(),lang::system());
    let root=fixture("names");let file=root.join("Örnek veri.txt");fs::write(&file,b"ok").unwrap();
    a.install(scan_it(&root));
    a.action(Action::Toggle);
    let list=a.cart.clone();
    a.action(Action::Settings);a.action(Action::Languages);a.action(Action::Language(1));
    assert_eq!(a.live.path(a.id()),file);assert_eq!(a.cart,list);
    fs::remove_file(file).unwrap();fs::remove_dir(root).unwrap();lang::set(restore);
}

#[test]
fn translated_ui_fits_and_displays_all_messages(){
    use crate::lang;
    let restore=lang::selected();let mut a=App::new();let mut ui=Art::default();
    for (i,&tag) in lang::CODES.iter().enumerate(){
        lang::set(i);
        a.install(demo());
        if cfg!(not(debug_assertions)){
            let mut absent=std::collections::BTreeSet::new();
            for row in lang::TEXTS{
                for ch in row[i].chars(){
                    if crate::draw::resolve(ch).1!=ch{absent.insert(ch);}
                }
            }
            println!("{tag} missing glyphs: {absent:?}");
        }
        for (w,h) in [(960,600),(1920,1080),(3440,1440)]{
            let dims=Art::fit(w,h);a.view=(dims.0,dims.1);
            for dialog in [Dialog::None,Dialog::Settings,Dialog::Languages]{
                a.dialog=dialog;ui.begin(dims);
                let mut zones=vec![];crate::ui::paint(&a,&mut ui,&mut zones);
                for z in zones{
                    assert!(z.0>=-1.&&z.1>=-1.&&z.0+z.2<=dims.0+1.&&z.1+z.3<=dims.1+1.,"{tag} {dialog:?} {:?}",z.4);
                }
            }
        }
        for &key in &[tr!(Warning),tr!(Question),tr!(ScanSpeed),tr!(ManualNote),tr!(AutoNote)]{assert!(!key.is_empty())}
    }
    lang::set(restore);
}
