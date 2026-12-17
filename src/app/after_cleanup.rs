//! Update the displayed snapshot after a confirmed move. This is an in-memory
//! edit, not a new disk measurement: it must never be saved as scan history.
use super::*;

fn contribution(n:&Node)->u64 {
    digest(&(n.sig,&n.name,n.bytes,n.files))
}

fn subtract_branch(tree:&mut Tree, id:Id) {
    // The assembly pass folds child contributions by wrapping addition.
    // Replace just the changed contribution at each level up to the root.
    let branch=tree.at(id);
    let (bytes,files)=(branch.bytes,branch.files);
    let mut parent=branch.parent;
    let mut removed=contribution(branch);
    tree.space.paths=tree.space.paths.saturating_sub(bytes);
    loop {
        let n=&mut tree.nodes[parent as usize];
        let before=contribution(n);
        n.bytes=n.bytes.saturating_sub(bytes);
        n.files=n.files.saturating_sub(files);
        n.sig=n.sig.wrapping_sub(removed);
        if parent==0 {break}
        removed=before.wrapping_sub(contribution(n));
        parent=n.parent;
    }
}

fn compact(tree:&mut Tree, ids:&[Id], measured:(u64,u64,u64))->Result<(),String> {
    let count=tree.nodes.len();
    let mut drop_prefix=vec![0u32;count+1];
    // Fail closed on ambiguous results, including a replacement at a path
    // we just moved. Never take a second pass over unrelated disk contents.
    for &id in ids {
        if id==0 || id as usize>=count || !shell::allowed(tree,id)
            || !matches!(std::fs::symlink_metadata(tree.path(id)),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
            return Err(tr!(Recheck).into())
        }
        drop_prefix[id as usize+1]=1;
    }
    for &id in ids {subtract_branch(tree,id);}
    // Parents precede children, so propagate removals in a single forward pass.
    // Prefix counts then remap both ends of each contiguous children range.
    for i in 1..count {
        let parent=tree.nodes[i].parent as usize;
        if drop_prefix[parent+1]!=0 {drop_prefix[i+1]=1;}
    }
    for i in 1..=count {drop_prefix[i]+=drop_prefix[i-1];}
    let remap=|old:Id|old-drop_prefix[old as usize];
    let mut i=0;
    tree.nodes.retain_mut(|n|{
        i+=1;
        if drop_prefix[i]!=drop_prefix[i-1] {return false}
        n.parent=remap(n.parent);
        n.start=remap(n.start);
        n.end=remap(n.end);
        true
    });
    let (allocated,savings,slack)=measured;
    tree.space.allocated=tree.space.allocated.saturating_sub(allocated);
    tree.space.savings=tree.space.savings.saturating_sub(savings);
    tree.space.slack=tree.space.slack.saturating_sub(slack);
    // The protected total cannot be inferred after the vault and trash change.
    tree.admin_bytes=None;
    Ok(())
}

impl App {
    pub(super) fn invalidate_move(&mut self, message:String) {
        self.install(demo());
        self.zones.clear();
        self.say(message);
    }

    pub(super) fn refresh_after_move(&mut self) {
        let Some(space)=self.reviewed_space.take() else {
            self.invalidate_move(tr!(Recheck).into());return
        };
        let ids=self.cart.clone();
        let tree=self.live.clone();
        let snaps=std::mem::take(&mut self.snaps);
        let series=std::mem::take(&mut self.series);
        self.install(demo());
        self.zones.clear();
        let (send,recv)=mpsc::channel();
        self.job=Some(Job::Update(recv));
        let language=crate::lang::current();
        std::thread::spawn(move||{
            crate::lang::set(language);
            let result=(||{
                let mut tree=Arc::try_unwrap(tree).map_err(|_|tr!(Recheck).to_string())?;
                compact(&mut tree,&ids,space)?;
                let cap=shell::capacity(&tree.root);
                Ok(Completed{tree,cap,snaps,series,message:Some(tr!(RecycleDone).into())})
            })();
            let _=send.send(result);
        });
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{fs,path::Path};

    #[test]
    fn completed_move_updates_only_selected_branches_without_rescanning_the_drive(){
        let root=crate::tests::fixture("selected-move");
        let kept=root.join("kept");
        let other=root.join("other");
        fs::create_dir(&kept).unwrap();
        fs::create_dir_all(other.join("child")).unwrap();
        fs::write(kept.join("keep.bin"),b"1234").unwrap();
        fs::write(kept.join("gone.bin"),b"123456").unwrap();
        fs::write(other.join("child").join("old.bin"),b"123").unwrap();
        fs::write(root.join("last.bin"),b"xx").unwrap();
        let mut tree=scan(&root,Default::default()).unwrap();
        let id=|path:&Path|(1..tree.nodes.len()as u32).find(|&i|tree.path(i)==path).unwrap();
        let selected=[id(&kept.join("gone.bin")),id(&other)];
        tree.method=Method::Mft;
        tree.admin_bytes=Some(16);
        // Only move synthetic fixture items within the fixture. The extra file
        // must not enter this snapshot, as it would during a full rescan.
        fs::rename(kept.join("gone.bin"),root.join("parked")).unwrap();
        fs::rename(&other,root.join("parked2")).unwrap();
        fs::write(kept.join("new.bin"),b"unrelated").unwrap();
        compact(&mut tree,&selected,(0,0,0)).unwrap();
        assert_eq!((tree.at(0).bytes,tree.at(0).files,tree.nodes.len()),(6,2,4));
        assert_eq!(tree.space.paths,6);
        assert!(tree.admin_bytes.is_none());
        for (i,n) in tree.nodes.iter().enumerate(){
            for c in n.children(){
                assert!(c as usize>i && tree.at(c).parent==i as Id);
                assert!(tree.path(c).exists());
            }
        }
        let folder=tree.top(0).into_iter().find(|&k|tree.path(k)==kept).unwrap();
        assert_eq!(tree.at(folder).bytes,4);
        assert_eq!(tree.top(folder).len(),1);
        assert!(compact(&mut tree,&[folder],(0,0,0)).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
