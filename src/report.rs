//! Explicit local exports from a frozen scan. Writing and optional file
//! verification happen on a worker. A report never starts a second tree walk.
mod pdf;
use crate::{duplicates,forecast::Forecast,history::{self,Snap},scan::{self,Id,Tree},shell};
use std::{cmp::Reverse,collections::BinaryHeap,fs,io::{self,Write},path::{Path,PathBuf},
    sync::{Arc,atomic::{AtomicBool,Ordering::Relaxed},mpsc::{self,Receiver,TryRecvError}},
    time::{Duration,SystemTime,UNIX_EPOCH}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command{Names,Check,Pick,Csv,Pdf,Open,Stop}
#[derive(Default)]
pub struct Panel{
    pub names:bool,pub check:bool,pub dir:Option<PathBuf>,pub saved:Option<PathBuf>,pub message:String,
    job:Option<Receiver<Result<PathBuf,String>>>,cancel:Arc<AtomicBool>,
}
impl Panel{
    pub fn busy(&self)->bool{self.job.is_some()}
    pub fn action(&mut self,cmd:Command,tree:&Arc<Tree>,cap:(u64,u64),snaps:&[Snap],series:&[u64],hwnd:isize){
        use Command::*;
        if self.busy(){
            if cmd==Stop {self.cancel.store(true,Relaxed);}
            return
        }
        match cmd {
            Open=>if let Some(dir)=&self.dir{shell::open_folder(dir)},
            Pick=>if let Some(d)=shell::folder_for(hwnd,tr!(ReportOutput)){self.dir=Some(d);self.saved=None;self.message.clear();},
            Names=>self.names=!self.names,
            Check if !tree.sample=>self.check=!self.check,
            Csv|Pdf=>{
                let Some(dir)=self.dir.clone().or_else(||shell::folder_for(hwnd,tr!(ReportOutput))) else{return};
                self.dir=Some(dir.clone());self.message.clear();self.saved=None;
                self.cancel=Arc::default();
                let mut job=Job::new(tree.clone(),cap,snaps.to_vec(),series.to_vec(),self.names,self.check);
                job.cancel=self.cancel.clone();
                let (tx,rx)=mpsc::channel();self.job=Some(rx);
                let language=crate::lang::current();
                let _=std::thread::Builder::new().name("report".into()).spawn(move||{
                    crate::lang::set(language);
                    let _=tx.send(job.save(&dir,cmd==Pdf));
                });
            }
            _=>{}
        }
    }
    pub fn poll(&mut self){
        let Some(rx)=&self.job else{return};
        match rx.try_recv(){
            Err(TryRecvError::Empty)=>return,
            Ok(Ok(path))=>self.saved=Some(path),
            Ok(Err(err))=>self.message=err,
            Err(TryRecvError::Disconnected)=>self.message=tr!(ReportFailed).into(),
        }
        self.job=None;
    }
}

pub struct Job{
    tree:Arc<Tree>,cap:(u64,u64),snaps:Vec<Snap>,series:Vec<u64>,names:bool,check:bool,cancel:Arc<AtomicBool>,
}
struct Data<'a>{
    job:&'a Job,at:u64,files:Vec<Id>,caches:Vec<Id>,duplicates:Option<duplicates::Report>,forecast:Forecast,
}
impl Job{
    pub fn new(tree:Arc<Tree>,cap:(u64,u64),snaps:Vec<Snap>,series:Vec<u64>,names:bool,check:bool)->Self{
        Self{tree,cap,snaps,series,names,check,cancel:Arc::default()}
    }
    fn cancelled(&self)->bool{self.cancel.load(Relaxed)}
    fn prepare(&self)->Result<Data<'_>,String>{
        let mut top=BinaryHeap::new();
        for (i,n) in self.tree.nodes.iter().enumerate().skip(1){
            if self.cancelled(){return Err(tr!(ScheduleCancel).into())}
            if n.dir()||n.alias(){continue}
            top.push(Reverse((n.bytes,Reverse(i as Id))));
            if top.len()>100{top.pop();}
        }
        let files=top.into_sorted_vec().into_iter().map(|Reverse((_,Reverse(i)))|i).collect();
        let mut caches=self.tree.factories(0);
        caches.retain(|&id|self.tree.sample||shell::allowed(&self.tree,id));
        self.tree.sort(&mut caches);
        let forecast=if self.tree.sample{Forecast::demo()}else{
            Forecast::load(&self.tree.root,&self.snaps,self.cap,||self.cancelled())
        };
        let duplicates=if self.check&&!self.tree.sample{
            let mut reader=duplicates::Scan::start(&self.tree);
            loop{
                if self.cancelled(){return Err(tr!(ScheduleCancel).into())}
                if let Some(report)=reader.poll(){break Some(report)}
                std::thread::sleep(Duration::from_millis(25));
            }
        }else{None};
        Ok(Data{job:self,at:scan::now(),files,caches,duplicates,forecast})
    }

    pub fn save(&self,dir:&Path,is_pdf:bool)->Result<PathBuf,String>{
        let bad=||tr!(ReportFailed).to_string();
        if self.tree.historical || !fs::symlink_metadata(dir).is_ok_and(|m|m.is_dir()&&!scan::is_link(&m)){
            return Err(bad())
        }
        let data=self.prepare()?;
        let ext=if is_pdf{"pdf"}else{"csv"};
        let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let name=format!("DiskSpire-{stamp}.{ext}");
        let target=dir.join(&name);
        let tmp=dir.join(format!(".{name}.tmp"));
        let mut opts=fs::OpenOptions::new();opts.write(true).create_new(true);
        #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
        let mut file=io::BufWriter::new(opts.open(&tmp).map_err(|_|bad())?);
        let result=if is_pdf{pdf::write(&data,&mut file)}else{data.csv(&mut file)}
            .and_then(|_|file.flush()).and_then(|_|file.get_ref().sync_all());
        drop(file);
        // Never overwrite an existing report. Use a same-directory atomic
        // publish and only clean up the temporary file we created ourselves.
        #[cfg(windows)]
        let publish=||{
            use windows_sys::Win32::Storage::FileSystem::MoveFileW;
            // SAFETY: both paths are terminated, and MoveFileW never replaces a file.
            if unsafe{MoveFileW(shell::wide(tmp.as_os_str()).as_ptr(),shell::wide(target.as_os_str()).as_ptr())}==0{
                return Err(io::Error::last_os_error())
            }
            Ok(())
        };
        #[cfg(unix)]
        let publish=||fs::hard_link(&tmp,&target);
        let result=result.and_then(|_|{
            if target.try_exists()? || self.cancelled(){return Err(io::ErrorKind::Interrupted.into())}
            publish()
        });
        if cfg!(unix)||result.is_err(){let _=fs::remove_file(&tmp);}
        if result.is_err(){return Err(if self.cancelled(){tr!(ScheduleCancel).into()}else{bad()})}
        Ok(target)
    }
}
fn cell(s:&str)->String{
    // Quote every textual field, and stop spreadsheet formula execution even
    // when the first printable character follows whitespace or a BOM.
    let mut value=s.replace(['\r','\n','\t']," ").replace('"',"\"\"");
    if value.trim_start_matches(|c:char|c.is_whitespace()||c=='\u{feff}').starts_with(['=','+','-','@']){
        value.insert(0,'\'');
    }
    format!("\"{value}\"")
}
impl Data<'_>{
    fn label(&self,id:Id)->String{
        let tree=&self.job.tree;
        if !self.job.names{return format!("#{:05}",id)}
        let path=tree.path(id);
        path.strip_prefix(&tree.root).unwrap_or(&path).to_string_lossy().into_owned()
    }
    fn csv(&self,out:&mut impl Write)->io::Result<()>{
        let job=self.job;let tree=&job.tree;
        out.write_all(b"\xef\xbb\xbfsection,item,bytes,files,timestamp,group\r\n")?;
        let mut row=|section:&str,item:&str,b:Option<u64>,files:Option<u64>,time:Option<u64>,group:Option<usize>|{
            if job.cancelled(){return Err(io::ErrorKind::Interrupted.into())}
            let n=|x:Option<u64>|x.map(|v|v.to_string()).unwrap_or_default();
            write!(out,"{section},{},{},{},{},{}\r\n",cell(item),n(b),n(files),n(time),n(group.map(|v|v as u64)))
        };
        let root=tree.at(0);
        row("summary",if tree.sample{"demo"}else{"scan"},Some(root.bytes),Some(root.files.into()),Some(self.at),None)?;
        if job.names{row("scope",&tree.root.to_string_lossy(),None,None,None,None)?;}
        for (label,b) in [("allocated",tree.space.allocated),("hard_links",tree.space.repeated),
            ("unknown_logical",tree.space.unknown),("savings",tree.space.savings),("slack",tree.space.slack)]{
            row("storage",label,Some(b),None,None,None)?;
        }
        row("storage","skipped",None,Some(root.skipped.into()),None,None)?;
        row("storage","drive_errors",None,Some(tree.space.drive_errors.into()),None,None)?;
        if job.cap.0>0{
            row("storage","capacity",Some(job.cap.0),None,None,None)?;
            row("storage","free",Some(job.cap.1),None,None,None)?;
        }
        for (section,ids) in [("largest",&self.files),("cache_candidate",&self.caches)]{
            for &id in ids{
                let node=tree.at(id);
                row(section,&self.label(id),Some(node.bytes),Some(node.files.into()),Some(node.modified),None)?;
            }
        }
        for (i,&bytes) in job.series.iter().enumerate(){
            row("history","logical",Some(bytes),None,job.snaps.get(i).map(|s|s.time),None)?;
        }
        for (day,b) in crate::forecast::HORIZONS.into_iter().zip(self.forecast.projected){
            row("forecast",&format!("free_{day}d"),b,None,None,None)?;
        }
        if let Some(report)=&self.duplicates{
            row("duplicates","skipped",None,Some(report.skipped as u64),None,None)?;
            for (i,g) in report.groups.iter().enumerate(){
                for &id in &g.ids{row("duplicate",&self.label(id),Some(g.bytes),Some(1),None,Some(i+1))?;}
            }
        }else{row("duplicates","not_checked",None,None,None,None)?;}
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn ranking_privacy_csv_and_verification(){
        let base=crate::tests::fixture("report");
        for i in 0..103{
            fs::write(base.join(format!("=secret-{i:03}.txt")),vec![1u8;i+1]).unwrap();
        }
        fs::copy(base.join("=secret-102.txt"),base.join("copy")).unwrap();
        let tree=Arc::new(scan::scan_with(&base,Default::default(),1).unwrap());
        let job=Job::new(tree.clone(),(0,0),vec![],vec![],false,true);
        let result=job.save(&base,false).unwrap();
        let csv=fs::read_to_string(result).unwrap();
        assert!(!csv.contains("secret")&&!csv.contains("copy")&&!csv.contains(&*base.to_string_lossy()));
        assert_eq!(csv.lines().filter(|l|l.starts_with("largest,")).count(),100);
        assert_eq!(csv.lines().filter(|l|l.starts_with("duplicate,")).count(),2);
        let job=Job::new(tree,(0,0),vec![],vec![],true,false);
        let csv=fs::read_to_string(job.save(&base,false).unwrap()).unwrap();
        assert!(csv.contains("\"'=secret-102.txt\",103,"));
        assert!(!csv.contains("secret-000"));
        assert!(csv.contains("not_checked"));
        assert_eq!(cell("  +x,\"1\""),"\"'  +x,\"\"1\"\"\"");
        fs::remove_dir_all(&base).unwrap();
    }
}
