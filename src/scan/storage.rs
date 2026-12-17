//! Metadata-only accounting for regular files. Unknown allocation is not
//! zero. A sparse file, on the other hand, may genuinely occupy zero blocks.
use std::{ffi::OsStr,fs,path::Path};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct Details {
    /// Length measured on the same object as the allocation and link count.
    pub logical:u64,
    pub allocation:Option<u64>,
    /// Only multi-link files need an entry in the scan's identity set.
    pub link:Option<(u64,u64)>,
}

#[cfg(unix)]
pub(crate) fn details(_parent:&Path,_name:&OsStr,meta:&fs::Metadata)->Option<Details>{
    use std::os::unix::fs::MetadataExt;
    if !meta.is_file() || meta.nlink()==0 {return None}
    #[cfg(target_os="macos")]
    {
        use std::os::macos::fs::MetadataExt as MacMetadataExt;
        const SF_DATALESS:u32=0x4000_0000;
        if MacMetadataExt::st_flags(meta)&SF_DATALESS!=0 {return None}
    }
    let link=if meta.nlink()>1 {
        if meta.ino()==0{return None}
        Some((meta.dev(),meta.ino()))
    }else{None};
    // POSIX st_blocks is expressed in 512-byte units, not st_blksize.
    Some(Details{logical:meta.len(),allocation:meta.blocks().checked_mul(512),link})
}

#[cfg(windows)]
fn local(meta:&fs::Metadata)->bool{
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT,FILE_ATTRIBUTE_OFFLINE,FILE_ATTRIBUTE_DEVICE,
        FILE_ATTRIBUTE_RECALL_ON_OPEN,FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    };
    const SKIP:u32=FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_OFFLINE|FILE_ATTRIBUTE_DEVICE
        |FILE_ATTRIBUTE_RECALL_ON_OPEN|FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    meta.is_file() && meta.file_attributes()&SKIP==0
}

#[cfg(windows)]
fn standard(path:&Path)->Option<(fs::File,fs::Metadata,windows_sys::Win32::Storage::FileSystem::FILE_STANDARD_INFO)>{
    use std::{mem::{MaybeUninit,size_of},os::windows::{fs::OpenOptionsExt,io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandleEx,FileStandardInfo,FILE_STANDARD_INFO,
        FILE_READ_ATTRIBUTES,FILE_FLAG_OPEN_REPARSE_POINT,FILE_FLAG_OPEN_NO_RECALL,
    };
    // No GENERIC_READ, content requests, or exclusive lock on an active file.
    let file=fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL|FILE_FLAG_OPEN_REPARSE_POINT)
        .open(super::exact(path)).ok()?;
    let current=file.metadata().ok()?;
    if !local(&current){return None}
    let handle=file.as_raw_handle();
    let mut standard=MaybeUninit::<FILE_STANDARD_INFO>::uninit();
    // SAFETY: all the queries below use this same live handle. Each output
    // exactly matches its information class and is read only after success.
    let info=unsafe{
        if GetFileInformationByHandleEx(handle,FileStandardInfo,standard.as_mut_ptr().cast(),
            size_of::<FILE_STANDARD_INFO>() as u32)==0{return None}
        standard.assume_init()
    };
    if info.Directory!=0 || info.DeletePending!=0 || info.NumberOfLinks==0 || info.EndOfFile<0{return None}
    Some((file,current,info))
}

/// A point probe cannot independently update a shared file's attribution.
/// Hard links are accounted for together during the full directory scan.
#[cfg(windows)]
pub(crate) fn live_size(path:&Path)->Option<u64>{
    let (_,_,info)=standard(path)?;
    (info.NumberOfLinks==1).then_some(info.EndOfFile as u64)
}

#[cfg(windows)]
pub(crate) fn details(parent:&Path,name:&OsStr,meta:&fs::Metadata)->Option<Details>{
    use std::{mem::{MaybeUninit,size_of},os::windows::{fs::MetadataExt,io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle,GetFileInformationByHandleEx,
        FileCompressionInfo,FILE_COMPRESSION_INFO,BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_SPARSE_FILE,FILE_ATTRIBUTE_COMPRESSED,
    };
    if !local(meta) || Path::new(name).file_name()!=Some(name){return None}
    let (file,current,info)=standard(&parent.join(name))?;
    if current.creation_time()!=meta.creation_time(){return None}
    let handle=file.as_raw_handle();
    let link=if info.NumberOfLinks>1 {
        let mut object=MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        let object=unsafe{
            if GetFileInformationByHandle(handle,object.as_mut_ptr())==0{return None}
            object.assume_init()
        };
        let id=(u64::from(object.nFileIndexHigh)<<32)|u64::from(object.nFileIndexLow);
        if id==0 || object.nNumberOfLinks!=info.NumberOfLinks{return None}
        Some((u64::from(object.dwVolumeSerialNumber),id))
    }else{None};
    // NTFS can cache an older size on the parent while a writer is open.
    // EndOfFile and AllocationSize come from one handle query.
    let logical=info.EndOfFile as u64;
    let allocation=if current.file_attributes()&(FILE_ATTRIBUTE_COMPRESSED|FILE_ATTRIBUTE_SPARSE_FILE)!=0 {
        let mut compression=MaybeUninit::<FILE_COMPRESSION_INFO>::uninit();
        unsafe{
            if GetFileInformationByHandleEx(handle,FileCompressionInfo,compression.as_mut_ptr().cast(),
                size_of::<FILE_COMPRESSION_INFO>() as u32)==0{None}
            else{u64::try_from(compression.assume_init().CompressedFileSize).ok()}
        }
    }else{u64::try_from(info.AllocationSize).ok()};
    Some(Details{logical,allocation,link})
}

/// Whether this root covers a whole filesystem and how much free space the
/// filesystem reserves from ordinary users. Scope is never inferred from size.
#[cfg(unix)]
pub(crate) fn scope(path:&Path)->(bool,u64){
    use std::{ffi::CString,os::unix::{ffi::OsStrExt,fs::MetadataExt}};
    let Ok(here)=fs::symlink_metadata(path) else{return (false,0)};
    if !here.is_dir(){return (false,0)}
    let Ok(root)=fs::canonicalize(path) else{return (false,0)};
    let full=match root.parent(){
        None=>true,
        Some(parent)=>fs::metadata(parent).is_ok_and(|p|p.dev()!=here.dev()),
    };
    let Ok(raw)=CString::new(root.as_os_str().as_bytes()) else{return (false,0)};
    let mut stat=std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: stat is properly aligned and raw remains terminated during statvfs.
    let info=unsafe{
        if libc::statvfs(raw.as_ptr(),stat.as_mut_ptr())!=0{return (full,0)}
        stat.assume_init()
    };
    let reserved=(info.f_bfree as u64).saturating_sub(info.f_bavail as u64)
        .saturating_mul(info.f_frsize as u64);
    (full,reserved)
}

#[cfg(windows)]
pub(crate) fn scope(path:&Path)->(bool,u64){
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    if !path.is_absolute() || !fs::symlink_metadata(path).is_ok_and(|m|m.is_dir()){
        return (false,0)
    }
    let mut mount:Vec<_>=path.as_os_str().encode_wide()
        .map(|w|if w==47{92}else{w}).collect();
    if mount.contains(&0){return (false,0)}
    if mount.last()!=Some(&92){mount.push(92)}
    mount.push(0);
    let mut guid=[0u16;64];
    // SAFETY: mount is terminated and guid has room for a volume GUID path.
    let full=unsafe{GetVolumeNameForVolumeMountPointW(mount.as_ptr(),guid.as_mut_ptr(),guid.len() as u32)!=0};
    // Quotas can vary per user. Do not invent a system reserve on Windows.
    (full,0)
}

#[cfg(test)]
mod tests{
    use super::*;

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new()->Self{Self(crate::tests::fixture("storage"))}
        fn file(&self,name:&str)->Details{
            let m=fs::symlink_metadata(self.0.join(name)).unwrap();
            details(&self.0,OsStr::new(name),&m).unwrap()
        }
    }
    impl Drop for Fixture{
        fn drop(&mut self){fs::remove_dir_all(&self.0).unwrap();}
    }

    #[test]
    fn hard_links_share_identity_only_when_multiple_names_exist(){
        let f=Fixture::new();
        let path=f.0.join("first");
        fs::write(&path,[7u8;8192]).unwrap();
        let initial=f.file("first");
        assert!(initial.link.is_none());
        if let Err(e)=fs::hard_link(&path,f.0.join("other")){
            if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported){return}
            panic!("creating test hard link failed: {e}");
        }
        let a=f.file("first");
        let b=f.file("other");
        assert!(a.link.is_some());
        assert_eq!(a,b);
        assert!(!scope(&f.0).0);
    }

    #[test]
    fn allocation_uses_blocks_even_when_logical_size_is_large(){
        let f=Fixture::new();
        let path=f.0.join("holes");
        let file=fs::File::create(&path).unwrap();
        #[cfg(windows)]
        {
            use std::{ffi::c_void,os::windows::io::AsRawHandle,ptr::{null,null_mut}};
            #[link(name="kernel32")]
            unsafe extern "system" {
                fn DeviceIoControl(device:*mut c_void,code:u32,input:*const c_void,input_size:u32,
                    output:*mut c_void,output_size:u32,returned:*mut u32,overlapped:*mut c_void)->i32;
            }
            const FSCTL_SET_SPARSE:u32=0x900c4;
            let mut returned=0;
            // SAFETY: only the newly created fixture file is marked sparse.
            // An unsupported filesystem cannot exercise this Windows case.
            if unsafe{DeviceIoControl(file.as_raw_handle(),FSCTL_SET_SPARSE,null(),0,
                null_mut(),0,&mut returned,null_mut())}==0{return}
        }
        file.set_len(8*1024*1024).unwrap();
        drop(file);
        let info=f.file("holes");
        let meta=fs::symlink_metadata(path).unwrap();
        assert!(info.link.is_none());
        #[cfg(windows)]
        assert!(info.allocation.is_some_and(|n|n<meta.len()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(info.allocation,Some(meta.blocks()*512));
            assert!(scope(Path::new("/")).0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_and_directories_never_count_as_regular_files(){
        let f=Fixture::new();
        std::os::unix::fs::symlink("missing",f.0.join("alias")).unwrap();
        for path in [&f.0,&f.0.join("alias")] {
            let meta=fs::symlink_metadata(path).unwrap();
            assert!(details(&f.0,path.file_name().unwrap(),&meta).is_none());
        }
    }
}
