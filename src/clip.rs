//! Demolition clips and build replays are rendered offscreen, never captured
//! from the desktop. Both use the same local MP4 encoder.
use crate::{app::{App,Tab},camera::Camera,city::{grid,smooth,Map,World},draw::{Art,W,H,WHITE},fx,gpu::Gpu,mood,scan::{size,Node,Tree,Id}};
use std::{fs,io::Write,path::PathBuf,process::{ChildStdin,Command,Stdio},time::{SystemTime,UNIX_EPOCH}};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
pub(crate) const WIDTH:u32=1280;
pub(crate) const HEIGHT:u32=720;
pub(crate) const FPS:u32=24;

pub enum Export {
    Demolition(Job),
    Replay { recording: crate::live::Recording, preview: bool },
}
impl Export {
    pub fn save(self) -> Result<String, String> {
        match self {
            Self::Demolition(job) => job.save(),
            Self::Replay{recording,preview} => encode("BuildReplay", |sink| crate::live::write_clip(&recording,preview,sink)),
        }
    }
}
pub struct Job{
    tree:Tree,items:Vec<Id>,marked:Vec<Id>,bytes:u64,
    mood:mood::Mood,completed:bool,sample:bool,top:u64
}
fn anonymous(n:&Node)->Node{
    Node{name:Default::default(),parent:0,start:0,end:0,bytes:n.bytes,files:0,modified:n.modified,accessed:0,
        sig:0,skipped:0,attr:if n.dir(){16}else{0},cache:n.cache,guarded:true}
}
impl Job{
    pub fn for_view(a:&App,completed:bool)->Option<Self>{
        if a.archive.is_some()||a.past.is_some()||a.id()==0||completed&&(a.live.sample||a.tab!=Tab::Cart){return None}
        let mut nodes=vec![anonymous(a.live.at(0))];
        let mut items=Vec::new();let mut marked=Vec::new();let mut bytes=0u64;
        for &id in a.ids.iter().skip(a.page()).take(a.page_size()){
            let n=a.live.at(id);let local=nodes.len()as u32;
            nodes.push(anonymous(n));items.push(local);
            if id==a.id()||a.tab==Tab::Cart{
                marked.push(local);bytes=bytes.saturating_add(n.bytes);
            }
        }
        let tree=Tree{sample:true,nodes,..Default::default()};
        let top=a.live.at(*a.ids.first()?).bytes;
        Some(Self{tree,items,marked,bytes,mood:mood::at(a.hour),completed,sample:a.live.sample,top})
    }
    fn write(&self,mut out:impl Write)->Result<(),String>{
        let mut gpu=pollster::block_on(Gpu::new(Default::default(),WIDTH,HEIGHT,false,0))?;
        let mut world=World::default();
        world.pixel_scale=Art::fit(WIDTH,HEIGHT).2;
        let k=self.marked.len();
        let target=if k==1{grid((self.marked[0]-1)as usize)}else{(0.,0.)};
        let base=if k==1{22.0}else{(48./(k as f32).sqrt()).clamp(6.0,17.)};
        let note=if self.sample{tr!(SampleCity)}else if self.completed{tr!(Moved)}else{tr!(Preview)};
        let label=if self.completed{tr!(AlreadyBin)}else{tr!(Simulation)};
        let source_size=size(self.bytes);
        for i in 0..FPS*5{
            let time=i as f32/FPS as f32;
            let burst=(time-0.7)*2.12;
            let preview=(burst>0.).then_some(burst);
            let cam=Camera{x:target.0,y:target.1,zoom:base*(1.+0.10*smooth(time/2.)),
                angle:0.31+time*0.058,pitch:if k>4{0.78}else{0.59},cx:910.,cy:598.};
            world.draw(Map{tree:&self.tree,items:&self.items,selection:self.marked[0],hover:None,
                baseline:self.top,removed:&self.marked,revived:&[],since:0.,preview,
                time,cam,view:(W,H),rise:9.,mood:self.mood,low:0.,shift:0.32});
            let a=&mut gpu.art;a.begin(Art::fit(WIDTH,HEIGHT));
            a.glass(34.,32.,242.,60.,15.,0x081726,0.86);
            a.label(55.,72.,30.,0x68f5cb,"DiskSpire");
            a.label(212.,70.,17.,WHITE,"3D");
            let title=format!("{}   ·   {}",note,msg!(Units,k));
            let w=a.width(&title,20.)+50.;
            a.glass(1636.-w,32.,w,60.,15.,0x081726,0.86);
            a.label(1660.-w,70.,20.,0xffca79,&title);
            let f=smooth((burst-fx::CHARGE)/fx::FALL);
            let amount=size((self.bytes as f64*f as f64)as u64);
            let value=amount;
            let text=if burst<=fx::CHARGE{format!("{}   ·   {source_size}",tr!(TotalSelected))}
                else if burst<fx::LENGTH{tr!(Demolishing).to_string()}
                else if self.completed{tr!(MovedTotal).to_string()}else{tr!(PreviewTotal).to_string()};
            let w=(a.width(&value,69.)+65.).max(475.).max(a.width(label,20.)+56.).max(a.width(&text,23.)+56.);
            a.glass(35.,710.,w,190.,17.,0x051322,0.89);
            a.label(60.,756.,23.,WHITE,&text);
            a.label(57.,831.,69.,0x6af1cb,&value);
            a.label(60.,873.,20.,WHITE,label);
            if !gpu.render(&mut world)?{return Err(tr!(NoFrame).into())}
            let mut ok=Ok(());gpu.capture(|b|if ok.is_ok(){ok=out.write_all(b)});
            ok.map_err(|e|e.to_string())?;
        }
        Ok(())
    }
    pub fn save(self)->Result<String,String>{
        let tag=if self.completed{"Cleanup"}else{"Preview"};
        encode(tag, |sink| self.write(sink))
    }
}

// Use a directory created exclusively for this export. The final path might
// already belong to another process, so it must never be a cleanup target.
struct PendingClip(PathBuf);
impl Drop for PendingClip {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("render.mp4"));
        let _ = fs::remove_dir(&self.0);
    }
}

pub(crate) fn encode(
    tag: &str,
    write: impl FnOnce(ChildStdin) -> Result<(), String>,
) -> Result<String, String> {
    let exe = encoder().ok_or(tr!(NoEncoder))?;
    let dir = folder()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let file = dir.join(format!("{tag}-{}.mp4", now.as_millis()));
    let stage = dir.join(format!(".pending-{}-{}", std::process::id(), now.as_nanos()));
    fs::create_dir(&stage).map_err(|_| tr!(NoClipFolder))?;
    let pending = PendingClip(stage);
    let partial = pending.0.join("render.mp4");
    let mut cmd=Command::new(exe);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut ff = cmd
        .args(["-nostdin", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgra"])
        .arg("-r").arg(FPS.to_string())
        .arg("-s").arg(format!("{WIDTH}x{HEIGHT}"))
        .args(["-i", "pipe:0", "-an", "-c:v", "libx264", "-preset", "fast", "-crf", "17",
               "-pix_fmt", "yuv420p", "-threads", "4", "-movflags", "+faststart", "-n"])
        .arg(&partial).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|_| tr!(StartEncoder))?;
    // Close stdin and reap FFmpeg even if the render thread unwinds. Otherwise
    // it can still hold the partial file open when PendingClip tries to remove it.
    let render = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let sink = ff.stdin.take().ok_or(tr!(VideoError))?;
        write(sink)
    }));
    let status = ff.wait();
    render.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    if !status.is_ok_and(|s| s.success()) { return Err(tr!(VideoError).into()) }
    // MoveFileW fails if the destination exists, unlike std::fs::rename.
    #[cfg(windows)]
    {
        use crate::shell::wide;
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        let from = wide(partial.as_os_str());
        let to = wide(file.as_os_str());
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 { return Err(tr!(VideoError).into()) }
    }
    #[cfg(unix)]
    fs::hard_link(&partial,&file).map_err(|_|tr!(VideoError))?;
    Ok(tr!(ClipReady).into())
}
pub fn folder()->Result<PathBuf,String>{
    #[cfg(windows)]
    let d=std::env::current_exe().ok().and_then(|p|p.parent().map(|p|p.join("DiskSpire-Clips"))).ok_or(tr!(NoAppPath))?;
    #[cfg(unix)]
    let d=crate::platform::clip_dir().ok_or(tr!(NoAppPath))?;
    std::fs::create_dir_all(&d).map_err(|_|tr!(NoClipFolder))?;
    Ok(d)
}
#[cfg(unix)]
fn encoder()->Option<PathBuf>{crate::platform::command("ffmpeg")}
#[cfg(windows)]
fn encoder()->Option<PathBuf>{
    let mut paths=Vec::new();
    if let Some(p)=std::env::var_os("LOCALAPPDATA"){
        paths.push(PathBuf::from(p).join("Microsoft/WinGet/Links/ffmpeg.exe"));
    }
    if let Some(p)=std::env::var_os("ProgramFiles"){
        paths.push(PathBuf::from(p).join("ffmpeg/bin/ffmpeg.exe"));
    }
    if let Some(p)=std::env::var_os("PATH"){
        paths.extend(std::env::split_paths(&p).filter(|p|p.is_absolute()).map(|p|p.join("ffmpeg.exe")));
    }
    paths.into_iter().find(|p|p.is_file())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn clip_has_no_paths_or_names(){
        let mut a=App::new();std::sync::Arc::get_mut(&mut a.live).unwrap().sample=false;
        std::sync::Arc::get_mut(&mut a.live).unwrap().nodes[1].name="Gizli proje".into();
        let c=Job::for_view(&a,false).unwrap();
        assert_eq!(c.bytes,a.live.at(a.id()).bytes);
        assert!(c.tree.nodes.iter().all(|n|n.name.is_empty()&&n.sig==0));
        assert!(c.tree.root.as_os_str().is_empty());
        assert!(Job::for_view(&a,true).is_none());
        a.cart=vec![1,2];a.action(crate::app::Action::Cart);
        let c=Job::for_view(&a,true).unwrap();
        assert_eq!(c.marked.len(),2);assert_eq!(c.bytes,a.weight_live());
    }
}
