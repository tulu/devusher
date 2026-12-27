//! Where the web engine keeps its profile (cookies, cache, local storage).
//!
//! - Windows: without a folder, WebView2 creates `<exe name>.WebView2` next
//!   to the executable, which may be read-only or shared.
//! - Linux: one devusher folder under the XDG data directory, shared by the
//!   web context of every webview.
//!
//! Pure, so it is unit tested on every platform.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `value` as a path, `None` when it is missing, empty or not absolute.
fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

/// `<local>\devusher\WebView2`, where `<local>` is `%LOCALAPPDATA%`, or
/// `%USERPROFILE%\AppData\Local` without it, or `temp` (the system temporary
/// directory) without either. A variable that is empty or not an absolute
/// path counts as missing, so the folder never depends on the current
/// directory and is never next to the executable.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn webview_data_directory(
    local_app_data: Option<OsString>,
    user_profile: Option<OsString>,
    temp: &Path,
) -> PathBuf {
    let local = absolute(local_app_data)
        .or_else(|| absolute(user_profile).map(|home| home.join("AppData").join("Local")))
        .unwrap_or_else(|| temp.to_path_buf());
    local.join("devusher").join("WebView2")
}

/// `<data>/devusher/WebKitGTK`, where `<data>` is `$XDG_DATA_HOME`, or
/// `$HOME/.local/share` without it (the XDG Base Directory default), or
/// `temp` (the system temporary directory) without either. A variable that
/// is empty or not an absolute path counts as missing: the XDG Base
/// Directory specification says to ignore relative paths.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn webkitgtk_data_directory(
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
    temp: &Path,
) -> PathBuf {
    let data = absolute(xdg_data_home)
        .or_else(|| absolute(home).map(|home| home.join(".local").join("share")))
        .unwrap_or_else(|| temp.to_path_buf());
    data.join("devusher").join("WebKitGTK")
}

#[cfg(test)]
mod tests;
