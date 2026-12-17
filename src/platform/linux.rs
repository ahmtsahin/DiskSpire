use std::{env, fs, path::{Path,PathBuf}};

pub const NAME: &str = "Linux";

pub fn is_wsl() -> bool {
    env::var_os("WSL_DISTRO_NAME").is_some() || env::var_os("WSL_INTEROP").is_some()
        || fs::read_to_string("/proc/sys/kernel/osrelease")
            .is_ok_and(|s| s.to_ascii_lowercase().contains("microsoft"))
}

/// WSLg can retain the old Wayland client-side frame over a maximized
/// window. Use its XWayland bridge when a local X display is provided.
pub fn wsl_x11() -> bool {
    use std::os::unix::fs::FileTypeExt;
    if !is_wsl() || env::var("WINIT_UNIX_BACKEND").as_deref()==Ok("wayland") {return false}
    let Ok(display)=env::var("DISPLAY") else {return false};
    let Some(local)=display.strip_prefix(':') else {return false};
    let Some(number)=local.split('.').next().and_then(|n| n.parse::<u32>().ok()) else {return false};
    // A standalone X server may listen on an abstract socket only.
    env::var_os("WAYLAND_DISPLAY").is_none_or(|v|v=="/dev/null")
        || fs::metadata(format!("/tmp/.X11-unix/X{number}")).is_ok_and(|m|m.file_type().is_socket())
}

// Do not force D3D12 for native Wayland, non-WSL systems or explicit
// user driver selections. The Wayland EGL bridge can fail during swap.
fn bridge_available()->bool{
    wsl_x11() && Path::new("/dev/dxg").exists()
        && env::var_os("WAYLAND_SOCKET").is_none()
        && env::var_os("LIBGL_ALWAYS_SOFTWARE").is_none()
        && env::var_os("WGPU_BACKEND").is_none_or(|s|s=="gl")
        && env::var_os("GALLIUM_DRIVER").is_none_or(|s|s=="d3d12")
}

/// Apply WSLg driver selection only to this UI process. EGL probes Wayland
/// before X11 even with EGL_PLATFORM set. The invalid socket path keeps it
/// on the same display backend as winit without modifying the user's shell.
pub fn prepare_display() {
    use std::{os::unix::process::CommandExt, process::Command};
    if !bridge_available() || bridge_enabled(){return}
    let Ok(exe)=env::current_exe() else{return};
    let mut launch=Command::new(exe);
    launch.args(env::args_os().skip(1)).env("GALLIUM_DRIVER","d3d12")
        .env("WAYLAND_DISPLAY","/dev/null");
    // Mesa tries DRI3 before the working D3D12 bridge. Keep fatal messages
    // and our own adapter / fallback diagnostics, or honor the user's level.
    if env::var_os("EGL_LOG_LEVEL").is_none(){launch.env("EGL_LOG_LEVEL","fatal");}
    let e=launch.exec();
    eprintln!("DiskSpire: {e}");
}

pub fn bridge_enabled()->bool{
    bridge_available() && env::var("GALLIUM_DRIVER").as_deref()==Ok("d3d12")
        && env::var("WAYLAND_DISPLAY").as_deref()==Ok("/dev/null")
}

pub fn data_dir() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p|p.is_absolute())
        .or_else(||super::home().map(|p|p.join(".local/share")))
        .map(|p|p.join("diskspire"))
}

pub fn clip_dir() -> Option<PathBuf> {
    data_dir().map(|p|p.join("clips"))
}

pub fn locale() -> String {
    ["LC_ALL","LC_MESSAGES","LANG"].into_iter().filter_map(|k|env::var(k).ok())
        .find(|s|!s.is_empty()).unwrap_or_else(||"en".into())
        .split(['.','@']).next().unwrap_or("en").replace('_',"-")
}

pub fn saving_power() -> bool {
    let Ok(devices)=fs::read_dir("/sys/class/power_supply") else {return false};
    devices.flatten().any(|dev| {
        let path=dev.path();
        fs::read_to_string(path.join("type")).is_ok_and(|s|s.trim()=="Battery")
            && fs::read_to_string(path.join("status")).is_ok_and(|s|s.trim()=="Discharging")
    })
}

/// Prefer fontconfig when available. Resolve faces once per script in draw.rs.
/// Many distributions install the same faces in different locations.
pub fn font_paths(script:&str)->Vec<(PathBuf,u32)> {
    let mut paths=Vec::new();
    if let Some(exe)=super::command("fc-match") {
        let pattern=match script {
            "ja"|"ko"|"zh"=>format!("sans-serif:lang={script}"),
            "symbol"=>"sans-serif:charset=2192".into(),
            _=>"sans-serif".into(),
        };
        if let Ok(o)=std::process::Command::new(exe)
            .args(["-f","%{file}\n%{index}",&pattern]).output() {
            if let Ok(s)=std::str::from_utf8(&o.stdout) {
                if let Some((file,index))=s.split_once('\n') {
                    if Path::new(file).is_absolute() {
                        paths.push((file.into(),index.parse::<u32>().unwrap_or(0)&0xffff));
                    }
                }
            }
        }
    }
    for file in ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"] {
        paths.push((file.into(),0));
    }
    paths
}
