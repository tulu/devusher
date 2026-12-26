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
