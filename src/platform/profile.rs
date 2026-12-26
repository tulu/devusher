//! Where WebView2 keeps its profile (cookies, cache, local storage) on
//! Windows. Without a folder, it creates `<exe name>.WebView2` next to the
//! executable, which may be read-only or shared.
//!
//! Pure, so it is unit tested on every platform.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `<local>\devusher\WebView2`, where `<local>` is `%LOCALAPPDATA%`, or
/// `%USERPROFILE%\AppData\Local` without it, or `temp` (the system temporary
/// directory) without either. A variable that is empty or not an absolute
/// path counts as missing, so the folder never depends on the current
/// directory and is never next to the executable.
pub fn webview_data_directory(
    local_app_data: Option<OsString>,
    user_profile: Option<OsString>,
    temp: &Path,
) -> PathBuf {
    let absolute =
        |value: Option<OsString>| value.map(PathBuf::from).filter(|path| path.is_absolute());
    let local = absolute(local_app_data)
        .or_else(|| absolute(user_profile).map(|home| home.join("AppData").join("Local")))
        .unwrap_or_else(|| temp.to_path_buf());
    local.join("devusher").join("WebView2")
}

#[cfg(test)]
mod tests;
