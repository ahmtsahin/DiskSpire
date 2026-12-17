//! Volume accounting is metadata-only. Logical size, allocation, and bytes
//! attributable to other parts of a volume are different quantities.
use super::{storage, Id, Node};
use std::{collections::{hash_map::Entry,HashMap}, ffi::OsString, fs::Metadata,
    path::{Path,PathBuf}, sync::Mutex};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub paths: u64,
    pub repeated: u64,
    pub aliases: u64,
    pub allocated: u64,
    pub savings: u64,
    pub slack: u64,
    pub unknown: u64,
    pub unavailable: u64,
    pub full_volume: bool,
    pub reserved: u64,
    pub known_skips: u32,
    /// Unreadable items that point at a failing drive. Already part of the
    /// skipped count, but never to be mistaken for a protected folder.
    pub drive_errors: u32,
    pub offline: u64,
    pub offline_files: u64,
}

struct Owner {
    path:PathBuf,
    // The row in the parent's listing is known before parallel workers
    // publish their directory batches into the global node vector.
    parent:Id,
    offset:usize,
    bytes:u64,
}

/// Keep one candidate per multi-link file, and no paths for ordinary files.
/// Traversal order (including the order in which workers win a lock) must
/// never transfer bytes between two folders in consecutive snapshots.
#[derive(Default)]
pub(super) struct Links(Mutex<HashMap<(u64,u64),Owner>>);

impl Links {
    fn claim(&self,key:(u64,u64),dir:&Path,n:&Node,offset:usize)->bool{
        let path=dir.join(&n.name);
        match self.0.lock().unwrap().entry(key) {
            Entry::Vacant(slot)=>{
                slot.insert(Owner{path,parent:n.parent,offset,bytes:n.bytes});
                true
            }
            Entry::Occupied(mut slot)=>{
                let owner=slot.get_mut();
                if path<owner.path {
                    // Track the first observed size, as in the progress and
                    // allocation counters. Only its attribution can change.
                    owner.path=path;
                    owner.parent=n.parent;
                    owner.offset=offset;
                }
                false
            }
        }
    }

    // Both scans fold metadata signatures first, with all aliases guarded
    // and uncharged. This preserves identical signatures on both paths.
    fn credit(node:&mut Node,bytes:u64){
        node.bytes=node.bytes.saturating_add(bytes);
        node.files=node.files.saturating_add(1);
    }

    pub(super) fn credit_tree(nodes:&mut [Node],mut i:usize,bytes:u64){
        debug_assert!(nodes[i].alias());
        loop {
            Self::credit(&mut nodes[i],bytes);
            if i==0 {break}
            i=nodes[i].parent as usize;
        }
    }

    pub(super) fn finish_tree(self,nodes:&mut [Node]){
        for owner in self.0.into_inner().unwrap().into_values() {
            let i=nodes[owner.parent as usize].start as usize+owner.offset;
            Self::credit_tree(nodes,i,owner.bytes);
        }
    }

    pub(super) fn finish_summary(self,root:&Path,first:&mut Node,
        pending:&mut HashMap<OsString,Node>)->Result<(),String>{
        for owner in self.0.into_inner().unwrap().into_values() {
            let name=owner.path.strip_prefix(root).ok().and_then(|p|p.iter().next())
                .ok_or(tr!(ScanStopped))?;
            let child=pending.get_mut(name).ok_or(tr!(ScanStopped))?;
            Self::credit(child,owner.bytes);
            Self::credit(first,owner.bytes);
        }
        Ok(())
    }
}

impl Space {
    /// Commutative across workers. An I/O failure that is not reported here
    /// makes the scan incomparable, because its extent is unknown.
    pub(super) fn excluded(&mut self,meta:Option<&Metadata>){
        self.known_skips=self.known_skips.saturating_add(1);
        #[cfg(target_os="linux")]
        let _=meta;
        #[cfg(target_os="macos")]
        if let Some(m)=meta{
            if m.is_file()&&std::os::macos::fs::MetadataExt::st_flags(m)&0x4000_0000!=0{
                self.offline=self.offline.saturating_add(m.len());self.offline_files+=1;
            }
        }
        #[cfg(windows)]
        if let Some(m)=meta{
            use std::os::windows::fs::MetadataExt;
            if m.is_file()&&m.file_attributes()&(0x1000|0x40000|0x400000)!=0{
                self.offline=self.offline.saturating_add(m.len());self.offline_files+=1;
            }
        }
    }
    /// An item that could not be read at all. Its place is known and its size
    /// is not.
    pub(super) fn unread(&mut self,e:&std::io::Error){
        self.excluded(None);
        self.failed(e);
    }
    pub(super) fn failed(&mut self,e:&std::io::Error){
        if super::drive_error(e){self.drive_errors=self.drive_errors.saturating_add(1);}
    }
    pub fn unique(&self)->u64 {self.paths.saturating_sub(self.repeated)}

    pub fn sample(logical:u64)->Self{
        let repeated=2_400_000_000;
        let savings=3_000_000_000;
        let slack=145_000_000;
        Self{paths:logical+repeated,repeated,aliases:4,allocated:logical.saturating_sub(savings)+slack,
            savings,slack,reserved:8_000_000_000,..Self::default()}
    }

    /// True once per identity for progress reporting. Defer attribution of
    /// linked bytes to folders until all names have been observed.
    pub(super) fn include(&mut self,links:&Links,parent:&Path,n:&mut Node,meta:&Metadata,offset:usize)->bool{
        let details=storage::details(parent,&n.name,meta);
        if let Some(info)=details {
            if n.bytes!=info.logical{
                // Use the handle's current length for all totals, including
                // attribution to the first hard link. A changing entry never
                // authorizes cleanup using its stale directory signature.
                n.bytes=info.logical;
                n.guarded=true;
            }
        }
        let logical=n.bytes;
        self.paths=self.paths.saturating_add(logical);
        if let Some(key)=details.as_ref().and_then(|d|d.link) {
            // A name outside this folder may still reference the file. Do not
            // promise reclaimable bytes or stage the name for deletion.
            n.guarded=true;
            let first=links.claim(key,parent,n,offset);
            n.bytes=0;
            n.files=0;
            if !first {
                self.repeated=self.repeated.saturating_add(logical);
                self.aliases+=1;
                return false
            }
        }
        if let Some(actual)=details.and_then(|d|d.allocation){
            self.charge(logical,actual);
        }else{
            self.missing(n);
        }
        true
    }

    pub(super) fn charge(&mut self,logical:u64,actual:u64){
        self.allocated=self.allocated.saturating_add(actual);
        self.savings=self.savings.saturating_add(logical.saturating_sub(actual));
        self.slack=self.slack.saturating_add(actual.saturating_sub(logical));
    }

    pub(super) fn missing(&mut self,n:&mut Node){
        // Without a reliable identity the file could have other owners.
        n.guarded=true;
        self.unavailable+=1;
        self.unknown=self.unknown.saturating_add(n.bytes);
    }

    pub(super) fn merge(&mut self,other:Self) {
        self.known_skips=self.known_skips.saturating_add(other.known_skips);
        self.drive_errors=self.drive_errors.saturating_add(other.drive_errors);
        self.offline=self.offline.saturating_add(other.offline);
        self.offline_files+=other.offline_files;
        self.paths=self.paths.saturating_add(other.paths);
        self.repeated=self.repeated.saturating_add(other.repeated);
        self.aliases+=other.aliases;
        self.allocated=self.allocated.saturating_add(other.allocated);
        self.savings=self.savings.saturating_add(other.savings);
        self.slack=self.slack.saturating_add(other.slack);
        self.unknown=self.unknown.saturating_add(other.unknown);
        self.unavailable+=other.unavailable;
    }

    pub fn difference(&self,(total,free):(u64,u64))->Option<i128>{
        if total==0||free>total {return None}
        Some((total-free)as i128-self.allocated as i128-self.reserved as i128)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{scan,tests::fixture};
    use std::{fs,sync::Arc};

    #[test]
    #[cfg(windows)]
    fn stale_directory_size_does_not_override_the_open_handle_or_allow_cleanup(){
        use std::io::Write;
        let root=fixture("open-ntfs");
        let path=root.join("download.part");
        let mut writer=fs::File::create(&path).unwrap();
        // Keep a guaranteed stale listing even on a filesystem which eagerly
        // refreshes its directory entries. Exercise the real metadata handle.
        let entry=fs::read_dir(&root).unwrap().next().unwrap().unwrap();
        let stale=entry.metadata().unwrap();
        let mut node=Node::new(entry.file_name(),0,&stale);
        writer.write_all(&[1;8192]).unwrap();
        let mut space=Space::default();
        assert!(space.include(&Links::default(),&root,&mut node,&stale,0));
        assert_eq!((node.bytes,space.paths,space.unique()),(8192,8192,8192));
        assert!(node.guarded);
        assert_eq!(space.unique()+space.slack-space.savings-space.unknown,space.allocated);
        drop(writer);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn first_measurement_counts_an_open_download_for_each_scan_mode(){
        use std::{io::Write,sync::atomic::Ordering::Relaxed};
        for background in [false,true]{
            let root=fixture("open-download");
            let child=root.join("nested");
            fs::create_dir(&child).unwrap();
            let mut writer=fs::File::create(child.join("download.part")).unwrap();
            writer.write_all(&vec![5;1_000_000]).unwrap();
            // No second directory pass, flush, seek or close before sampling.
            let tree=if background{scan::background::measure(&root,||false).unwrap().0}
                else{
                    let progress=Arc::new(scan::Progress::default());
                    let t=scan::scan_with(&root,progress.clone(),2).unwrap();
                    assert_eq!(progress.bytes.load(Relaxed),1_000_000);
                    t
                };
            assert_eq!(tree.at(0).bytes,1_000_000);
            assert_eq!(tree.at(1).bytes,1_000_000);
            assert_eq!(tree.space.unique(),1_000_000);
            drop(writer);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn hard_links_count_once_in_interactive_and_scheduled_scans(){
        let root=fixture("one-allocation");
        fs::create_dir(root.join("child")).unwrap();
        let a=root.join("one");let b=root.join("child/two");
        fs::write(&a,vec![7u8;1_000_000]).unwrap();
        if let Err(e)=fs::hard_link(&a,&b){
            fs::remove_dir_all(&root).unwrap();
            if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported){return}
            panic!("{e}");
        }
        let t=scan::scan_with(&root,Arc::default(),4).unwrap();
        let (bg,_)=scan::background::measure(&root,||false).unwrap();
        for tree in [&t,&bg]{
            assert_eq!(tree.at(0).bytes,1_000_000);
            assert_eq!(tree.at(0).files,1);
            let s=tree.space;
            assert_eq!((s.paths,s.repeated,s.aliases),(2_000_000,1_000_000,1));
            assert_eq!(s.unique()+s.slack-s.savings-s.unknown,s.allocated);
            assert_eq!(s.unavailable,0);
        }
        for (i,n) in t.nodes.iter().enumerate().skip(1){
            if !n.dir(){assert!(!crate::shell::allowed(&t,i as u32));}
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn sibling_attribution_and_progress_are_independent_of_worker_order(){
        use std::sync::atomic::Ordering::Relaxed;
        let root=fixture("link-owner");
        let first=root.join("zulu");
        let winner=root.join("alpha").join("deep");
        fs::create_dir(&first).unwrap();
        fs::create_dir_all(&winner).unwrap();
        let source=first.join("original.bin");
        fs::write(&source,[7u8;8192]).unwrap();
        if let Err(e)=fs::hard_link(&source,winner.join("alias.bin")){
            fs::remove_dir_all(&root).unwrap();
            if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported){return}
            panic!("{e}");
        }
        fs::hard_link(&source,root.join("middle.bin")).unwrap();
        fs::write(first.join("regular"),b"abc").unwrap();
        fs::write(winner.join("untouched"),b"12345").unwrap();
        let (bg,count)=scan::background::measure(&root,||false).unwrap();
        assert_eq!(count,3);
        for workers in [1,4,12]{
            let progress=Arc::new(scan::Progress::default());
            let full=scan::scan_with(&root,progress.clone(),workers).unwrap();
            assert_eq!(progress.bytes.load(Relaxed),8_200);
            assert_eq!(progress.files.load(Relaxed),3);
            assert_eq!(full.at(0).sig,bg.at(0).sig);
            for tree in [&full,&bg]{
                assert_eq!((tree.at(0).bytes,tree.at(0).files),(8_200,3));
                assert_eq!(tree.space.aliases,2);
                for (name,size,files) in [("alpha",8197,2),("middle.bin",0,0),("zulu",3,1)]{
                    let node=tree.nodes.iter().find(|n|n.name==name).unwrap();
                    assert_eq!((node.bytes,node.files),(size,files),"{name}");
                    assert!(node.guarded);
                }
            }
            assert_eq!(full.nodes.iter().find(|n|n.name=="deep").unwrap().bytes,8197);
            assert!(full.nodes.iter().find(|n|n.name=="original.bin").unwrap().alias());
            assert!(!full.nodes.iter().find(|n|n.name=="alias.bin").unwrap().alias());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scheduled_ranking_credits_the_winner_before_trimming(){
        let root=fixture("link-top");
        let large=root.join("zz-source");
        fs::write(&large,[0u8;4096]).unwrap();
        let winning=root.join("yy-folder");
        fs::create_dir(&winning).unwrap();
        if let Err(e)=fs::hard_link(&large,winning.join("link")){
            fs::remove_dir_all(&root).unwrap();
            if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported){return}
            panic!("{e}");
        }
        let limit=crate::history::MAX;
        for i in 0..limit*2{fs::write(root.join(format!("a{i:04}")),b"x").unwrap();}
        let (brief,count)=scan::background::measure(&root,||false).unwrap();
        assert_eq!(count,limit*2+2);
        assert_eq!(brief.nodes.len(),limit+1);
        assert_eq!(brief.at(1).name,"yy-folder");
        assert_eq!(brief.at(1).bytes,4096);
        assert_eq!(brief.at(0).bytes,4096+2*limit as u64);
        assert!(!brief.nodes.iter().any(|n|n.name=="zz-source"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_gap_is_signed_and_unavailable_capacity_never_looks_empty(){
        let space=Space{allocated:700,reserved:25,..Space::default()};
        assert_eq!(space.difference((1000,100)),Some(175));
        assert_eq!(space.difference((1000,400)),Some(-125));
        assert_eq!(space.difference((0,0)),None);
    }
}
