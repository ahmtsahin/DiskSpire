//! Unix scans are confined to the selected volume. Linux bind mounts may
//! point back into the same filesystem, so st_dev alone cannot detect them.
use std::{
    ffi::OsStr, fs, os::unix::fs::MetadataExt, path::Path,
};
#[cfg(target_os = "linux")]
use std::{
    collections::{HashMap, HashSet}, ffi::OsString,
    os::unix::ffi::OsStringExt, path::PathBuf,
};

pub(super) struct Boundary {
    device: u64,
    #[cfg(target_os = "linux")]
    mounts: HashMap<PathBuf, HashSet<OsString>>,
}

impl Boundary {
    pub(super) fn new(root: &Path, meta: &fs::Metadata) -> Result<Self,String> {
        // A trailing slash on a symbolic link can make lstat follow it.
        let stripped = root.components().collect::<std::path::PathBuf>();
        if !fs::symlink_metadata(&stripped).is_ok_and(|m| m.is_dir() && m.dev()==meta.dev() && m.ino()==meta.ino()) {
            return Err(tr!(SelectLocal).into());
        }
        #[cfg(target_os = "linux")]
        let mounts = {
            let actual = fs::canonicalize(root).map_err(|_|tr!(SelectLocal))?;
            if ["/proc", "/sys", "/dev"].iter().any(|p|actual.starts_with(p)) {
                return Err(tr!(SelectLocal).into());
            }
            let mut mounts = HashMap::<PathBuf,HashSet<OsString>>::new();
            if let Ok(data) = fs::read("/proc/self/mountinfo") {
                for row in data.split(|&v| v==b'\n') {
                    let Some(raw) = row.split(|&v| v==b' ').nth(4) else { continue };
                    let mount = decode(raw);
                    let Ok(relative) = mount.strip_prefix(&actual) else { continue };
                    if let (Some(dir),Some(name)) = (relative.parent(),relative.file_name()) {
                        mounts.entry(root.join(dir)).or_default().insert(name.to_owned());
                    }
                }
            }
            mounts
        };
        Ok(Self {
            device:meta.dev(),
            #[cfg(target_os="linux")]
            mounts,
        })
    }

    fn mounted(&self, parent:&Path, name:&OsStr) -> bool {
        #[cfg(target_os="linux")]
        return self.mounts.get(parent).is_some_and(|names|names.contains(name));
        #[cfg(not(target_os="linux"))]
        {let _=(parent,name);false}
    }

    pub(super) fn includes(&self, parent:&Path, name:&OsStr, meta:&fs::Metadata) -> bool {
        !self.mounted(parent,name) && meta.dev()==self.device
    }

    /// A network share that has gone away reports input and output errors of
    /// its own. They are no sign that the scanned drive is failing.
    pub(super) fn own_error(&self, parent:&Path, name:&OsStr, e:std::io::Error) -> std::io::Error {
        if self.mounted(parent,name) {std::io::ErrorKind::Other.into()} else {e}
    }

    /// Recheck directories between queueing and descent. A junction or link
    /// observed during a scan contributes to the omitted count, never its target.
    pub(super) fn check(&self, path:&Path) -> std::io::Result<bool> {
        fs::symlink_metadata(path).map(|m|m.is_dir() && m.dev()==self.device)
    }
}

#[cfg(target_os="linux")]
fn decode(mut field:&[u8]) -> PathBuf {
    let mut bytes=Vec::with_capacity(field.len());
    while let Some(&v)=field.first() {
        if v==b'\\' && field.len()>=4 && (b'0'..=b'3').contains(&field[1])
            && field[2..4].iter().all(|n|(b'0'..=b'7').contains(n)) {
            bytes.push((field[1]-b'0')*64+(field[2]-b'0')*8+(field[3]-b'0'));
            field=&field[4..];
        }else{
            bytes.push(v);
            field=&field[1..];
        }
    }
    PathBuf::from(OsString::from_vec(bytes))
}

#[cfg(all(test,target_os="linux"))]
#[test]
fn bind_paths_with_whitespace_and_escapes() {
    assert_eq!(decode(br"/tmp/My\040files/A\134B"), Path::new(r"/tmp/My files/A\B"));
}

#[cfg(all(test,target_os="linux"))]
#[test]
fn a_lost_mount_is_not_blamed_on_the_scanned_drive() {
    let lost=||std::io::Error::from_raw_os_error(libc::EIO);
    let home=Path::new("/home/me");
    let b=Boundary {device:1, mounts:HashMap::from([(home.to_owned(),HashSet::from([OsString::from("share")]))])};
    assert!(!super::drive_error(&b.own_error(home,OsStr::new("share"),lost())));
    assert!(super::drive_error(&b.own_error(home,OsStr::new("photos"),lost())));
    assert!(super::drive_error(&b.own_error(Path::new("/home"),OsStr::new("share"),lost())));
}
