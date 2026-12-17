//! Unix never falls back to unlinking a selected item. Even if the desktop
//! cannot trash it (e.g. a remote volume) the original must stay in place.
use super::{vault::Failure,*};
use crate::platform;
#[cfg(target_os="macos")]
use super::macos::trash;
use std::{
    ffi::CString, os::unix::{ffi::OsStrExt,fs::MetadataExt},
    path::{Path,Component}, process::{Command,Stdio},
};

pub(crate) fn reserved_component(lower:&str)->bool {
    matches!(lower,".git"|".ssh"|".gnupg"|".aws"|".kube"|".trash"|".trashes"|
        ".docker"|"docker"|"dockerdesktop"|"diskspire"|"diskspire-clips"|"diskspire-vault")
        || lower.starts_with(".trash-")
}

pub(crate) fn reserved_leaf(lower:&str)->bool {
    matches!(lower,"desktop"|"documents"|"downloads"|"music"|"pictures"|"movies"|
        "videos"|".config"|".local"|"library"|".bashrc"|".profile"|".zshrc")
}

pub(super) fn protected(p:&Path) -> bool {
    if !p.is_absolute() || p.parent().is_none() || p.parent()==Some(Path::new("/")) {return true}
    let Some(home)=platform::home() else {return true};
    // Only the user's own home or temporary files can be staged. Mounted
    // external volumes can still be inspected and replayed.
    let temp=std::env::temp_dir();
    if p==home || p==temp || home.parent().is_none() || temp.parent().is_none()
        || (!p.starts_with(&home) && !p.starts_with(&temp)) {return true}
    if ["/dev","/sys","/proc","/etc","/usr","/boot","/System","/Library","/Applications","/bin","/sbin"]
        .iter().any(|root|p.starts_with(root)) {return true}
    if platform::data_dir().is_some_and(|d| p.starts_with(&d)||d.starts_with(p)) {return true}
    if p.starts_with(home.join(".local/share/Trash")) || p.starts_with(home.join("Library")) {return true}
    p.components().any(|c|match c {
        Component::Normal(name)=>reserved_component(&name.to_string_lossy().to_ascii_lowercase()),
        Component::ParentDir=>true,_=>false,
    }) || p.file_name().is_none_or(|s|reserved_leaf(&s.to_string_lossy().to_ascii_lowercase()))
}

pub(super) fn validate_path(path:&Path)->Result<(),String> {
    if path.components().any(|c|matches!(c,Component::ParentDir)) {return Err(tr!(Parent).into())}
    if protected(path) || path.to_str().is_none() {return Err(tr!(BadPath).into())}
    if path.to_string_lossy().chars().any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
        return Err(tr!(Ambiguous).into())
    }
    if std::env::current_exe().is_ok_and(|exe|exe.starts_with(path)) {return Err(tr!(Unsafe).into())}
    let home=platform::home().ok_or(tr!(BadPath))?;
    let base=if path.starts_with(&home) {home} else {std::env::temp_dir()};
    let base_info=fs::metadata(&base).map_err(|_|tr!(PathChanged))?;
    for p in path.ancestors() {
        let m=fs::symlink_metadata(p).map_err(|_|tr!(PathChanged))?;
        if is_link(&m) {
            // macOS may spell the OS temp directory using a root-level
            // alias. Keep rejecting every other link, including nested ones.
            #[cfg(target_os="macos")]
            if base==std::env::temp_dir() && (p==Path::new("/var") || p==Path::new("/tmp"))
                && fs::canonicalize(p).is_ok_and(|t|t==Path::new("/private").join(p.file_name().unwrap())) {
                continue
            }
            return Err(tr!(Linked).into())
        }
        if p.starts_with(&base) && m.dev()!=base_info.dev() {return Err(tr!(FixedOnly).into())}
        if p==path && (m.uid()!=unsafe{libc::geteuid()} || (!m.is_file()&&!m.is_dir())) {
            return Err(tr!(Unsafe).into())
        }
    }
    Ok(())
}

pub(super) fn metadata_identity(path:&Path)->Result<(fs::Metadata,(u64,u64)),String>{
    let m=fs::symlink_metadata(path).map_err(|_|tr!(Gone))?;
    if m.ino()==0 || (m.is_file()&&m.nlink()!=1){return Err(tr!(Unsafe).into())}
    let identity=(m.dev(),m.ino());
    Ok((m,identity))
}

pub fn capacity(p:&Path)->(u64,u64) {
    let Ok(s)=CString::new(p.as_os_str().as_bytes()) else {return (0,0)};
    let mut status=std::mem::MaybeUninit::uninit();
    // SAFETY: path is terminated and status is read only after statvfs succeeds.
    let info=unsafe {
        if libc::statvfs(s.as_ptr(),status.as_mut_ptr())!=0 {return (0,0)}
        status.assume_init()
    };
    let unit=info.f_frsize as u64;
    (unit.saturating_mul(info.f_blocks as u64),unit.saturating_mul(info.f_bavail as u64))
}

pub fn drives()->Vec<PathBuf> {
    let mut paths=Vec::new();
    if let Some(home)=platform::home() {paths.push(home);}
    paths.push(PathBuf::from("/"));
    #[cfg(target_os="linux")]
    if let Ok(data)=fs::read_to_string("/proc/self/mountinfo") {
        for raw in data.lines().filter_map(|s|s.split_ascii_whitespace().nth(4)) {
            let mount=PathBuf::from(raw.replace("\\040"," ").replace("\\134","\\"));
            if (mount.starts_with("/media") || mount.starts_with("/mnt") || mount.starts_with("/run/media"))
                && !mount.starts_with("/mnt/wsl") && !mount.starts_with("/mnt/wslg")
                && !paths.contains(&mount) && mount.is_dir() {
                paths.push(mount);
                if paths.len()>=12 {break}
            }
        }
    }
    #[cfg(target_os="macos")]
    if let Ok(entries)=fs::read_dir("/Volumes") {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t|t.is_dir()) {
                paths.push(entry.path());
                if paths.len()>=12 {break}
            }
        }
    }
    paths
}

pub fn open_folder(path:&Path) {
    if !path.is_absolute() || !path.is_dir(){return}
    #[cfg(target_os="macos")]
    let (program,extra)=("/usr/bin/open",Vec::<&str>::new());
    #[cfg(target_os="linux")]
    let (program,extra)=if Path::new("/usr/bin/xdg-open").is_file() {("/usr/bin/xdg-open",vec![])}
        else {("/usr/bin/gio",vec!["open"])};
    let path=path.to_path_buf();
    std::thread::spawn(move || {
        let _=Command::new(program).args(extra).arg(path)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

#[cfg(target_os="linux")]
fn trash(path:&Path)->Result<(),String> {
    let status=Command::new("/usr/bin/gio").args(["trash","--"]).arg(path)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().map_err(|e|format!("{} {e}",tr!(Incomplete)))?;
    if !status.success(){return Err(tr!(Incomplete).into())}
    Ok(())
}

pub fn recycle(items:&[Item],_owner:isize)->Result<(),Failure> {
    recycle_with(items,trash)
}

fn recycle_with(items:&[Item],mut dispatch:impl FnMut(&Path)->Result<(),String>)->Result<(),Failure>{
    if items.is_empty(){return Err(Failure::Before(tr!(NoSelection).into()))}
    recheck(items).map_err(Failure::Before)?;
    for (i,item) in items.iter().enumerate() {
        // gio and NSFileManager run separately for each item. A previous
        // request may have been slow, so revalidate this subtree at handoff.
        if items.len()>1 {
            // Nothing has moved yet if the very first item fails this check.
            verify(item).and_then(|stamp|final_check(std::slice::from_ref(item),&[stamp]))
                .map_err(|e|if i==0 {Failure::Before(e)}else{Failure::After(e)})?;
        }
        dispatch(&item.path).map_err(Failure::After)?;
        if !matches!(item.path.try_exists(),Ok(false)) {return Err(Failure::After(tr!(Incomplete).into()))}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_changed_second_item_is_not_handed_to_the_trash_provider(){
        let root=crate::tests::fixture("unix-queue");
        let first=root.join("first");
        let other=root.join("other");
        fs::write(&first,b"one").unwrap();
        fs::create_dir(&other).unwrap();
        let nested=other.join("item");
        fs::write(&nested,b"two").unwrap();
        let tree=scan(&root,Arc::default()).unwrap();
        let mut items=plan(&tree,&tree.top(0)).unwrap();
        items.sort_by_key(|i|i.dir);
        let mut calls=0;
        let result=recycle_with(&items,|p|{
            calls+=1;
            assert_eq!(p,first);
            // Only rename our own marker within this disposable fixture.
            fs::rename(p,root.join("moved")).unwrap();
            fs::write(&nested,b"the second tree changed").unwrap();
            Ok(())
        });
        assert!(matches!(result,Err(Failure::After(_))));
        assert_eq!(calls,1);
        // The list no longer matches, so the next attempt stops before any request.
        assert!(matches!(recycle_with(&items,|_|panic!("unexpected trash")),Err(Failure::Before(_))));
        assert_eq!(fs::read(&nested).unwrap(),b"the second tree changed");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn protected_locations_are_not_trash_candidates() {
        for dir in ["/","/home","/proc/self","/usr/lib","/etc/passwd","/System/Library","/tmp/demo/.git/data"] {
            assert!(protected(Path::new(dir)),"{dir}");
        }
        let home=platform::home().unwrap();
        assert!(protected(&home));
        assert!(protected(&home.join(".ssh/key")));
        assert!(protected(&home.join("Downloads")));
        assert!(plan(&demo(),&[1]).is_err());
    }
}
