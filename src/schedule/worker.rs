//! One invocation, one low-priority worker, no window or GPU. The OS owns
//! the timer. Check the opt-in again between folders.
use super::{base, check_dir, local_folder, lock, write_atomic, Config, STATUS};
use crate::{history, scan};
use std::{fs, path::Path, time::{Duration,Instant}};
#[cfg(windows)]
use windows_sys::Win32::System::{
    Power::{GetSystemPowerStatus,SYSTEM_POWER_STATUS},
    Threading::{GetCurrentProcess, SetPriorityClass, PROCESS_MODE_BACKGROUND_BEGIN, IDLE_PRIORITY_CLASS},
};
const RESUME: &str = "scan-progress.txt";

#[cfg(windows)]
fn on_battery()->bool {
    let mut power:SYSTEM_POWER_STATUS=unsafe{std::mem::zeroed()};
    unsafe { GetSystemPowerStatus(&mut power)!=0 && power.ACLineStatus==0 }
}

#[derive(Default)]
struct Report { completed:usize, failed:usize, partial:usize }

impl Report {
    // The scheduler may stop the process on input, then restart it at idle.
    // Carry completed roots forward only for this schedule and this period.
    fn resume(dir:&Path,cfg:&Config,at:u64)->(Self,u64) {
        if let Ok(text)=fs::read_to_string(dir.join(RESUME)) {
            let values:Vec<_>=text.split_whitespace().map(str::parse::<u64>).collect();
            if let [Ok(start),Ok(key),Ok(done),Ok(failed),Ok(partial)]=values.as_slice() {
                let count=done.saturating_add(*failed);
                if *key==scan::digest(&cfg.text()) && *start<=at && at-start < cfg.minutes as u64*60
                    && count<cfg.folders.len() as u64 && *partial<=*done {
                    return (Self{completed:*done as usize,failed:*failed as usize,partial:*partial as usize},*start)
                }
            }
        }
        (Self::default(),at)
    }

    fn checkpoint(&self,dir:&Path,cfg:&Config,start:u64)->Result<(),String> {
        let line=format!("{start} {} {} {} {}",scan::digest(&cfg.text()),
            self.completed,self.failed,self.partial);
        write_atomic(dir,RESUME,&line).map_err(|e|e.to_string())
    }

    fn store(&self,dir:&Path,cfg:&Config)->Result<(),String> {
        let line=format!("{} {} {} {} {}",scan::now(),scan::digest(&cfg.folders),
            self.completed,self.failed,self.partial);
        write_atomic(dir,STATUS,&line).map_err(|e|e.to_string())
    }
}

pub(super) fn status(cfg:&Config)->String {
    let Some(text)=base().ok().and_then(|d|fs::read_to_string(d.join(STATUS)).ok()) else {
        return tr!(ScheduleNever).into()
    };
    let values:Vec<_>=text.split_whitespace().map(str::parse::<u64>).collect();
    if let [Ok(at),Ok(hash),Ok(done),Ok(failed),Ok(partial)]=values.as_slice() {
        if *hash==scan::digest(&cfg.folders) {
            let state=if *done==0 {tr!(ScheduleFailed)}
                else if *failed!=0 || *partial!=0 {tr!(SchedulePartial)}else{tr!(ScheduleDone)};
            return format!("{}   ·   {}   ({done}/{})",history::full_stamp(*at),state,cfg.folders.len());
        }
    }
    tr!(ScheduleNever).into()
}

fn run_at(dir:&Path,exe:&Path,mut battery:impl FnMut()->bool) -> Result<(),String> {
    let cfg=Config::read(dir)?;
    // No directory, lock, history or status is created on a default install.
    if !cfg.enabled || cfg.exe!=exe || battery() {return Ok(())}
    check_dir(dir).map_err(|e|e.to_string())?;
    let _guard=lock(dir,"scan.lock").map_err(|e|e.to_string())?;
    let (mut result,start)=Report::resume(dir,&cfg,scan::now());
    let mut cancelled=||battery() || !Config::read(dir).is_ok_and(|c|c==cfg);
    for root in cfg.folders.iter().skip(result.completed+result.failed) {
        if cancelled(){return Ok(())}
        if !local_folder(root) {
            result.failed+=1;
            result.checkpoint(dir,&cfg,start)?;
            continue
        }
        let mut last=Instant::now();
        let data=scan::background::measure(root,||{
            if last.elapsed()<Duration::from_secs(1) {return false}
            last=Instant::now();
            cancelled()
        });
        if cancelled() {return Ok(())}
        match data {
            Ok((tree,count))=>{
                if let Ok(Some(saved))=history::save_with_count(&dir.join("history"),&tree,count) {
                    result.completed+=1;
                    // Report incomplete physical metadata even when the
                    // logical totals have matching exclusions and can compare.
                    let mut partial=tree.at(0).skipped>0 || (cfg.growth && tree.space.unavailable>0);
                    if cfg.growth {
                        partial|=saved.volume.is_none();
                        match super::alerts::record(dir,&tree,saved){
                            Ok(Some(event))=>super::alerts::deliver(dir,&event),
                            Ok(None)=>{},
                            Err(_)=>partial=true,
                        }
                    }
                    if partial{result.partial+=1}
                }else{result.failed+=1;}
            }
            Err(_)=>result.failed+=1,
        }
        if cfg.folders.len()>1 {result.checkpoint(dir,&cfg,start)?;}
    }
    result.store(dir,&cfg)?;
    if result.failed>0 {return Err(tr!(SchedulePartial).into())}
    Ok(())
}

pub fn run() -> Result<(),String> {
    // The dedicated process exits after this call; never lower UI priority.
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    #[cfg(windows)]
    unsafe {
        if SetPriorityClass(GetCurrentProcess(), PROCESS_MODE_BACKGROUND_BEGIN)==0 {
            SetPriorityClass(GetCurrentProcess(), IDLE_PRIORITY_CLASS);
        }
        run_at(&base()?,&exe,on_battery)
    }
    #[cfg(unix)]
    {
        // SAFETY: 0 addresses only this process. The service definition
        // already sets a low priority, so a denied request is non-fatal.
        unsafe { libc::setpriority(libc::PRIO_PROCESS,0,19); }
        let mut next=Instant::now();
        let mut deferred=false;
        run_at(&base()?,&exe,||{
            if Instant::now()>=next {
                deferred=crate::platform::saving_power() || !super::task::idle_enough();
                next=Instant::now()+Duration::from_secs(5);
            }
            deferred
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::Fixture;

    #[test]
    fn disabled_moved_or_battery_means_no_scan() {
        let f=Fixture::new();
        let dir=&f.store;
        let mut cfg=f.config();
        run_at(dir,&cfg.exe,||false).unwrap();
        assert!(!dir.exists());
        cfg.enabled=false;
        cfg.commit(dir,|_|panic!("off by default")).unwrap();
        run_at(dir,&cfg.exe,||false).unwrap();
        cfg.enabled=true;
        cfg.commit(dir,|_|Ok(())).unwrap();
        run_at(dir,&cfg.exe,||true).unwrap();
        run_at(dir,&f.root.join("different.exe"),||false).unwrap();
        assert!(!dir.join("history").exists());
        assert!(!dir.join(STATUS).exists());
    }

    #[test]
    fn scheduled_history_reopens_and_stops_when_disabled() {
        let f=Fixture::new();
        let mut cfg=f.config();
        let file=f.data.join("test.bin");
        fs::write(&file,b"abcd").unwrap();
        cfg.commit(&f.store,|_|Ok(())).unwrap();
        run_at(&f.store,&cfg.exe,||false).unwrap();
        fs::write(&file,b"abcdefghij").unwrap();
        run_at(&f.store,&cfg.exe,||false).unwrap();
        let base=f.store.join("history");
        let snaps=history::list(&base,&f.data);
        assert_eq!(snaps.len(),2);
        assert_eq!(history::total(&snaps[0],&f.data),Some(4));
        assert_eq!(history::total(&snaps[1],&f.data),Some(10));
        for s in &snaps {
            let reading=history::volume(s,&f.data).unwrap();
            assert!(reading.total>10 && reading.free<=reading.total);
        }
        cfg.enabled=false;
        cfg.commit(&f.store,|_|Ok(())).unwrap();
        run_at(&f.store,&cfg.exe,||false).unwrap();
        assert_eq!(history::list(&base,&f.data).len(),2);
        assert_eq!(fs::read(&file).unwrap(),b"abcdefghij");
    }

    #[test]
    fn scheduled_growth_alerts_use_exact_decimal_threshold_without_desktop_delivery() {
        let f=Fixture::new();
        let mut cfg=f.config();
        cfg.growth=true;
        cfg.desktop=false;
        cfg.threshold_mb=100;
        cfg.arm=1;
        let file=f.data.join("download.bin");
        let log=f.store.join("growth-v1.txt");
        let history_dir=f.store.join("history");
        let resize=|size|fs::OpenOptions::new().create(true).truncate(false).write(true)
            .open(&file).unwrap().set_len(size).unwrap();
        let run=|cfg:&Config|{
            assert!(!Config::read(&f.store).unwrap().desktop);
            run_at(&f.store,&cfg.exe,||false).unwrap();
        };
        // Inspect only the isolated fixture's durable log. Log::open() would
        // read the real account's settings and events instead.
        let events=||fs::read_to_string(&log).unwrap().lines()
            .filter(|s|s.starts_with("A\t")).map(str::to_owned).collect::<Vec<_>>();
        let fake_task=|minutes|{assert_eq!(minutes,Some(360));Ok(())};
        cfg.commit(&f.store,fake_task).unwrap();
        resize(7);
        run(&cfg);
        assert!(events().is_empty());
        assert!(fs::read_to_string(&log).unwrap().lines().any(|line|line.starts_with("B\t")));
        resize(100_000_007);
        run(&cfg);
        let first=events();
        assert_eq!(first.len(),1);
        let fields:Vec<_>=first[0].splitn(8,'\t').collect();
        assert_eq!(&fields[2..5],&["7","100000007","0"]);
        assert_eq!(Path::new(fields[7]),f.data);
        run(&cfg);
        assert_eq!(events(),first);
        let snapshots=history::list(&history_dir,&f.data);
        assert_eq!(snapshots.len(),3);
        for i in 0..2{assert_eq!(snapshots[i].id(),fields[i+5].parse().ok());}
        assert_eq!(history::total(&snapshots[2],&f.data),Some(100_000_007));

        // Turning off growth keeps the schedule working and the log intact.
        cfg.growth=false;
        cfg.commit(&f.store,fake_task).unwrap();
        let old_log=fs::read(&log).unwrap();
        resize(0);
        run(&cfg);
        resize(100_000_000);
        run(&cfg);
        let snapshots=history::list(&history_dir,&f.data);
        assert_eq!(snapshots.len(),5);
        assert_eq!(history::total(&snapshots[4],&f.data),Some(100_000_000));
        assert_eq!(fs::read(&log).unwrap(),old_log);
        cfg.enabled=false;
        cfg.commit(&f.store,|minutes|{assert_eq!(minutes,None);Ok(())}).unwrap();
        run(&cfg);
        assert_eq!(history::list(&history_dir,&f.data).len(),5);
        assert_eq!(events(),first);
    }

    #[test]
    fn restart_on_idle_continues_at_next_folder() {
        let f=Fixture::new();
        let mut cfg=f.config();
        let other=f.root.join("second");
        fs::create_dir(&other).unwrap();
        cfg.folders.push(other.clone());
        cfg.commit(&f.store,|_|Ok(())).unwrap();
        // Stop as soon as the first root is safely published.
        run_at(&f.store,&cfg.exe,||f.store.join(RESUME).exists()).unwrap();
        let base=f.store.join("history");
        assert_eq!(history::list(&base,&f.data).len(),1);
        assert_eq!(history::list(&base,&other).len(),0);
        run_at(&f.store,&cfg.exe,||false).unwrap();
        assert_eq!(history::list(&base,&f.data).len(),1);
        assert_eq!(history::list(&base,&other).len(),1);
    }

    #[test]
    fn interruption_does_not_save_a_partial_result() {
        let f=Fixture::new();
        let cfg=f.config();
        cfg.commit(&f.store,|_|Ok(())).unwrap();
        let mut checks=0;
        run_at(&f.store,&cfg.exe,||{checks+=1;checks>2}).unwrap();
        assert!(!f.store.join("history").exists());
    }
}
