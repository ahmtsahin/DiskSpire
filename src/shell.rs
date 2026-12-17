//! Selection, overlap detection and fresh metadata checks are common. The
//! native shell owns dialogs, platform-protected paths and the trash request.
use crate::scan::*;
use std::{fs,path::PathBuf,sync::Arc};
pub mod vault;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) use win32::*;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::*;
#[cfg(target_os="linux")]
mod gtk;
#[cfg(target_os="linux")]
pub(crate) use gtk::{confirm,error,folder_for,take_dialog_returned,request_paste,poll_paste};
#[cfg(target_os="macos")]
mod macos;
#[cfg(target_os="macos")]
pub(crate) use macos::{confirm,error,folder_for};
pub fn folder(owner:isize)->Option<PathBuf>{folder_for(owner,tr!(ChooseScan))}
pub fn allowed(tree:&Tree,id:Id)->bool{
    if id==0||tree.historical||tree.sample||tree.nodes.get(id as usize).is_none_or(flags_unsafe){return false}
    let p=tree.path(id);
    !protected(&p)&&!vault::managed(&p)&&!std::env::current_exe().is_ok_and(|exe|exe.starts_with(&p))
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Item{pub path:PathBuf,pub bytes:u64,pub count:u32,pub signature:u64,pub dir:bool}

/// Bind the confirmation to the object at the selected path. Node::sig
/// includes a directory's descendants, whereas this cheap stamp identifies
/// the directory itself and can be verified again just before dispatch.
fn current(path:&std::path::Path)->Result<(Node,u64),String>{
    validate_path(path)?;
    let (meta,id)=metadata_identity(path)?;
    if is_link(&meta)||(!meta.is_dir()&&!meta.is_file()){return Err(tr!(Unsafe).into())}
    let name=path.file_name().ok_or(tr!(BadPath))?;
    let node=Node::new(name.to_os_string(),0,&meta);
    if flags_unsafe(&node){return Err(tr!(Unsafe).into())}
    let stamp=digest(&(id,node.sig,meta.modified().ok()));
    Ok((node,stamp))
}

// Cheap root checks run both on the review worker and immediately before
// showing the native confirmation. The UI never enumerates descendants.
fn roots(tree:&Tree,ids:&[Id])->Result<Vec<Item>,String>{
    if ids.is_empty()||ids.len()>200{return Err(tr!(SelectLimit).into())}
    let mut list=Vec::new();
    for &id in ids{
        if !allowed(tree,id){return Err(tr!(Unsafe).into())}
        let n=tree.at(id);let p=tree.path(id);
        if !p.starts_with(&tree.root)||p==tree.root{return Err(tr!(Outside).into())}
        let (current,stamp)=current(&p)?;
        if current.dir()!=n.dir() || (!n.dir() && current.sig!=n.sig) {return Err(tr!(Recheck).into())}
        list.push(Item{path:p,bytes:n.bytes,count:n.files,signature:digest(&(n.sig,stamp)),dir:n.dir()})
    }
    for (i,p) in list.iter().enumerate(){if list.iter().enumerate().any(|(j,o)|i!=j&&p.path.starts_with(&o.path)){
        return Err(tr!(Overlap).into())
    }}
    Ok(list)
}

// Windows directory entries do not include object identity in Node::sig.
// Bind every descendant's relative path and handle identity to the approval.
// On Unix the scan signature already includes device, inode and ctime.
#[cfg(windows)]
fn member_stamp(relative:&std::path::Path,identity:(u64,u64),meta:&fs::Metadata)->u64{
    digest(&(relative,identity,meta.modified().ok()))
}

#[cfg(windows)]
fn descendants(tree:&Tree,root:Id)->Result<u64,String>{
    let path=tree.path(root);
    let mut stamp=0u64;
    let mut todo=vec![root];
    while let Some(id)=todo.pop(){
        let n=tree.at(id);
        if id!=root{
            let name=tree.path(id);
            let (m,identity)=metadata_identity(&name)?;
            if is_link(&m)||m.is_dir()!=n.dir(){return Err(tr!(Recheck).into())}
            let relative=name.strip_prefix(&path).map_err(|_|tr!(Outside))?;
            stamp=stamp.wrapping_add(member_stamp(relative,identity,&m));
        }
        todo.extend(n.children());
    }
    Ok(stamp)
}

// Direct callers outside the cart (including shell tests) have no estimate
// worker to capture the identity set for them.
#[cfg(test)]
pub fn plan(tree:&Tree,ids:&[Id])->Result<Vec<Item>,String>{
    let items=roots(tree,ids)?;
    #[cfg(windows)]
    let items={
        let mut items=items;
        for (&id,item) in ids.iter().zip(&mut items){
            if item.dir{item.signature=item.signature.wrapping_add(descendants(tree,id)?);}
        }
        items
    };
    Ok(items)
}
fn verify(item:&Item)->Result<u64,String>{
    let (node,stamp)=current(&item.path)?;
    if node.dir()!=item.dir {return Err(tr!(Recheck).into())}
    let branch=if item.dir{Some(scan(&item.path,Arc::default())?)}else{None};
    let n=branch.as_ref().map_or(&node,|t|t.at(0));
    if flags_unsafe(n)||n.bytes!=item.bytes
        ||n.files!=item.count||n.dir()!=item.dir{
        return Err(tr!(Recheck).into())
    }
    let signature=digest(&(n.sig,stamp));
    #[cfg(windows)]
    let signature=if let Some(t)=branch.as_ref(){
        signature.wrapping_add(descendants(t,0)?)
    }else{signature};
    if signature!=item.signature{return Err(tr!(Recheck).into())}
    Ok(stamp)
}

fn final_check(items:&[Item],stamps:&[u64])->Result<(),String>{
    if stamps.len()!=items.len(){return Err(tr!(Recheck).into())}
    for (item,expected) in items.iter().zip(stamps){
        if current(&item.path)?.1!=*expected{return Err(tr!(Recheck).into())}
    }
    Ok(())
}

pub fn recheck(items:&[Item])->Result<(),String>{
    // A later deep tree can take seconds to walk. Do a second, lightweight
    // identity and metadata pass over *all* selected roots after that walk.
    let stamps=items.iter().map(verify).collect::<Result<Vec<_>,_>>()?;
    final_check(items,&stamps)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn new_hardlink_after_approval_blocks_dispatch(){
        let root=crate::tests::fixture("late-link");
        let source=root.join("report");
        fs::write(&source,b"unchanged").unwrap();
        let tree=scan(&root,Arc::default()).unwrap();
        let items=plan(&tree,&[1]).unwrap();
        match fs::hard_link(&source,root.join("another-name")){
            Ok(())=>{
                assert!(recheck(&items).is_err());
                assert!(plan(&tree,&[1]).is_err());
            }
            Err(e) if matches!(e.kind(),std::io::ErrorKind::PermissionDenied|std::io::ErrorKind::Unsupported)=>{},
            Err(e)=>panic!("{e}"),
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn late_write_is_caught_after_other_items_have_been_verified(){
        let root=crate::tests::fixture("late-write");
        let file=root.join("first.bin");
        fs::write(&file,b"first").unwrap();
        fs::create_dir(root.join("later")).unwrap();
        let tree=scan(&root,Arc::default()).unwrap();
        let items=plan(&tree,&tree.top(0)).unwrap();
        let stamps=items.iter().map(verify).collect::<Result<Vec<_>,_>>().unwrap();
        final_check(&items,&stamps).unwrap();
        fs::write(&file,b"download continued").unwrap();
        assert!(final_check(&items,&stamps).is_err());
        assert!(recheck(&items).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn same_length_replacement_and_nested_changes_invalidate_confirmation(){
        let root=crate::tests::fixture("replace");
        let file=root.join("sample.bin");
        let dir=root.join("selected");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("nested"),b"before").unwrap();
        fs::write(&file,b"abc").unwrap();
        let tree=scan(&root,Arc::default()).unwrap();
        let items=plan(&tree,&tree.top(0)).unwrap();
        let single=items.iter().find(|i|!i.dir).unwrap();
        let folder=items.iter().find(|i|i.dir).unwrap();
        fs::rename(&file,root.join("previous.bin")).unwrap();
        fs::write(&file,b"abc").unwrap();
        assert!(verify(single).is_err());
        fs::write(dir.join("nested"),b"after").unwrap();
        assert!(verify(folder).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
