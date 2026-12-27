use super::*;

/// An absolute directory on every platform (`C:\...` on Windows, `/...` on
/// macOS and Linux).
fn absolute(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

fn data_directory(local: Option<&Path>, profile: Option<&Path>) -> PathBuf {
    webview_data_directory(
        local.map(|path| path.as_os_str().to_owned()),
        profile.map(|path| path.as_os_str().to_owned()),
        &absolute("temp"),
    )
}

#[test]
fn local_app_data_comes_first() {
    let local = absolute("Local");
    assert_eq!(
        data_directory(Some(&local), Some(&absolute("acme"))),
        local.join("devusher").join("WebView2")
    );
}

#[test]
fn without_local_app_data_the_profile_is_used() {
    let profile = absolute("acme");
    let expected = profile
        .join("AppData")
        .join("Local")
        .join("devusher")
        .join("WebView2");
    assert_eq!(data_directory(None, Some(&profile)), expected);
}

#[test]
fn without_either_the_temporary_directory_is_used() {
    let expected = absolute("temp").join("devusher").join("WebView2");
    assert_eq!(data_directory(None, None), expected);
}

#[test]
fn empty_or_relative_values_count_as_missing() {
    let expected = absolute("temp").join("devusher").join("WebView2");
    for value in ["", "Local", "devusher.exe.WebView2"] {
        assert_eq!(
            data_directory(Some(Path::new(value)), Some(Path::new(value))),
            expected,
            "{value:?}"
        );
    }
    let profile = absolute("acme");
    assert!(data_directory(Some(Path::new("")), Some(&profile)).starts_with(&profile));
}

fn webkitgtk_directory(data_home: Option<&Path>, home: Option<&Path>) -> PathBuf {
    webkitgtk_data_directory(
        data_home.map(|path| path.as_os_str().to_owned()),
        home.map(|path| path.as_os_str().to_owned()),
        &absolute("temp"),
    )
}

#[test]
fn xdg_data_home_comes_first() {
    let data_home = absolute("data");
    assert_eq!(
        webkitgtk_directory(Some(&data_home), Some(&absolute("acme"))),
        data_home.join("devusher").join("WebKitGTK")
    );
}

#[test]
fn without_xdg_data_home_the_home_local_share_is_used() {
    let home = absolute("acme");
    let expected = home
        .join(".local")
        .join("share")
        .join("devusher")
        .join("WebKitGTK");
    assert_eq!(webkitgtk_directory(None, Some(&home)), expected);
}

#[test]
fn without_xdg_data_home_or_home_the_temporary_directory_is_used() {
    let expected = absolute("temp").join("devusher").join("WebKitGTK");
    assert_eq!(webkitgtk_directory(None, None), expected);
}

#[test]
fn empty_or_relative_xdg_values_count_as_missing() {
    let expected = absolute("temp").join("devusher").join("WebKitGTK");
    for value in ["", "data", ".local/share"] {
        assert_eq!(
            webkitgtk_directory(Some(Path::new(value)), Some(Path::new(value))),
            expected,
            "{value:?}"
        );
    }
    let home = absolute("acme");
    let expected = home.join(".local").join("share");
    for value in ["", "data"] {
        assert!(
            webkitgtk_directory(Some(Path::new(value)), Some(&home)).starts_with(&expected),
            "{value:?}"
        );
    }
}

fn desktop(data_home: Option<&Path>, home: Option<&Path>) -> Option<DesktopFiles> {
    desktop_files(
        data_home.map(|path| path.as_os_str().to_owned()),
        home.map(|path| path.as_os_str().to_owned()),
    )
}

#[test]
fn the_desktop_files_go_under_xdg_data_home_first() {
    let data_home = absolute("data");
    assert_eq!(
        desktop(Some(&data_home), Some(&absolute("acme"))),
        Some(DesktopFiles {
            entry: data_home.join("applications").join("devusher.desktop"),
            icon: data_home.join("devusher").join("icon.png"),
        })
    );
}

#[test]
fn without_xdg_data_home_the_desktop_files_go_under_home_local_share() {
    let share = absolute("acme").join(".local").join("share");
    assert_eq!(
        desktop(None, Some(&absolute("acme"))),
        Some(DesktopFiles {
            entry: share.join("applications").join("devusher.desktop"),
            icon: share.join("devusher").join("icon.png"),
        })
    );
}

#[test]
fn a_data_home_with_spaces_is_kept_as_is() {
    let data_home = absolute("acme data");
    let files = desktop(Some(&data_home), None).unwrap();
    assert_eq!(
        files.entry,
        data_home.join("applications").join("devusher.desktop")
    );
    assert_eq!(files.icon, data_home.join("devusher").join("icon.png"));
}

#[test]
fn without_xdg_data_home_or_home_there_are_no_desktop_files() {
    assert_eq!(desktop(None, None), None);
    for value in ["", "data", ".local/share"] {
        assert_eq!(
            desktop(Some(Path::new(value)), Some(Path::new(value))),
            None,
            "{value:?}"
        );
    }
    let home = absolute("acme");
    let files = desktop(Some(Path::new("data")), Some(&home)).unwrap();
    assert!(files.entry.starts_with(home.join(".local").join("share")));
}

#[test]
fn the_icon_is_next_to_the_webkitgtk_folder() {
    let home = absolute("acme");
    let files = desktop(None, Some(&home)).unwrap();
    assert_eq!(
        files.icon.parent(),
        webkitgtk_directory(None, Some(&home)).parent()
    );
}

#[test]
fn the_two_profiles_never_share_a_folder() {
    let home = absolute("acme");
    assert_ne!(
        data_directory(Some(&home), Some(&home)),
        webkitgtk_directory(Some(&home), Some(&home))
    );
}
