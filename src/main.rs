#![cfg_attr(windows, windows_subsystem = "windows")]
#[macro_use]mod lang;
mod input;
mod scan_session;
mod archive;
mod report;
mod space;
mod duplicates;
mod forecast;
mod search;
mod platform;
#[cfg(windows)]mod win;
#[cfg(unix)]#[path="desktop.rs"]mod win;
mod watcher;
mod schedule;
mod notify;
mod dates;
mod live;
mod app;mod clip;mod arch;mod camera;mod city;mod draw;mod fx;mod gpu;mod history;mod mesh;mod mood;mod parts;mod scan;mod shell;mod sign;mod ui;
use std::{ffi::{OsStr,OsString},io::Write,path::PathBuf};
use app::{Action,App};
use mood::Phase;
fn example(args:&[String])->Option<live::Scenario>{
    args.iter().find_map(|s|match s.as_str(){
        "--game-demo"=>Some(live::Scenario::Game),
        "--zip-demo"=>Some(live::Scenario::Zip),
        "--npm-demo"=>Some(live::Scenario::Npm),
        _=>None,
    })
}

/// Check the requested data source and destination before a scan, watcher,
/// window or clip encoder can start. The picker itself is not a recording.
fn validate_modes(args:&[String],has_path:bool)->Result<(),String>{
    let has=|k:&str|args.iter().any(|a|a==k);
    let multiple=|modes:&[&str]|modes.iter().filter(|k|has(k)).count()>1;
    let picker=has("--demos");
    let demo=picker||example(args).is_some();
    let report=has("--missing-gb")||has("--system-space")||has("--alerts")||has("--reports")||has("--vault");
    let archive=args.iter().any(|s|s.starts_with("--archive="));
    let search=args.iter().any(|s|s.starts_with("--search="));
    let tools=has("--duplicates")||has("--similar")||has("--forecast")||search||archive;
    if multiple(&["--demos","--game-demo","--zip-demo","--npm-demo","--live","--compare-history"])
        || multiple(&["--movie","--still","--clip","--count","--bench"])
        || (report && (!has("--still")||demo||tools||has("--live")||has("--compare-history")
            ||has("--scanning")||has("--settings")||has("--languages")||has("--disk")||has("--cart")
            ||has("--clean")||has("--welcome")||has("--guide")||has("--guide-tools")||has("--controls")
            ||args.iter().any(|s|s.starts_with("--history="))||multiple(&["--missing-gb","--system-space","--alerts","--reports","--vault"])))
        || ((archive||has("--similar"))&&(!has("--still")||search||has("--duplicates")||has("--forecast")
            ||has("--live")||has("--compare-history")||has("--scanning")||has("--clean")||(archive&&has("--similar"))))
        || (demo && (has_path||has("--scanning")||has("--count")||has("--bench")||tools))
        || (picker && (has("--movie")||has("--clip")||has("--analyze")))
        || (has("--compare-history") && (has("--movie")||has("--clip")||has("--count")||has("--bench")))
        || (has("--live") && (has("--count")||has("--bench")))
    {
        return Err(tr!(ConflictingModes).into())
    }
    Ok(())
}
/// Renders without a window and writes raw BGRA frames to standard output.
fn export(movie:bool,opts:&[String],path:Option<PathBuf>)->Result<(),String>{
    let has=|k:&str|opts.iter().any(|a|a==k);
    let text=|k:&str|opts.iter().find_map(|s|s.strip_prefix(k));
    let value=|k:&str|text(k).and_then(|s|s.parse::<f32>().ok());
    let mut a=App::new();let scanning=has("--scanning");a.quality=quality(opts);a.threads=thread_option(opts)?;a.battery=has("--battery")||(!has("--ac")&&win::saving_power());
    if has("--compare-history") && !movie {
        a.open_dates(path.clone().ok_or(tr!(PickFolder))?,false,true);
        if !has("--pick-dates") {
            if !a.dates.as_ref().is_some_and(|p|p.ready()) {return Err(tr!(CompareNeed).into())}
            a.action(Action::Dates(dates::Command::Compare));
            let session=a.monitor.as_mut().ok_or(tr!(ReadHistory))?;
            if has("--before") {session.edit_analysis(live::analysis::Command::Side(false));}
        }
    }else if let Some(kind)=example(opts) {
        a.action(Action::PlayDemo(kind));
    }else if has("--demos"){
        a.welcome();
    }else if has("--live") {
        a.watch(path.clone().ok_or(tr!(LivePick))?);
        live::wait_for_capture(a.monitor.as_mut().ok_or(tr!(LiveNone))?,live::seconds(opts,if movie{10.}else{0.})?)?;
    }else if let Some(p)=path.clone().filter(|_|!scanning){let tree=scan::scan_with(&p,Default::default(),scan::worker_count(a.threads,a.battery))?;a.install(tree)}
    if has("--analyze") && !movie && !has("--compare-history") {
        let session=a.monitor.as_mut().ok_or(tr!(LiveNone))?;
        if !session.recording().ready() {return Err(tr!(RangeUnavailable).into())}
        let end=session.recording().frames.last().unwrap().elapsed;
        let stamp=|key:&str,default:f32|text(key).map_or(Ok(default),|v| v.parse::<f32>().map_err(|_|tr!(BadTime)));
        if !session.analyze_seconds(stamp("--start=",0.)?,stamp("--end=",end)?) {
            return Err(tr!(BadTime).into())
        }
        if has("--spike"){session.edit_analysis(live::analysis::Command::Spike)}
        if has("--before"){session.edit_analysis(live::analysis::Command::Side(false))}
    }
    let(w,h)=text("--size=").and_then(|s|{let(w,h)=s.split_once('x')?;Some((w.parse().ok()?,h.parse().ok()?))}).unwrap_or((1920,1080));
    // Art::fit has a minimum scale of 0.05. Keep virtual UI and bloom targets valid.
    if w<84||h<48{return Err(tr!(TooSmall).into())}
    let mut gpu=pollster::block_on(gpu::Gpu::new(Default::default(),w,h,has("--measure"),a.quality))?;
    let out=std::io::stdout();let mut sink=out.lock();
    let mut shoot=|a:&mut App,gpu:&mut gpu::Gpu|->Result<(),String>{
        gpu.art.begin(draw::Art::fit(w,h));a.paint(&mut gpu.art);gpu.render(&mut a.scene)?;
        let mut status=Ok(());
        gpu.capture(|p|if status.is_ok(){status=sink.write_all(p)});
        status.map_err(|e|e.to_string())
    };
    if movie{
        let fps=value("--fps=").unwrap_or(60.);
        let from=value("--from=").unwrap_or(0.);let to=value("--to=").unwrap_or(FILM);
        if !(fps.is_finite()&&fps>0.&&from>=0.&&from<to&&to<=FILM){return Err(tr!(BadTime).into())}
        if has("--live") || example(opts).is_some() {
            let session=a.monitor.as_mut().ok_or(tr!(LiveNone))?;
            if !session.replay() {return Err(tr!(LiveNoData).into())}
            let duration=session.recording().movie_duration(session.speed());
            let tail=session.recording().export_tail(has("--preview"));
            if let Some(name)=session.root.file_name(){session.root=PathBuf::from(name)}
            a.cam.cx=(draw::Art::fit(w,h).0+live::PANEL)*0.5;
            let opening=session.recording().opening();
            for i in 0..((opening+duration+tail)*fps)as u32 {
                a.advance(1./fps);
                let t=i as f32/fps;
                a.monitor.as_mut().ok_or(tr!(LiveNone))?.movie_time(t,duration,has("--preview"));
                if t>=from && t<to {shoot(&mut a,&mut gpu)?;}
            }
        }else{film(&mut a,fps,from,to,&mut |a|shoot(a,&mut gpu))?;}
    }else{
        a.view={let(x,y,_)=draw::Art::fit(w,h);(x,y)};
        if let Some(p)=text("--phase=").and_then(|s|match s{"gece"|"night"=>Some(Phase::Night),"gunduz"|"day"=>Some(Phase::Day),_=>None}){a.phase=p;a.hour=p.hour();}
        let settle=|a:&mut App,t:f32|for _ in 0..(t*30.)as u32{a.advance(1./30.)};
        let frame_time=if example(opts).is_some() && !has("--analyze"){
            value("--demo-at=").map(|v|v.clamp(0.,FILM))
        }else{None};
        if frame_time.is_none(){settle(&mut a,6.);}
        if has("--demos"){a.action(Action::Demos);}
        if let Some(name)=text("--archive="){
            let id=(1..a.live.nodes.len() as u32).find(|&id|!a.live.at(id).dir() && a.live.path(id)==a.live.root.join(name))
                .ok_or(tr!(NoItems))?;
            a.open_archive(id,true)?;
        }
        if has("--duplicates")||has("--similar")||has("--forecast")||text("--search=").is_some() {
            use app::insights::Command;
            if a.monitor.is_some() || scanning {return Err(tr!(SelectLocal).into());}
            if has("--duplicates")||has("--similar"){
                a.action(Action::Duplicates);
                if has("--similar"){a.action(Action::Insight(Command::Similar));}
                if !a.live.sample{a.action(Action::Insight(Command::Verify));}
            }else if has("--forecast"){
                let days=text("--horizon=").unwrap_or("30").parse::<u32>().map_err(|_|tr!(BadTime))?;
                let index=forecast::HORIZONS.iter().position(|&n|n==days).ok_or(tr!(BadTime))?;
                a.action(Action::Forecast);a.action(Action::Insight(Command::Horizon(index)));
            }else if let Some(q)=text("--search="){
                a.action(Action::Search);a.search_text(q);
            }
            while a.insights.as_ref().is_some_and(|p|p.pending()) {
                std::thread::sleep(std::time::Duration::from_millis(10));a.advance(0.01);
            }
        }
        if has("--welcome") && path.is_none() && a.insights.is_none(){a.welcome();}
        if has("--list"){a.side=true;}
        if has("--cache"){a.action(Action::Caches)}
        if has("--cart"){
            a.action(Action::Toggle);a.action(Action::Review);
            while a.vault.measuring(){std::thread::sleep(std::time::Duration::from_millis(5));a.vault.poll_estimate();}
        }
        if has("--disk"){a.action(Action::Disks)}
        if has("--settings")||has("--languages"){a.action(Action::Settings)}
        if has("--settings")&&has("--automatic"){a.action(Action::Scheduling)}
        if has("--languages"){a.action(Action::Languages)}
        if has("--missing-gb"){a.action(Action::SpaceReport)}
        if has("--reports"){a.action(Action::Reports)}
        if has("--vault"){a.action(Action::Vault)}
        if has("--system-space"){
            a.action(Action::SpaceReport);a.action(Action::SystemSpace);
            while a.system_space.pending(){std::thread::sleep(std::time::Duration::from_millis(15));a.system_space.poll();}
        }
        if has("--alerts"){
            if a.live.sample{
                a.alerts=schedule::alerts::Log::demo();
                a.dialog=app::Dialog::Alerts;
            }else{a.action(Action::Alerts)}
        }
        if has("--over"){a.action(Action::Overhead)}
        if let Some(i)=value("--history="){a.action(Action::History(i as usize))}
        if let Some(i)=value("--choose="){let side=a.side;a.action(Action::Choose(i as usize));a.side=side;}
        let settle_time=frame_time.unwrap_or(if a.welcome{5.3}else{4.});
        a.hide=has("--clean");settle(&mut a,settle_time);
        if let Some(t)=value("--effect="){a.preview();settle(&mut a,t);}
        if let Some(t)=value("--intro="){a.open_show();settle(&mut a,t);}
        if let Some(p)=path.filter(|_|scanning){a.request(p);std::thread::sleep(std::time::Duration::from_millis(1100));settle(&mut a,0.6);}
        if let Some(v)=value("--zoom="){a.cam.zoom=v}
        if let Some(v)=value("--angle="){a.cam.angle=v}
        if let Some(v)=value("--pitch="){a.cam.pitch=v}
        if let Some(v)=value("--hour="){a.hour=v}
        if let Some((x,y))=text("--mouse=").and_then(|s|{let(x,y)=s.split_once(',')?;Some((x.parse().ok()?,y.parse().ok()?))}){
            let z=(a.cam.zoom,a.cam.pitch);a.mouse=(x,y);a.advance(0.001);(a.cam.zoom,a.cam.pitch)=z;
        }
        if has("--guide")||has("--guide-tools")||has("--controls"){
            a.action(Action::Guide);
            if has("--guide-tools"){a.action(Action::GuideTab(app::GuidePage::Tools));}
            if has("--controls"){a.action(Action::GuideTab(app::GuidePage::Controls));}
        }
        shoot(&mut a,&mut gpu)?;
        if has("--measure"){for _ in 0..40{shoot(&mut a,&mut gpu)?;}if let Some(t)=gpu.timings(){eprintln!("{t} | {} objects | {} instance bytes",a.scene.count(),gpu.last_upload);}}
    }
    Ok(())
}
/// Length of the trailer in seconds.
const FILM:f32=36.;
/// The trailer: opening flight, demolition, a day passing and the working view.
fn film(a:&mut App,fps:f32,from:f32,to:f32,shoot:&mut dyn FnMut(&mut App)->Result<(),String>)->Result<(),String>{
    let cues:[(f32,fn(&mut App));11]=[
        (0.,|a|{a.open_show();a.demo_loop=false;}),
        (6.4,|a|a.preview()),
        (14.8,|a|{a.stop();a.phase=Phase::Night;}),
        (16.0,|a|a.zoom=17.),
        (19.2,|a|{a.phase=Phase::Day;}),
        (23.2,|a|{a.phase=Phase::Dusk;a.zoom=21.5;}),
        (25.6,|a|{let i=2;a.action(Action::Choose(i));}),
        (27.4,|a|a.action(Action::Choose(4))),
        (29.0,|a|a.action(Action::Caches)),
        (30.6,|a|a.action(Action::Today)),
        (31.2,|a|{a.side=false;a.zoom=14.;a.phase=Phase::Night;}),
    ];
    let mut next=0;
    for i in 0..(to*fps)as u32{
        let t=i as f32/fps;
        while next<cues.len()&&t>=cues[next].0{cues[next].1(a);next+=1;}
        // A slow turn while the clock runs.
        if(16.0..25.0).contains(&t)||t>31.2{a.cam.angle+=0.055/fps;}
        a.advance(1./fps);
        if t>=from{shoot(a)?}
    }
    Ok(())
}
fn quality(args:&[String])->usize{
    if args.iter().any(|a|a=="--eco"){2}else if args.iter().any(|a|a=="--balanced"){1}else{0}
}
fn thread_option(args:&[String])->Result<usize,String>{
    match args.iter().find_map(|s|s.strip_prefix("--workers=")){
        Some(v)=>v.parse::<usize>().ok().filter(|n|(1..=12).contains(n)).ok_or_else(||tr!(BadWorkers).into()),
        None=>Ok(0)
    }
}
/// Keep directory values separate from flags. In particular a misspelled or
/// incomplete real scan must never silently become a successful demo report.
#[derive(Default, Debug)]
struct Invocation {
    flags:Vec<String>,
    path:Option<PathBuf>,
    output:Option<PathBuf>,
}

fn inline_path(arg:&OsStr, prefix:&str)->Option<PathBuf>{
    if !arg.as_encoded_bytes().starts_with(prefix.as_bytes()){return None}
    // Both prefixes are ASCII. Preserve the native filename, including
    // non-UTF-8 filenames on Unix, instead of converting it through String.
    #[cfg(unix)] {
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(OsStr::from_bytes(&arg.as_bytes()[prefix.len()..])))
    }
    #[cfg(windows)] {
        use std::os::windows::ffi::{OsStrExt,OsStringExt};
        Some(PathBuf::from(OsString::from_wide(&arg.encode_wide().skip(prefix.len()).collect::<Vec<_>>())))
    }
}

fn parse_invocation(raw:&[OsString])->Result<Invocation,String>{
    let mut command=Invocation::default();
    let mut iter=raw.iter().enumerate();
    while let Some((i,arg))=iter.next(){
        let is_out=arg=="--output" || arg.as_encoded_bytes().starts_with(b"--output=");
        let positional=i==0 && !arg.as_encoded_bytes().starts_with(b"--");
        if positional || is_out || arg=="--path" || arg.as_encoded_bytes().starts_with(b"--path="){
            let key=if is_out{"--output"}else{"--path"};
            let slot=if is_out{&mut command.output}else{&mut command.path};
            let error=||format!("{key} · {}",tr!(SelectPath));
            if slot.is_some(){return Err(error())}
            let value=if positional{PathBuf::from(arg)}
                else if arg==key{PathBuf::from(iter.next().ok_or_else(error)?.1)}
                else{inline_path(arg,if is_out{"--output="}else{"--path="}).ok_or_else(error)?};
            if value.as_os_str().is_empty() || value.as_os_str().as_encoded_bytes().starts_with(b"--"){
                return Err(error())
            }
            *slot=Some(std::path::absolute(value).map_err(|_|error())?);
        }else{
            command.flags.push(arg.to_string_lossy().into_owned());
        }
    }
    let formats=command.flags.iter().filter(|f|*f=="--report"||f.starts_with("--report=")).count();
    if formats>1{return Err(tr!(ConflictingModes).into())}
    let report=formats==1;
    if report!=command.output.is_some(){return Err(format!("--output · {}",tr!(ReportOutput)))}
    if report{
        for flag in &command.flags{
            if !matches!(flag.as_str(),"--report=pdf"|"--report=csv"|"--verify-copies"|"--names")
                && !flag.starts_with("--workers=") && !flag.starts_with("--lang="){
                return Err(tr!(ConflictingModes).into())
            }
        }
    }
    Ok(command)
}

fn start(command:Invocation)->Result<(),String>{
    let Invocation{flags,path,output}=command;
    let args=flags.as_slice();
    validate_modes(args,path.is_some())?;
    let has=|k:&str|args.iter().any(|s|s==k);
    let movie=has("--movie");let bench=has("--bench");
    let threads=thread_option(args)?;
    let modes=["--ntfs-mft","--ntfs-preview","--automatic-scan","--standard-scan"]
        .iter().filter(|k|has(k)).count();
    if modes>1 || (modes!=0 && !has("--count")) {
        return Err(tr!(ConflictingModes).into())
    }
    if has("--report=csv")||has("--report=pdf"){
        let out=output.filter(|p|p.is_dir()).ok_or(tr!(ReportOutput))?;
        let mut a=App::new();
        if let Some(root)=path{
            a.install(scan::scan_with(&root,Default::default(),scan::worker_count(threads,win::saving_power()))?);
            let current=history::Volume::at(&root,a.cap);
            if let Some(base)=history::base(){
                let (snaps,complete)=history::all(&base,&root);
                if !complete{eprintln!("DiskSpire: {}",tr!(HistoryPartial));}
                for snap in snaps{
                    if let Some((bytes,volume))=history::summary(&snap,&root){
                        if matches!((current,volume),(Some(v),Some(w)) if v.id!=w.id){continue}
                        a.series.push(bytes);a.snaps.push(snap);
                    }
                }
            }
        }
        let output=report::Job::new(a.live,a.cap,a.snaps,a.series,has("--names"),has("--verify-copies"))
            .save(&out,has("--report=pdf"))?;
        println!("{}",output.display());
        return Ok(())
    }
    if movie||has("--still"){export(movie,args,path)}
    else if has("--clip")&&(has("--live")||example(args).is_some()){
        let session=if let Some(kind)=example(args) {live::Session::example(kind)}else{
            let root=path.ok_or(tr!(LivePick))?;
            let seconds=live::seconds(args,30.)?;
            let mut session=live::Session::start(root,scan::worker_count(threads,win::saving_power()));
            live::wait_for_capture(&mut session,seconds)?;
            session
        };
        let rec=session.recording();
        if !rec.ready(){return Err(tr!(LiveNoData).into())}
        let last=rec.frames.last().unwrap();
        println!("{} samples, {} -> {} bytes, {} files, {} skipped",rec.frames.len(),rec.baseline(),last.total,last.files,last.skipped);
        let recording=if has("--names"){rec.clone()}else{rec.anonymous()};
        let export=clip::Export::Replay{recording,preview:has("--preview")};
        drop(session);
        export.save().map(|_|())
    }
    else if has("--clip"){
        let mut a=App::new();
        if let Some(p)=path{
            a.install(scan::scan_with(&p,Default::default(),scan::worker_count(threads,win::saving_power()))?)
        }
        let job=clip::Job::for_view(&a,false).ok_or(tr!(NoItems))?;
        job.save().map(|_|())
    }
    else if has("--count"){
        let mode=if has("--ntfs-mft"){scan::Method::Mft}
            else if has("--standard-scan"){scan::Method::Standard}
            else if has("--ntfs-preview") || has("--automatic-scan"){scan::Method::Automatic}
            else{scan_session::default_method()};
        path.ok_or(tr!(PickFolder).to_string()).and_then(|p|{
            scan_session::run(&p,Default::default(),scan::worker_count(threads,win::saving_power()),mode)
        }).map(|t|{
            let n=t.at(0);println!("{} files, {} directories, {} bytes, {} skipped, {} candidates, {:.3} s",n.files,t.nodes.iter().filter(|n|n.dir()).count(),n.bytes,n.skipped,t.factories(0).len(),t.elapsed);
            let s=t.space;
            println!("method={:?}",t.method);
            if s.drive_errors>0{println!("drive_errors={}",s.drive_errors);}
            if let Some(total)=t.admin_bytes{println!("mft_logical_bytes={total}");}
            println!("path_bytes={} hardlink_bytes={} allocated_bytes={} unknown_files={} unknown_bytes={} savings_bytes={} slack_bytes={}",
                s.paths,s.repeated,s.allocated,s.unavailable,s.unknown,s.savings,s.slack);
        })
    }else{
        #[cfg(target_os="linux")]
        platform::prepare_display();
        unsafe{win::run(win::Options{path,bench,watch:has("--live")&&!bench,example:example(args).filter(|_|!bench),demos:has("--demos")&&!bench,
            compare:has("--compare-history")&&!bench,full:has("--full"),measure:has("--measure"),threads,quality:quality(args)})}
    }
}
fn main(){
    let raw:Vec<_>=std::env::args_os().skip(1).collect();
    let args:Vec<_>=raw.iter().map(|s|s.to_string_lossy().into_owned()).collect();
    #[cfg(windows)]
    if args.iter().any(|arg| arg=="--ntfs-helper") {
        // The helper has no GUI, persistent output, shell actions or fallback.
        std::panic::set_hook(Box::new(|_|{}));
        if args.first().map(String::as_str)!=Some("--ntfs-helper") || scan::ntfs::helper(&args).is_err(){
            std::process::exit(1)
        }
        return
    }
    // The scheduled entry point has no UI, error popups or user path arguments.
    if args.iter().any(|a|a=="--scheduled-scan") {
        std::panic::set_hook(Box::new(|_|{}));
        if args.len()!=1 || schedule::run().is_err() {std::process::exit(1)}
        return
    }
    if let Some(tag)=args.iter().find_map(|s|s.strip_prefix("--lang=")){
        lang::set(lang::language(tag).unwrap_or(1));
    }
    let has=|k:&str|args.iter().any(|s|s==k);
    let frames=has("--movie")||has("--still");
    let quiet=frames||has("--bench")||has("--count")||has("--clip")
        ||has("--report")||args.iter().any(|s|s.starts_with("--report="));
    #[cfg(windows)]
    let readable=(quiet||has("--language-info"))&&win::use_terminal(!frames);
    if has("--language-info"){
        println!("{} {} | DiskSpire {} | {}",platform::NAME,lang::system_locale(),lang::CODES[lang::current()],lang::NAMES[lang::current()]);
        return
    }
    // Without a terminal or a redirected stream, only a file is left for an error.
    #[cfg(windows)]
    let report=move|text:&str|{
        if readable{eprintln!("DiskSpire: {text}")}
        else if quiet{let _=std::fs::write("DiskSpire-error.txt",text);}
        else{win::error(text)}
    };
    #[cfg(unix)]
    let report=move|text:&str|if quiet{eprintln!("DiskSpire: {text}")}else{win::error(text)};
    std::panic::set_hook(Box::new(move|p|{
        #[cfg(windows)]
        report(&p.to_string());
        #[cfg(unix)]
        eprintln!("DiskSpire: {p}");
    }));
    if let Err(e)=parse_invocation(&raw).and_then(start){
        report(&e);
        std::process::exit(1)
    }
}
#[cfg(test)]mod tests;

#[cfg(test)]
mod mode_tests {
    use super::*;

    fn parse(flags:&[&str])->Result<Invocation,String>{
        parse_invocation(&flags.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn reports_accept_both_path_forms_and_preserve_spaces_and_equals(){
        let expected=std::path::absolute("İndirilen = 2").unwrap();
        for args in [
            vec!["--report=csv","--path","İndirilen = 2","--output","reports"],
            vec!["--path=İndirilen = 2","--report=pdf","--output=reports"],
            vec!["İndirilen = 2","--output=reports","--report=csv"],
        ]{
            let parsed=parse(&args).unwrap();
            assert_eq!(parsed.path.as_ref(),Some(&expected));
            assert_eq!(parsed.output,Some(std::path::absolute("reports").unwrap()));
        }
        assert!(parse(&["--report=csv","--output=reports"]).unwrap().path.is_none());
    }

    #[test]
    fn invalid_source_or_destination_never_becomes_a_demo_report(){
        for args in [
            vec!["--path"],vec!["--path="],vec!["--path",""],vec!["--path","--names"],
            vec!["--path=a","--path","b"],vec!["--paht=real"],vec!["--path","a","b"],
            vec!["--output=two"],vec!["--report=pdf"],vec!["--still"],
        ]{
            let mut cmd=vec!["--report=csv","--output","reports"];
            cmd.extend(args);
            assert!(parse(&cmd).is_err(),"{cmd:?}");
        }
        assert!(parse(&["--report=pdf","--output="]).is_err());
        assert!(parse(&["--report=pdf","--path","--output","reports"]).is_err());
        assert!(parse(&["--report","--output","reports"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn inline_paths_preserve_native_bytes(){
        use std::os::unix::ffi::{OsStrExt,OsStringExt};
        let raw=OsString::from_vec(b"--path=/data/\xff".to_vec());
        assert_eq!(parse_invocation(&[raw]).unwrap().path.unwrap().as_os_str().as_bytes(),b"/data/\xff");
    }

    #[test]
    fn conflicting_modes_fail_before_accessing_a_path_or_rendering(){
        for flags in ["--demos --live --movie", "--demos --clip", "--demos --movie",
            "--demos --count", "--demos --npm-demo", "--zip-demo --game-demo",
            "--game-demo --live --clip", "--npm-demo --compare-history", "--demos --duplicates",
            "--movie --still", "--live --compare-history","--still --missing-gb --alerts",
            "--still --alerts --forecast","--movie --missing-gb","--still --alerts --game-demo"] {
            let args=flags.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(validate_modes(&args,false),Err(tr!(ConflictingModes).to_owned()),"{flags}");
        }
        for flag in ["--demos","--npm-demo","--zip-demo","--game-demo"]{
            let args=[flag.to_owned(),"--path".to_owned(),"real-folder".to_owned()];
            assert_eq!(validate_modes(&args,true),Err(tr!(ConflictingModes).to_owned()),"{flag}");
        }
    }

    #[test]
    fn documented_picker_replay_and_scan_combinations_remain_valid(){
        for flags in ["--demos", "--demos --still", "--npm-demo --clip --names --preview",
            "--zip-demo --movie", "--game-demo --still --analyze", "--live --movie --path downloads",
            "--live --clip --path downloads", "--compare-history --still --path downloads",
            "--count --path downloads", "--bench --measure", "--still --duplicates --path downloads",
            "--still --alerts","--still --missing-gb --path downloads"] {
            let args=flags.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            assert!(validate_modes(&args,flags.contains("--path")).is_ok(),"{flags}");
        }
    }
}
