//! Platform paths and system preferences. Do not initialize a window or a
//! desktop service for count-only, history or scheduled scanning invocations.
#[cfg(windows)]
pub const NAME: &str = "Windows";

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(unix)]
pub fn home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|p|p.is_absolute())
}

#[cfg(unix)]
pub fn command(file: &str) -> Option<std::path::PathBuf> {
    use std::{env, os::unix::fs::PermissionsExt, path::PathBuf};
    let path=env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path).filter(|p|p.is_absolute())
        .chain(["/usr/bin","/usr/local/bin","/opt/homebrew/bin"].map(PathBuf::from))
        .map(|dir|dir.join(file))
        .find(|p|p.metadata().is_ok_and(|m|m.is_file() && m.permissions().mode() & 0o111 != 0))
}
