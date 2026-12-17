//! GTK 3 dialogs loaded on demand, so a headless scanner has no GTK link
//! dependency. winit owns the main loop, GTK runs only for dialogs or paste.
use super::Item;
use crate::{platform, scan::size};
use libloading::Library;
use std::{
    cell::Cell,
    ffi::{c_char, c_int, c_void, CStr, CString, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
};

type Widget = *mut c_void;
type Text = *const c_char;
type TextReceived = unsafe extern "C" fn(Widget, Text, *mut c_void);
const SELECT_FOLDER: c_int = 2;
const ACCEPT: c_int = -3;
const CANCEL: c_int = -6;
const YES: c_int = -8;
const NO: c_int = -9;
const NONE: c_int = -1;
const MESSAGE_QUESTION: c_int = 2;
const MESSAGE_ERROR: c_int = 3;
const BUTTONS_CLOSE: c_int = 2;
const BUTTONS_YES_NO: c_int = 4;
const MODAL: c_int = 1;

// winit's input queue can contain clicks sent while GTK owned the main thread.
// Mark every way out of the dialog, including Escape and Zenity cancellation.
thread_local! {
    static DIALOG_RETURNED: Cell<bool> = const { Cell::new(false) };
}
struct DialogGuard;
impl Drop for DialogGuard {
    fn drop(&mut self) { DIALOG_RETURNED.set(true); }
}
pub(crate) fn take_dialog_returned() -> bool {
    DIALOG_RETURNED.replace(false)
}

struct Gtk {
    _library: Library,
    init: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) -> c_int,
    chooser: unsafe extern "C" fn(Text, Widget, c_int, Text, ...) -> Widget,
    set_folder: unsafe extern "C" fn(Widget, Text) -> c_int,
    add_shortcut: unsafe extern "C" fn(Widget, Text, *mut *mut c_void) -> c_int,
    filename: unsafe extern "C" fn(Widget) -> *mut c_char,
    message: unsafe extern "C" fn(Widget, c_int, c_int, c_int, Text, ...) -> Widget,
    set_title: unsafe extern "C" fn(Widget, Text),
    set_default: unsafe extern "C" fn(Widget, c_int),
    show: unsafe extern "C" fn(Widget) -> c_int,
    destroy: unsafe extern "C" fn(Widget),
    free: unsafe extern "C" fn(*mut c_void),
    iteration: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    display: unsafe extern "C" fn() -> *mut c_void,
    sync: unsafe extern "C" fn(*mut c_void),
    atom: unsafe extern "C" fn(Text) -> *mut c_void,
    clipboard: unsafe extern "C" fn(*mut c_void) -> Widget,
    request_text: unsafe extern "C" fn(Widget, TextReceived, *mut c_void),
}

impl Gtk {
    fn load() -> Option<Self> {
        // SAFETY: the GTK 3 C ABI supplies each symbol with the signature in
        // Gtk. Keep the handle alive as long as any of those pointers exist.
        unsafe {
            let lib = Library::new("libgtk-3.so.0").ok()?;
            macro_rules! function {
                ($name:ident) => { *lib.get(concat!(stringify!($name), "\0").as_bytes()).ok()? };
            }
            if platform::wsl_x11() && std::env::var_os("GDK_BACKEND").is_none() {
                let backends: unsafe extern "C" fn(Text) = function!(gdk_set_allowed_backends);
                backends(c"x11".as_ptr());
            }
            let gtk = Self {
                init: function!(gtk_init_check),
                chooser: function!(gtk_file_chooser_dialog_new),
                set_folder: function!(gtk_file_chooser_set_current_folder),
                add_shortcut: function!(gtk_file_chooser_add_shortcut_folder),
                filename: function!(gtk_file_chooser_get_filename),
                message: function!(gtk_message_dialog_new),
                set_title: function!(gtk_window_set_title),
                set_default: function!(gtk_dialog_set_default_response),
                show: function!(gtk_dialog_run),
                destroy: function!(gtk_widget_destroy),
                free: function!(g_free),
                iteration: function!(g_main_context_iteration),
                display: function!(gdk_display_get_default),
                sync: function!(gdk_display_sync),
                atom: function!(gdk_atom_intern_static_string),
                clipboard: function!(gtk_clipboard_get),
                request_text: function!(gtk_clipboard_request_text),
                _library: lib,
            };
            ((gtk.init)(null_mut(), null_mut()) != 0).then_some(gtk)
        }
    }

    fn current() -> Option<&'static Self> {
        static GTK: OnceLock<Option<Gtk>> = OnceLock::new();
        // GTK must be initialized and invoked on the process's main thread.
        if !main_thread() {return None}
        GTK.get_or_init(Self::load).as_ref()
    }

    /// SAFETY: widget must be a live GTK 3 dialog on the GTK thread.
    unsafe fn close(&self, widget: Widget, response: c_int) {
        // If a widget was already destroyed by GTK, run() returns NONE.
        if response != NONE { (self.destroy)(widget); }
        // There is no gtk_main() between dialogs. Drain pending work without
        // waiting for new input, then wait for the display to process unmap.
        // Bound the loop in case GLib still has a recurring idle source.
        for _ in 0..64 {
            if (self.iteration)(null_mut(), 0) == 0 { break }
        }
        let display = (self.display)();
        if !display.is_null() { (self.sync)(display); }
    }

    fn choose(&self, title: &str, start: &Path, drives: &[PathBuf]) -> Option<PathBuf> {
        let title = CString::new(title).ok()?;
        let accept = CString::new(tr!(PickFolder)).ok()?;
        let cancel = CString::new(tr!(Cancel)).ok()?;
        let start = CString::new(start.as_os_str().as_bytes()).ok()?;
        // SAFETY: labels remain alive during construction. The varargs are
        // (button text, response id) pairs terminated by a null text pointer.
        unsafe {
            let dialog = (self.chooser)(
                title.as_ptr(), null_mut(), SELECT_FOLDER, cancel.as_ptr(), CANCEL,
                accept.as_ptr(), ACCEPT, null::<c_char>(),
            );
            if dialog.is_null() {return None}
            (self.set_folder)(dialog, start.as_ptr());
            for drive in drives {
                if let Ok(path) = CString::new(drive.as_os_str().as_bytes()) {
                    (self.add_shortcut)(dialog, path.as_ptr(), null_mut());
                }
            }
            (self.set_default)(dialog, ACCEPT);
            let result = (self.show)(dialog);
            let mut selected = None;
            if result == ACCEPT {
                let ptr = (self.filename)(dialog);
                if !ptr.is_null() {
                    let bytes = CStr::from_ptr(ptr).to_bytes().to_owned();
                    (self.free)(ptr.cast());
                    selected = Some(PathBuf::from(OsString::from_vec(bytes)));
                }
            }
            self.close(dialog, result);
            selected
        }
    }

    fn ask(&self, title: &str, body: &str, confirm: bool) -> bool {
        let Ok(title) = CString::new(title) else {return false};
        let Ok(body) = CString::new(body) else {return false};
        let (kind, buttons) = if confirm {
            (MESSAGE_QUESTION, BUTTONS_YES_NO)
        } else {
            (MESSAGE_ERROR, BUTTONS_CLOSE)
        };
        // SAFETY: the format is constant, and paths are passed only as a
        // percent-s argument to the plain-text constructor. No markup parsing.
        unsafe {
            let dialog = (self.message)(null_mut(), MODAL, kind, buttons, c"%s".as_ptr(), body.as_ptr());
            if dialog.is_null() {return false}
            (self.set_title)(dialog, title.as_ptr());
            if confirm { (self.set_default)(dialog, NO); }
            let result = (self.show)(dialog);
            self.close(dialog, result);
            confirm && result == YES
        }
    }
}

fn main_thread() -> bool {
    // SAFETY: both calls only return identifiers and take no pointer arguments.
    unsafe { libc::syscall(libc::SYS_gettid) == libc::getpid() as libc::c_long }
}

/// GTK invokes the callback once, possibly before request_text returns.
/// A separate channel for each paste keeps late replies out of a new search.
pub(crate) fn request_paste() -> Option<mpsc::Receiver<String>> {
    unsafe extern "C" fn received(_: Widget, text: Text, data: *mut c_void) {
        // SAFETY: data was transferred to GTK below solely for this callback.
        // The text belongs to GTK and is only valid for the duration of this call.
        let sender = Box::from_raw(data.cast::<mpsc::Sender<String>>());
        if !text.is_null() {
            let bytes = std::slice::from_raw_parts(text.cast::<u8>(), libc::strnlen(text, 4096));
            let _ = sender.send(String::from_utf8_lossy(bytes).into_owned());
        }
    }
    let gtk = Gtk::current()?;
    let (sender, receiver) = mpsc::channel::<String>();
    // SAFETY: Gtk::current limits use to GTK's thread. The clipboard is
    // borrowed from GTK, and the atom name is a static, terminated string.
    unsafe {
        let clipboard = (gtk.clipboard)((gtk.atom)(c"CLIPBOARD".as_ptr()));
        if clipboard.is_null() { return None }
        (gtk.request_text)(clipboard, received, Box::into_raw(Box::new(sender)).cast());
    }
    Some(receiver)
}

pub(crate) fn poll_paste() {
    let Some(gtk) = Gtk::current() else { return };
    // SAFETY: dispatch only ready work on the default context, without blocking.
    for _ in 0..8 {
        if unsafe { (gtk.iteration)(null_mut(), 0) } == 0 { break }
    }
}

fn zenity() -> Command {
    Command::new("/usr/bin/zenity")
}

// Only inspect the mount table for WSL drive roots. Do not enumerate shares,
// probe the alphabet or walk Windows profile directories.
fn drive_mount(line: &str) -> Option<&str> {
    let (fields, volume) = line.split_once(" - ")?;
    let mount = fields.split_ascii_whitespace().nth(4)?;
    let [letter] = mount.strip_prefix("/mnt/")?.as_bytes() else { return None };
    if !letter.is_ascii_lowercase() { return None }
    let mut parts = volume.split_ascii_whitespace();
    if !matches!(parts.next()?, "9p" | "drvfs") { return None }
    let source = parts.next()?.as_bytes();
    (source.len() >= 2 && source[0].eq_ignore_ascii_case(letter) && source[1] == b':')
        .then_some(mount)
}

fn accessible(path: &Path) -> bool {
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: name is a live NUL-terminated path. Only check read/traverse permission.
    path.is_dir() && unsafe { libc::access(name.as_ptr(), libc::R_OK | libc::X_OK) == 0 }
}

fn wsl_drives() -> Vec<PathBuf> {
    if !platform::is_wsl() { return Vec::new() }
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut drives: Vec<_> = mounts.lines().filter_map(drive_mount).map(PathBuf::from)
        .filter(|path| accessible(path)).collect();
    drives.sort();
    drives.dedup();
    drives
}

fn initial_folder(drives: &[PathBuf]) -> PathBuf {
    if !drives.is_empty() {
        if let Ok(cwd) = std::env::current_dir() {
            if drives.iter().any(|d| cwd.parent() == Some(d.join("Users").as_path()))
                && accessible(&cwd) {
                return cwd;
            }
        }
    }
    platform::home().filter(|path| accessible(path)).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn folder_for(_owner: isize,label:&str) -> Option<PathBuf> {
    if !main_thread() {return None}
    let _guard = DialogGuard;
    let title = format!("DiskSpire · {label}");
    let drives = wsl_drives();
    let start = initial_folder(&drives);
    let path = if let Some(gtk) = Gtk::current() {
        gtk.choose(&title, &start, &drives)?
    } else {
        let result = zenity().args(["--file-selection","--directory"])
            .arg("--filename").arg(start.join(""))
            .arg(format!("--title={title}")).output();
        let Ok(mut result) = result else {
            error("Install GTK 3 or Zenity, or open a directory with DiskSpire --path.");
            return None;
        };
        if !result.status.success() {return None}
        if result.stdout.last() == Some(&b'\n') {result.stdout.pop();}
        PathBuf::from(OsString::from_vec(result.stdout))
    };
    (path.is_absolute() && path.is_dir()).then_some(path)
}

pub fn error(message: &str) {
    eprintln!("DiskSpire: {message}");
    if !main_thread() {return}
    if let Some(gtk) = Gtk::current() {
        gtk.ask("DiskSpire", message, false);
    } else {
        let _ = zenity().args(["--error","--no-markup","--title=DiskSpire"])
            .arg(format!("--text={message}")).status();
    }
}

pub fn confirm(owner: isize, items: &[Item], bytes: u64) -> bool {
    if owner==0 || items.is_empty() || !main_thread() {return false}
    let mut names = Vec::new();
    for item in items {
        // A path that cannot be shown unambiguously must not be approved.
        let Some(path)=item.path.to_str() else {return false};
        if path.chars().any(|c|c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
            return false;
        }
        if names.len()<6 {names.push(path.to_owned());}
    }
    if items.len()>6 {names.push(msg!(OtherItems,items.len()-6));}
    let title = format!("DiskSpire · {}", tr!(FinalConfirm));
    let body = format!("{}\n{} · {}\n\n{}\n\n{}",tr!(Question),msg!(Units,items.len()),size(bytes),names.join("\n"),tr!(Warning));
    let _guard = DialogGuard;
    if let Some(gtk) = Gtk::current() {
        gtk.ask(&title, &body, true)
    } else {
        zenity().args(["--question","--default-cancel","--no-markup"])
            .arg(format!("--title={title}")).arg(format!("--text={body}"))
            .status().is_ok_and(|s|s.success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_exclude_unc_shares_and_non_drive_mounts() {
        let mount = |target, fs, source| {
            let line = format!("73 59 0:23 / {target} rw - {fs} {source} rw");
            drive_mount(&line).map(str::to_owned)
        };
        assert_eq!(mount("/mnt/c", "9p", r"C:\134").as_deref(), Some("/mnt/c"));
        assert_eq!(mount("/mnt/d", "drvfs", "D:").as_deref(), Some("/mnt/d"));
        assert_eq!(mount("/mnt/s", "9p", r"\\server\share"), None);
        assert_eq!(mount("/mnt/n", "nfs", "server:/path"), None);
        assert_eq!(mount("/mnt/wslg", "9p", "W:"), None);
        assert_eq!(mount("/mnt/c/data", "9p", "C:"), None);
    }

    #[test]
    fn dialog_return_marker_is_consumed_once() {
        drop(DialogGuard);
        assert!(take_dialog_returned());
        assert!(!take_dialog_returned());
    }
}
