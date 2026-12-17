//! Windows counters. The explorer, scanner and trash API stay in the
//! original process. The optional helper runs only fixed, read-only queries
//! and returns three numeric status fields, never commands or file paths.
use super::{Details,Issue,Reading,scan};
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt,process::CommandExt},
    path::{Path,PathBuf},
    process::{Command,Stdio},
    sync::atomic::{AtomicBool,Ordering},
    time::{Duration,Instant},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetVolumeNameForVolumeMountPointW,
    System::SystemInformation::GetSystemDirectoryW,
};
mod pipe;

static IN_FLIGHT:AtomicBool=AtomicBool::new(false);
pub(super) fn available()->bool{!IN_FLIGHT.load(Ordering::Acquire)}
pub(super) struct Ticket;
impl Ticket{
    pub(super) fn acquire()->Option<Self>{
        IN_FLIGHT.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).ok().map(|_|Self)
    }
}
impl Drop for Ticket{
    fn drop(&mut self){IN_FLIGHT.store(false,Ordering::Release);}
}

fn reason(code:u32)->Issue{
    match code{
        5|0x80070005|0x80041003|0x80070522=>Issue::Denied,
        0x80041013|0x80041014=>Issue::Init,
        0x8004100e|0x80041010|0x80041011|0x80041012=>Issue::Missing,
        0x80041088|0x800705b4|0x00040004|1460=>Issue::Timeout,
        0x80041032|0x800704c7=>Issue::QueryCanceled,
        2|3|0x80070002|0x80070003=>Issue::NotFound,
        0=>Issue::Failed,
        c=>Issue::Code(c),
    }
}
fn value(s:&str)->Result<Reading,Issue>{
    match s{
        "NA"=>Ok(Err(Issue::SystemOnly)),
        "PART"=>Ok(Err(Issue::Incomplete)),
        "FAIL"=>Ok(Err(Issue::Failed)),
        "TOOL"=>Ok(Err(Issue::MissingTool)),
        "TIME"=>Ok(Err(Issue::Timeout)),
        _ if s.len()==9&&s.starts_with('E')&&s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)=>{
            Ok(Err(reason(u32::from_str_radix(&s[1..],16).map_err(|_|Issue::Incomplete)?)))
        }
        _ if !s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit())=>s.parse().map(Ok).map_err(|_|Issue::Incomplete),
        _=>Err(Issue::Incomplete),
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct Counters{
    storage:Reading,copies:Reading,points:Reading,
}
impl Counters{
    fn parse(bytes:&[u8])->Result<Self,Issue>{
        if bytes.len()>128{return Err(Issue::Incomplete)}
        let s=std::str::from_utf8(bytes).map_err(|_|Issue::Incomplete)?.trim();
        let mut cols=s.split('|');
        if cols.next()!=Some("DS1"){return Err(Issue::Incomplete)}
        let mut next=||value(cols.next().ok_or(Issue::Incomplete)?);
        let result=Self{storage:next()?,copies:next()?,points:next()?};
        if cols.next().is_some()||matches!(result.storage,Err(Issue::SystemOnly))||
            matches!(result.copies,Err(Issue::SystemOnly)){return Err(Issue::Incomplete)}
        Ok(result)
    }
    pub(super) fn merge(self,d:&mut Details)->bool{
        for (dest,new) in [(&mut d.snapshots,self.storage),(&mut d.snapshot_count,self.copies),
            (&mut d.restore_points,self.points)]{
            if dest.is_err(){*dest=new;}
        }
        [d.snapshots,d.snapshot_count,d.restore_points].iter().all(|r|r.is_ok()||*r==Err(Issue::SystemOnly))
    }
}
fn unavailable(mut d:Details,issue:Issue)->Details{
    d.snapshots=Err(issue);d.snapshot_count=Err(issue);d.restore_points=Err(issue);d
}
fn system_dir()->Result<PathBuf,Issue>{
    let mut buffer=[0u16;32768];
    // SAFETY: the length matches the writable buffer. Do not trust PATH,
    // a user-provided SystemRoot or the application's working directory.
    let len=unsafe{GetSystemDirectoryW(buffer.as_mut_ptr(),buffer.len()as u32)} as usize;
    if len==0 || len>=buffer.len(){return Err(Issue::MissingTool)}
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len])))
}
fn powershell()->Result<PathBuf,Issue>{
    let ps=system_dir()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
    if !ps.is_file(){return Err(Issue::MissingTool)}
    Ok(ps)
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Drive{
    letter:u8,guid:String,system:bool,
}
fn valid_guid(guid:&str)->bool{
    guid.len()==36 && guid.bytes().enumerate().all(|(i,b)|
        if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()})
}
impl Drive{
    fn read(letter:u8)->Result<Self,Issue>{
        if !letter.is_ascii_alphabetic(){return Err(Issue::Unsupported)}
        let mount=[letter as u16,58,92,0];
        let mut id=[0u16;64];
        // SAFETY: terminated Drive:\ and a fixed volume-name buffer.
        if unsafe{GetVolumeNameForVolumeMountPointW(mount.as_ptr(),id.as_mut_ptr(),id.len()as u32)}==0 {
            return Err(Issue::io(std::io::Error::last_os_error()))
        }
        let end=id.iter().position(|v|*v==0).ok_or(Issue::Incomplete)?;
        let name=String::from_utf16(&id[..end]).map_err(|_|Issue::Incomplete)?;
        let guid=name.strip_prefix(r"\\?\Volume{").and_then(|s|s.strip_suffix("}\\"))
            .filter(|s|valid_guid(s)).ok_or(Issue::Unsupported)?.to_string();
        let system=system_dir()?.as_os_str().as_encoded_bytes().first().is_some_and(|c|c.eq_ignore_ascii_case(&letter));
        Ok(Self{letter,guid,system})
    }
}

// This is the entire query. No arbitrary path, user profile, optional
// module search, network target or persistent task is passed to the helper.
// Windows PowerShell returns WMI HRESULTs in FullyQualifiedErrorId, even
// when the .NET exception's own HResult is just a generic wrapper.
const QUERY:&str=r#"
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$PSModuleAutoLoadingPreference='None'
$env:PSModulePath=$PSHOME+'\Modules'
$volume='Volume{@GUID@}'
$points='NA'
function problem($rec) {
    $id=[string]$rec.FullyQualifiedErrorId
    if ($id -match '0x([0-9a-f]{8})'){return 'E'+$Matches[1]}
    if ($rec.Exception -is [UnauthorizedAccessException] -or $rec.Exception.StatusCode -eq 'AccessDenied'){return 'E80070005'}
    if ($rec.Exception.StatusCode -eq 'InvalidClass'){return 'E80041010'}
    if ($rec.Exception -is [TimeoutException]){return 'TIME'}
    return 'FAIL'
}
function volumeId($inputRef) {
    if ($null -eq $inputRef){return ''}
    $text=[string]$inputRef.DeviceID
    if (!$text){$text=[string]$inputRef}
    if ($text -match 'Volume\{[0-9a-f-]{36}\}'){return $Matches[0]}
    return ''
}
try {
    Import-Module -Name ($PSHOME+'\Modules\Microsoft.PowerShell.Utility\Microsoft.PowerShell.Utility.psd1') -Cmdlet Set-Alias -ErrorAction Stop
    Import-Module -Name ($PSHOME+'\Modules\CimCmdlets\CimCmdlets.psd1') -Cmdlet Get-CimInstance -ErrorAction Stop
    try {
        $storage=[uint64]0
        foreach ($a in @(Get-CimInstance -ClassName Win32_ShadowStorage -OperationTimeoutSec 5)){
            $target=volumeId $a.DiffVolume
            if (!$target){$storage='PART';break}
            if ($target -eq $volume){
                if ($null -eq $a.UsedSpace){$storage='PART';break}
                $storage+=[uint64]$a.UsedSpace
            }
        }
    } catch { $storage=problem $_ }
    try {
        $copies=0
        foreach ($c in @(Get-CimInstance -ClassName Win32_ShadowCopy -OperationTimeoutSec 5)){
            $origin=volumeId $c.VolumeName
            if (!$origin){$copies='PART';break}
            if ($origin -eq $volume){$copies++}
        }
    } catch { $copies=problem $_ }
    if (@SYSTEM@){
        try {
            $points=@(Get-CimInstance -Namespace root/default -ClassName SystemRestore -OperationTimeoutSec 5).Count
        } catch { $points=problem $_ }
    }
} catch {
    $storage='TOOL';$copies='TOOL';if (@SYSTEM@){$points='TOOL'}
}
$result='DS1|'+$storage+'|'+$copies+'|'+$points
"#;
fn query(d:&Drive)->Result<String,Issue>{
    if !valid_guid(&d.guid){return Err(Issue::Unsupported)}
    Ok(QUERY.replace("@GUID@",&d.guid).replace("@SYSTEM@",if d.system{"$true"}else{"$false"}))
}

const LIMIT:Duration=Duration::from_secs(22);
fn normal(d:&Drive)->Result<Counters,Issue>{
    let script=query(d)?+"\n[Console]::WriteLine($result)";
    let mut child=Command::new(powershell()?).current_dir(system_dir()?).creation_flags(0x08000000)
        .args(["-NonInteractive","-NoProfile","-NoLogo","-Command",&script])
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn()
        .map_err(|_|Issue::Launch)?;
    let start=Instant::now();
    loop{
        match child.try_wait(){
            Ok(Some(_))=>break,
            Ok(None) if start.elapsed()<LIMIT=>std::thread::sleep(Duration::from_millis(40)),
            _=>{let _=child.kill();let _=child.wait();return Err(Issue::Timeout)}
        }
    }
    let out=child.wait_with_output().map_err(|_|Issue::Failed)?;
    if !out.status.success(){return Err(Issue::Failed)}
    Counters::parse(&out.stdout)
}

pub(super) fn retry(d:&Drive,owner:isize)->Result<Counters,Issue>{
    if owner==0||Drive::read(d.letter)?!=*d{return Err(Issue::Unsupported)}
    let result=pipe::measure(d,owner)?;
    if Drive::read(d.letter)?!=*d{return Err(Issue::Unsupported)}
    Ok(result)
}

pub(super) fn inspect(root:&Path)->Details{
    use windows_sys::Win32::{
        Storage::FileSystem::{GetVolumePathNameW,GetDriveTypeW,DISK_SPACE_INFORMATION},
        System::LibraryLoader::{GetModuleHandleW,GetProcAddress},
        UI::Shell::{SHQueryRecycleBinW,SHQUERYRBINFO},
    };
    use crate::shell::wide;
    use std::ffi::OsStr;
    let mut d=Details::default();
    let mut path=[0u16;32768];
    // SAFETY: all inputs are terminated wide strings, rooted at a local
    // volume. An older Windows release can lack GetDiskSpaceInformationW.
    let drive=unsafe{
        if GetVolumePathNameW(wide(root.as_os_str()).as_ptr(),path.as_mut_ptr(),path.len() as u32)==0{
            return Details::missing(Issue::io(std::io::Error::last_os_error()))
        }
        if GetDriveTypeW(path.as_ptr())!=3{return Details::missing(Issue::Unsupported)}
        let mut bin=SHQUERYRBINFO{cbSize:std::mem::size_of::<SHQUERYRBINFO>() as u32,i64Size:0,i64NumItems:0};
        let hr=SHQueryRecycleBinW(path.as_ptr(),&mut bin);
        d.trash=if hr==0{u64::try_from(bin.i64Size).map_err(|_|Issue::Incomplete)}else{Err(reason(hr as u32))};
        d.reserve=Err(Issue::Missing);
        let module=GetModuleHandleW(wide(OsStr::new("kernel32.dll")).as_ptr());
        if !module.is_null(){
            if let Some(f)=GetProcAddress(module,c"GetDiskSpaceInformationW".as_ptr().cast()){
                let query:unsafe extern "system" fn(*const u16,*mut DISK_SPACE_INFORMATION)->i32=std::mem::transmute(f);
                let mut info=std::mem::zeroed::<DISK_SPACE_INFORMATION>();
                let hr=query(path.as_ptr(),&mut info);
                if hr>=0{
                    d.reserve=info.TotalReservedAllocationUnits.checked_mul(info.SectorsPerAllocationUnit.into())
                        .and_then(|v|v.checked_mul(info.BytesPerSector.into())).ok_or(Issue::Incomplete);
                }else{d.reserve=Err(reason(hr as u32));}
            }
        }
        if path[1]!=58||path[2]!=92||path[3]!=0{return unavailable(d,Issue::Unsupported)}
        let letter=path[0] as u8;
        if !letter.is_ascii_alphabetic(){return unavailable(d,Issue::Unsupported)}
        format!("{}:",letter as char)
    };
    let mut sum=0u64;let mut error=None;
    for name in ["pagefile.sys","swapfile.sys","hiberfil.sys"]{
        match std::fs::symlink_metadata(Path::new(&format!("{drive}\\")).join(name)){
            Ok(m) if m.is_file()&&!scan::is_link(&m)=>sum=sum.saturating_add(m.len()),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            Err(e)=>error=Some(Issue::io(e)),
            _=>error=Some(Issue::Incomplete),
        }
    }
    d.system=error.map_or(Ok(sum),Err);
    let drive=match Drive::read(drive.as_bytes()[0]){
        Ok(v)=>v,Err(err)=>return unavailable(d,err),
    };
    match normal(&drive){
        Ok(values)=>{values.merge(&mut d);}
        Err(err)=>d=unavailable(d,err),
    }
    if !drive.system{d.restore_points=Err(Issue::SystemOnly);}
    d.drive=Some(drive);
    d
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{app::{Action,App,Dialog},draw::Art,space::{Panel,Status}};

    fn example()->Drive{
        Drive{letter:b'C',guid:"a0000000-0000-0000-0000-000000000001".into(),system:true}
    }

    #[test]
    fn protected_results_preserve_exact_failures_and_real_zeroes(){
        let c=Counters::parse(b"DS1|E80041014|E80041014|E80041003\r\n").unwrap();
        assert_eq!(c.storage,Err(Issue::Init));assert_eq!(c.copies,Err(Issue::Init));
        assert_eq!(c.points,Err(Issue::Denied));
        assert_eq!(reason(0x80041088),Issue::Timeout);
        assert_eq!(reason(0x80041032),Issue::QueryCanceled);
        let c=Counters::parse(b"DS1|0|0|NA").unwrap();
        assert_eq!(c.storage,Ok(0));assert_eq!(c.copies,Ok(0));assert_eq!(c.points,Err(Issue::SystemOnly));
        for invalid in ["DS1|0|1","DS1|-1|2|3","DS1|0|1|2|3","DS1|NA|0|1","DS1|2|E1234|0","no data"]{
            assert!(Counters::parse(invalid.as_bytes()).is_err());
        }
    }
    #[test]
    fn malformed_drive_never_reaches_a_script(){
        for guid in ["", "C:\\User data", "a0000000-0000-0000-0000-00000000000'", "a0000000-0000-0000-0000-00000000000Z"]{
            assert!(query(&Drive{guid:guid.into(),..example()}).is_err());
        }
        let code=query(&example()).unwrap();
        assert!(!code.contains('"')&&!code.contains("@GUID@")&&!code.contains("@SYSTEM@"));
        assert!(!code.contains("DiskSpire.exe"));
        assert!(code.contains("if ($true)"));
    }
    #[test]
    fn cancellation_and_bad_replies_keep_good_values(){
        let mut p=Panel::default();
        p.details.drive=Some(example());
        p.details.trash=Ok(20);p.details.reserve=Ok(50);p.details.system=Ok(30);
        p.details.snapshot_count=Ok(4);p.details.snapshots=Err(Issue::Init);
        p.details.restore_points=Err(Issue::Denied);
        assert!(p.can_retry());
        p.apply(Err(Issue::Canceled));
        assert_eq!(p.status,Status::Canceled);
        assert_eq!(p.details.snapshots,Err(Issue::Init));
        p.apply(Err(Issue::Timeout));
        assert_eq!(p.status,Status::Failed(Issue::Timeout));
        p.apply(Counters::parse(b"DS1|12345|FAIL|E80041003"));
        assert_eq!(p.status,Status::Partial);assert_eq!(p.details.snapshot_count,Ok(4));
        assert_eq!(p.details.snapshots,Ok(12345));
        p.apply(Counters::parse(b"DS1|0|0|6"));
        assert_eq!(p.status,Status::Done);assert!(!p.can_retry());
        assert_eq!(p.details.restore_points,Ok(6));assert_eq!(p.details.snapshots,Ok(12345));
        assert_eq!((p.details.trash,p.details.reserve,p.details.system),(Ok(20),Ok(50),Ok(30)));
    }
    #[test]
    fn only_a_real_incomplete_interactive_report_offers_the_retry(){
        let mut a=App::new();let mut art=Art::default();
        a.action(Action::SpaceReport);a.action(Action::SystemSpace);
        assert_eq!(a.dialog,Dialog::SystemSpace);
        let draw=|a:&mut App,art:&mut Art|{
            art.begin(Art::fit(960,600));a.paint(art);
            a.zones.iter().any(|z|z.4==Action::RetrySystemSpace)
        };
        assert!(!draw(&mut a,&mut art));
        // A real scan never uses the synthetic 31-point history.
        std::sync::Arc::get_mut(&mut a.live).unwrap().sample=false;
        a.series.clear();
        a.system_space.details.drive=Some(example());
        a.system_space.details.restore_points=Err(Issue::SystemOnly);
        assert!(!draw(&mut a,&mut art));
        a.system_space.details.snapshots=Err(Issue::Init);
        assert!(draw(&mut a,&mut art));
        // A still renderer has no HWND and must never start UAC.
        a.action(Action::RetrySystemSpace);
        assert!(!a.system_space.pending());
        let (_tx,rx)=std::sync::mpsc::channel();
        a.system_space.rx=Some(rx);
        a.system_space.status=Status::Waiting;
        assert!(!draw(&mut a,&mut art));
        a.action(Action::Cancel);
        assert!(a.system_space.details.drive.is_none());
    }
    #[test]
    fn no_counter_is_exposed_as_zero_when_the_reader_fails(){
        let mut panel=Panel::default();
        let (tx,rx)=std::sync::mpsc::channel();
        panel.rx=Some(rx);
        drop(tx);
        panel.poll();
        assert_eq!(panel.details.restore_points,Err(Issue::Launch));
        assert_eq!(panel.details.snapshots,Err(Issue::Launch));
        assert_eq!(panel.details.snapshot_count,Err(Issue::Launch));
    }
}

