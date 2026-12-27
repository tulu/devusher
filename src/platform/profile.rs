//! Where the web engine keeps its profile (cookies, cache, local storage).
//!
//! - Windows: without a folder, WebView2 creates `<exe name>.WebView2` next
//!   to the executable, which may be read-only or shared.
//! - Linux: one devusher folder under the XDG data directory, shared by the
//!   web context of every webview. The desktop entry and its icon go under
//!   the same data directory.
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

/// `$XDG_DATA_HOME`, or `$HOME/.local/share` without it (the XDG Base
/// Directory default). A variable that is empty or not an absolute path
/// counts as missing: the XDG Base Directory specification says to ignore
/// relative paths.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn data_home(xdg_data_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    absolute(xdg_data_home).or_else(|| absolute(home).map(|home| home.join(".local").join("share")))
}

/// `<data>/devusher/WebKitGTK`, where `<data>` is the XDG data directory (see
/// `data_home`), or `temp` (the system temporary directory) without it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn webkitgtk_data_directory(
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
    temp: &Path,
) -> PathBuf {
    let data = data_home(xdg_data_home, home).unwrap_or_else(|| temp.to_path_buf());
    data.join("devusher").join("WebKitGTK")
}

/// Where devusher writes its desktop entry and the icon the entry names.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub struct DesktopFiles {
    /// `<data>/applications/devusher.desktop`.
    pub entry: PathBuf,
    /// `<data>/devusher/icon.png`, next to the WebKitGTK folder.
    pub icon: PathBuf,
}

/// The desktop entry and icon paths under the XDG data directory (see
/// `data_home`). `None` without one: an entry in a temporary directory would
/// not be found by the desktop.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn desktop_files(
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<DesktopFiles> {
    let data = data_home(xdg_data_home, home)?;
    Some(DesktopFiles {
        entry: data.join("applications").join("devusher.desktop"),
        icon: data.join("devusher").join("icon.png"),
    })
}

#[cfg(test)]
mod tests;
