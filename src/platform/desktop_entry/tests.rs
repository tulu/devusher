use super::*;

const ICON: &str = "/home/acme/.local/share/devusher/icon.png";

fn entry(exe: &str) -> Result<String, String> {
    desktop_entry(Path::new(exe), Path::new(ICON))
}

fn exec_line(exe: &str) -> String {
    let text = entry(exe).unwrap();
    text.lines()
        .find(|line| line.starts_with("Exec="))
        .unwrap()
        .to_string()
}

#[test]
fn the_entry_names_the_executable_and_the_icon() {
    assert_eq!(
        entry("/home/acme/bin/devusher").unwrap(),
        "[Desktop Entry]\n\
         # Written by devusher. Delete this line if you edit the file and want to keep your edits.\n\
         Type=Application\n\
         Name=devusher\n\
         Exec=\"/home/acme/bin/devusher\"\n\
         Icon=/home/acme/.local/share/devusher/icon.png\n\
         StartupWMClass=devusher\n\
         NoDisplay=true\n"
    );
}

#[test]
fn a_path_with_spaces_is_one_quoted_argument() {
    assert_eq!(
        exec_line("/home/acme/my tools/devusher"),
        "Exec=\"/home/acme/my tools/devusher\""
    );
}

#[test]
fn quote_backtick_dollar_backslash_and_percent_are_escaped() {
    assert_eq!(
        exec_line("/opt/a\"b/devusher"),
        r#"Exec="/opt/a\\"b/devusher""#
    );
    assert_eq!(
        exec_line("/opt/a`b/devusher"),
        r#"Exec="/opt/a\\`b/devusher""#
    );
    assert_eq!(
        exec_line("/opt/$HOME/devusher"),
        r#"Exec="/opt/\\$HOME/devusher""#
    );
    assert_eq!(
        exec_line("/opt/a\\b/devusher"),
        r#"Exec="/opt/a\\\\b/devusher""#
    );
    assert_eq!(
        exec_line("/opt/100%/devusher"),
        r#"Exec="/opt/100%%/devusher""#
    );
    assert_eq!(
        exec_line("/opt/acme's (tools) & co; ~|<>*?#/devusher"),
        r#"Exec="/opt/acme's (tools) & co; ~|<>*?#/devusher""#
    );
}

#[test]
fn a_backslash_in_the_icon_path_is_escaped() {
    let text = desktop_entry(Path::new("/opt/devusher"), Path::new("/opt/a\\b/icon.png")).unwrap();
    assert!(text.contains("\nIcon=/opt/a\\\\b/icon.png\n"), "{text}");
}

#[test]
fn an_equal_sign_or_a_control_character_is_an_error() {
    assert!(entry("/opt/a=b/devusher").is_err());
    assert!(entry("/opt/a\nb/devusher").is_err());
    assert!(entry("/opt/a\tb/devusher").is_err());
    assert!(desktop_entry(Path::new("/opt/devusher"), Path::new("/opt/a\nb.png")).is_err());
}

#[test]
fn devusher_recognizes_its_own_entry() {
    assert!(is_devusher_entry(&entry("/opt/devusher").unwrap()));
    assert!(is_devusher_entry(&format!(
        "# a comment before the header\r\n[Desktop Entry]\r\n{MARKER}\r\nExec=devusher\r\n"
    )));
}

#[test]
fn an_entry_without_the_marker_right_after_the_header_is_not_devusher_s() {
    let user = "[Desktop Entry]\nType=Application\nName=devusher\nExec=/opt/devusher\n";
    assert!(!is_devusher_entry(user));
    assert!(!is_devusher_entry(&format!("{user}{MARKER}\n")));
    assert!(!is_devusher_entry(&format!("{MARKER}\n{user}")));
    assert!(!is_devusher_entry(""));
}

#[test]
fn a_missing_entry_is_written() {
    assert!(needs_writing(None, &entry("/opt/devusher").unwrap()));
}

#[test]
fn devusher_s_entry_is_rewritten_only_when_it_differs() {
    let old = entry("/opt/old/devusher").unwrap();
    let new = entry("/opt/new/devusher").unwrap();
    assert!(needs_writing(Some(&old), &new));
    assert!(!needs_writing(Some(&new), &new));
}

#[test]
fn an_edited_entry_keeps_its_edits_only_without_the_marker() {
    let wanted = entry("/opt/devusher").unwrap();
    assert!(!needs_writing(Some(&wanted), &wanted));
    let edited = wanted.replace("NoDisplay=true", "NoDisplay=false");
    assert!(needs_writing(Some(&edited), &wanted));
    let kept = edited.replace(&format!("{MARKER}\n"), "");
    assert!(!needs_writing(Some(&kept), &wanted));
}

#[test]
fn an_entry_the_user_installed_is_never_overwritten() {
    let user = "[Desktop Entry]\nType=Application\nName=devusher\nExec=/opt/devusher\n";
    assert!(!needs_writing(Some(user), &entry("/opt/devusher").unwrap()));
    assert!(!needs_writing(Some(""), &entry("/opt/devusher").unwrap()));
}
