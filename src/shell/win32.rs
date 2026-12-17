use super::*;
use std::{ffi::{OsStr,OsString},os::windows::ffi::{OsStrExt,OsStringExt},path::{Path,Component}};
use windows::{core::PCWSTR,Win32::{System::Com::*,UI::Shell::*,Foundation::HWND}};
use windows_sys::Win32::{
    Foundation::{HANDLE,INVALID_HANDLE_VALUE,WAIT_TIMEOUT},
    Storage::FileSystem::{
        GetDriveTypeW,GetLogicalDrives,GetDiskFreeSpaceExW,GetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_NO_RECALL,
        FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FindFirstChangeNotificationW,
        FindCloseChangeNotification,FILE_NOTIFY_CHANGE_FILE_NAME,FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_ATTRIBUTES,FILE_NOTIFY_CHANGE_SIZE,FILE_NOTIFY_CHANGE_LAST_WRITE,
        FILE_NOTIFY_CHANGE_CREATION,
    },
    System::Threading::WaitForSingleObject,
};
pub fn wide(s:&OsStr)->Vec<u16>{s.encode_wide().chain([0]).collect()}
pub struct Com(bool);
impl Com{pub fn init()->Self{Self(unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok()})}}
impl Drop for Com{fn drop(&mut self){if self.0{unsafe{CoUninitialize()}}}}
pub fn folder_for(h:isize,label:&str)->Option<PathBuf>{unsafe{
    let d:IFileOpenDialog=CoCreateInstance(&FileOpenDialog,None,CLSCTX_INPROC_SERVER).ok()?;
    d.SetOptions(d.GetOptions().ok()?|FOS_PICKFOLDERS|FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_DONTADDTORECENT).ok()?;
    let title=wide(OsStr::new(&format!("DiskSpire · {label}")));
    d.SetTitle(PCWSTR(title.as_ptr())).ok()?;
    d.Show(HWND(h as _)).ok()?;
    let item=d.GetResult().ok()?;
    let name=item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let p=PathBuf::from(OsString::from_wide(name.as_wide()));
    CoTaskMemFree(Some(name.0 as _));Some(p)
}}
/// Explorer reads its own command line, where an unquoted comma or equals sign
/// starts an option. It would show Documents instead of a folder named "a,b".
/// `Command::arg` adds quotes only for spaces. A path cannot contain a quote.
fn explorer_path(path:&Path)->OsString{
    let mut text=OsString::from("\"");
    text.push(path);
    text.push("\"");
    text
}
pub fn open_folder(path:&Path){
    use std::os::windows::process::CommandExt;
    if path.is_dir(){
        if let Some(root)=std::env::var_os("WINDIR"){
            let _=std::process::Command::new(PathBuf::from(root).join("explorer.exe")).raw_arg(explorer_path(path)).spawn();
        }
    }
}
#[cfg(test)]
#[test]
fn explorer_gets_every_folder_name_in_quotes(){
    for path in [r"C:\",r"C:\a,b",r"C:\a b,c=d;e",r"C:\İç klasör"]{
        assert_eq!(explorer_path(Path::new(path)),OsString::from(format!("\"{path}\"")));
    }
}
pub fn drives()->Vec<PathBuf>{
    let mask=unsafe{GetLogicalDrives()};
    (0..26).filter(|i|mask&(1<<i)!=0).map(|i|PathBuf::from(format!("{}:\\",(b'A'+i)as char)))
        .filter(|p|unsafe{matches!(GetDriveTypeW(wide(p.as_os_str()).as_ptr()),2|3)}).collect()
}
pub fn capacity(p:&Path)->(u64,u64){
    let(mut available,mut all,mut free)=(0,0,0);
    unsafe{GetDiskFreeSpaceExW(wide(p.as_os_str()).as_ptr(),&mut available,&mut all,&mut free);}
    (all,available)
}
pub(crate) fn reserved_component(lower:&str)->bool{
    matches!(lower,"$recycle.bin"|"system volume information"|".git"|"windows"|"program files"|"program files (x86)"|"programdata"|"windowsapps"|"recovery"|"boot"|"efi"|"dockerdesktop"|"docker"|"$windows.~bt"|"winsxs"|"diskspire-vault")
}
pub(crate) fn reserved_leaf(lower:&str)->bool{
    matches!(lower,"system32"|"pagefile.sys"|"swapfile.sys"|"hiberfil.sys"|"ntuser.dat"|"appdata"|"users"|"documents"|"desktop"|"downloads"|"pictures"|"music"|"videos"|"onedrive"|"disksehri"|"diskspire"|"diskspire-clips")
}
pub(super) fn protected(p:&Path)->bool{
    let parts:Vec<String>=p.components().filter_map(|c|match c{Component::Normal(s)=>Some(s.to_string_lossy().to_ascii_lowercase()),_=>None}).collect();
    if parts.is_empty()||parts.iter().any(|s|reserved_component(s)){return true}
    if parts[0]=="users"&&parts.len()<3{return true}
    let leaf=parts.last().unwrap().as_str();
    if reserved_leaf(leaf){return true}
    if let Some(i)=parts.iter().position(|v|v=="appdata"){
        if parts.len()<=i+3{return true}
    }
    false
}
pub(super) fn validate_path(path:&Path)->Result<(),String>{
    if !path.is_absolute()||protected(path)||path.as_os_str().to_str().is_none(){return Err(tr!(BadPath).into())}
    let root=path.ancestors().last().unwrap();
    if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))||
        unsafe{GetDriveTypeW(wide(root.as_os_str()).as_ptr())}!=3{return Err(tr!(FixedOnly).into())}
    for c in path.components(){
        if let Component::Normal(name)=c{
            let s=name.to_string_lossy();
            if s.ends_with(['.',' '])||s.contains(':')||s.chars().any(|c|c.is_control()||matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){
                return Err(tr!(Ambiguous).into())
            }
        }
        if matches!(c,Component::ParentDir){return Err(tr!(Parent).into())}
    }
    for parent in path.ancestors(){
        let m=fs::symlink_metadata(parent).map_err(|_|tr!(PathChanged))?;
        if is_link(&m){return Err(tr!(Linked).into())}
    }
    Ok(())
}

pub(super) fn metadata_identity(path:&Path)->Result<(fs::Metadata,(u64,u64)),String>{
    use std::os::windows::{fs::OpenOptionsExt,io::AsRawHandle};
    let file=fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_OPEN_NO_RECALL)
        .open(path).map_err(|_|tr!(Gone))?;
    let mut info=std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the live file owns the handle and the system initializes the
    // result on success. Query identity and metadata from that same handle.
    let info=unsafe{
        if GetFileInformationByHandle(file.as_raw_handle(),info.as_mut_ptr())==0{return Err(tr!(Recheck).into())}
        info.assume_init()
    };
    let index=(u64::from(info.nFileIndexHigh)<<32)|u64::from(info.nFileIndexLow);
    if index==0||info.nNumberOfLinks==0{return Err(tr!(Recheck).into())}
    // The other name can be outside the scan, where only the handle shows it.
    if info.dwFileAttributes&16==0 && info.nNumberOfLinks!=1{return Err(tr!(HardWarning).into())}
    Ok((file.metadata().map_err(|_|tr!(Recheck))?,(info.dwVolumeSerialNumber.into(),index)))
}

// Changing a nested file need not touch the selected directory's own mtime.
// Arm these before the batch walk and reject a signalled or failed watch.
struct DirectoryGuard(HANDLE);
impl DirectoryGuard {
    fn start(path:&Path)->Result<Self,String>{
        let flags=FILE_NOTIFY_CHANGE_FILE_NAME|FILE_NOTIFY_CHANGE_DIR_NAME|FILE_NOTIFY_CHANGE_ATTRIBUTES
            |FILE_NOTIFY_CHANGE_SIZE|FILE_NOTIFY_CHANGE_LAST_WRITE|FILE_NOTIFY_CHANGE_CREATION;
        // SAFETY: the UTF-16 path is terminated and lives through this call.
        let handle=unsafe{FindFirstChangeNotificationW(wide(path.as_os_str()).as_ptr(),1,flags)};
        if handle==INVALID_HANDLE_VALUE || handle.is_null(){return Err(tr!(Recheck).into())}
        Ok(Self(handle))
    }
    fn unchanged(&self)->bool {
        // SAFETY: this object owns the handle and never blocks on a change.
        unsafe{WaitForSingleObject(self.0,0)==WAIT_TIMEOUT}
    }
}
impl Drop for DirectoryGuard{
    fn drop(&mut self){unsafe{FindCloseChangeNotification(self.0);}}
}

/// Prepare the request without moving anything. The guards stay armed until
/// the request has run.
fn queue(items:&[Item],owner:isize)->Result<(IFileOperation,Vec<DirectoryGuard>),String>{
    if items.is_empty(){return Err(tr!(NoSelection).into())}
    // SAFETY: COM is initialized on this thread and every string outlives its call.
    unsafe{
        let op:IFileOperation=CoCreateInstance(&FileOperation,None,CLSCTX_INPROC_SERVER).map_err(|e|e.to_string())?;
        op.SetOperationFlags(FOFX_RECYCLEONDELETE|FOFX_ADDUNDORECORD|FOF_ALLOWUNDO|FOF_WANTNUKEWARNING|
            FOFX_EARLYFAILURE|FOF_NOERRORUI).map_err(|e|e.to_string())?;
        op.SetOwnerWindow(HWND(owner as _)).map_err(|e|e.to_string())?;
        let mut guards=Vec::new();
        for entry in items{
            validate_path(&entry.path)?;
            if entry.dir {guards.push(DirectoryGuard::start(&entry.path)?);}
            let w=wide(entry.path.as_os_str());
            let item:IShellItem=SHCreateItemFromParsingName(PCWSTR(w.as_ptr()),None).map_err(|e|e.to_string())?;
            op.DeleteItem(&item,None).map_err(|e|e.to_string())?;
        }
        // DeleteItem only queues the request. Validate every selected object
        // after shell parsing and immediately before the single dispatch.
        recheck(items)?;
        if guards.iter().any(|g|!g.unchanged()){return Err(tr!(Recheck).into())}
        Ok((op,guards))
    }
}

// Deliberately only one mutating API. There is no filesystem deletion fallback.
pub fn recycle(items:&[Item],owner:isize)->Result<(),vault::Failure>{
    use vault::Failure::{After,Before};
    let _com=Com::init();
    let (op,_guards)=queue(items,owner).map_err(Before)?;
    // SAFETY: the queued operation belongs to this thread.
    unsafe{
        let status=op.PerformOperations();
        let aborted=op.GetAnyOperationsAborted().map_err(|e|After(e.to_string()))?;
        if aborted.as_bool()||status.is_err()||items.iter().any(|e|!matches!(e.path.try_exists(),Ok(false))){
            return Err(After(tr!(Incomplete).into()))
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn system_paths(){
        for p in [r"C:\",r"C:\Windows\Temp\file.tmp",r"C:\Users\person",r"D:\test\.git\config",r"D:\Docker\data"]{
            assert!(protected(Path::new(p)))
        }
    }
    #[test]fn sample_is_never_actionable(){assert!(plan(&demo(),&[1]).is_err());}
    #[test]fn a_request_that_fails_its_checks_never_counts_as_sent(){
        let root=crate::tests::fixture("late-request");
        let file=root.join("report.txt");
        fs::write(&file,b"reviewed").unwrap();
        let items=plan(&scan(&root,Arc::default()).unwrap(),&[1]).unwrap();
        // Without its file, the request has nothing to move even by mistake.
        fs::remove_file(&file).unwrap();
        for request in [&items[..],&[]]{
            assert!(matches!(recycle(request,0),Err(vault::Failure::Before(_))));
        }
        fs::remove_dir(root).unwrap();
    }
}
