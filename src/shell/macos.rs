//! Main-thread AppKit dialogs. Only the Foundation trash request runs on the
//! cleanup worker. Paths never pass through a command interpreter.
use super::Item;
use crate::scan::size;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication, NSModalResponseOK, NSOpenPanel,
};
use objc2_foundation::{MainThreadMarker, NSFileManager, NSString, NSURL};
use std::{
    ffi::{CStr, OsString},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

pub fn folder_for(_owner: isize,label:&str) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new()?;
    // SAFETY: winit owns the application on the main thread. The selected
    // file URL is retained while its native byte representation is copied.
    autoreleasepool(|_| unsafe {
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(false);
        panel.setResolvesAliases(false);
        panel.setCanCreateDirectories(false);
        panel.setMessage(Some(&NSString::from_str(label)));
        panel.setPrompt(Some(&NSString::from_str(tr!(PickFolder))));
        if panel.runModal() != NSModalResponseOK { return None }
        let url = panel.URL()?;
        if !url.isFileURL() { return None }
        let bytes = CStr::from_ptr(url.fileSystemRepresentation().as_ptr()).to_bytes();
        let path = PathBuf::from(OsString::from_vec(bytes.to_owned()));
        (path.is_absolute() && path.is_dir()).then_some(path)
    })
}

pub fn error(message: &str) {
    eprintln!("DiskSpire: {message}");
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: only open AppKit dialogs on the main thread. A startup error
    // can precede creation of the winit window.
    autoreleasepool(|_| unsafe {
        let _app = NSApplication::sharedApplication(mtm);
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Critical);
        alert.setMessageText(&NSString::from_str("DiskSpire"));
        alert.setInformativeText(&NSString::from_str(message));
        alert.runModal();
    });
}

pub fn confirm(owner: isize, items: &[Item], bytes: u64) -> bool {
    if owner == 0 || items.is_empty() { return false }
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let mut names = Vec::new();
    for item in items {
        let Some(path) = item.path.to_str() else { return false };
        if path.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
            return false;
        }
        if names.len() < 6 { names.push(path.to_owned()); }
    }
    if items.len() > 6 { names.push(msg!(OtherItems, items.len()-6)); }
    let body = format!("{} · {}\n\n{}\n\n{}", msg!(Units, items.len()), size(bytes), names.join("\n"), tr!(Warning));
    // SAFETY: the dialog is modal on the main thread. Cancel is the first
    // and default button. Only an explicit second button response approves.
    autoreleasepool(|_| unsafe {
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(tr!(Question)));
        alert.setInformativeText(&NSString::from_str(&body));
        let cancel = alert.addButtonWithTitle(&NSString::from_str(tr!(Cancel)));
        let accept = alert.addButtonWithTitle(&NSString::from_str(tr!(FinalConfirm)));
        cancel.setKeyEquivalent(&NSString::from_str("\r"));
        accept.setKeyEquivalent(&NSString::from_str(""));
        alert.runModal() == NSAlertSecondButtonReturn
    })
}

pub(super) fn trash(path: &Path) -> Result<(), String> {
    if !path.is_absolute() { return Err(tr!(BadPath).into()) }
    let native = path.to_str().ok_or(tr!(BadPath))?;
    let metadata = std::fs::symlink_metadata(path).map_err(|_|tr!(PathChanged))?;
    if !metadata.is_file() && !metadata.is_dir() { return Err(tr!(Unsafe).into()) }
    // SAFETY: filesystem path, not a URL string. The worker has an explicit
    // autorelease pool and uses no AppKit. A failed trash operation is final.
    autoreleasepool(|_| unsafe {
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(native),metadata.is_dir());
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e|format!("{} {}",tr!(Incomplete),e.localizedDescription()))
    })
}
