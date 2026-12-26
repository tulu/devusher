use super::*;

#[test]
fn sanitize_escapes_every_character_that_has_control_characters_finds() {
    let mut hostile: Vec<char> = (0..0x20u32)
        .chain(0x7f..0xa0)
        .filter_map(char::from_u32)
        .collect();
    hostile.extend(('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}'));
    for c in hostile {
        let text = c.to_string();
        assert!(has_control_characters(&text), "{c:?}");
        let out = sanitize(&text);
        assert!(!has_control_characters(&out), "{c:?} -> {out:?}");
        assert!(out.starts_with('\\'), "{c:?} -> {out:?}");
    }
}

#[test]
fn has_control_characters_accepts_ordinary_text() {
    for text in ["Web", "My API (v2)", "ünïcödé ✓", "日本語", "a'b\"c\\d", ""] {
        assert!(!has_control_characters(text), "{text:?}");
    }
}

#[test]
fn sanitize_turns_a_forged_line_into_visible_escapes() {
    let out = sanitize("x\n\u{1b}[2Jdevusher: ok");
    assert_eq!(out, r"x\n\u{1b}[2Jdevusher: ok");
    assert!(!out.contains('\n'));
}

#[test]
fn sanitize_cuts_long_text() {
    assert_eq!(MAX_SHOWN_CHARS, 80);
    let long = "n".repeat(200);
    assert_eq!(sanitize(&long), format!("{}...", "n".repeat(80)));
}

#[test]
fn sanitize_path_never_cuts() {
    let long = format!("{}/devusher.json", "d".repeat(200));
    assert_eq!(sanitize_path(&long), long);
    assert_eq!(sanitize_path(""), "");
    // `sanitize` keeps cutting.
    assert!(sanitize(&long).ends_with("..."));
}

#[test]
fn sanitize_path_escapes_like_sanitize_but_keeps_a_windows_separator() {
    let hostile = "dir\n\u{1b}[2J\u{202e}devusher: ok \"q\" \\ it's";
    // Where `/` is the separator, exactly like `sanitize`.
    assert_eq!(escape_path(hostile, '/'), sanitize(hostile));
    assert_eq!(
        escape_path(hostile, '/'),
        r#"dir\n\u{1b}[2J\u{202e}devusher: ok \"q\" \\ it's"#
    );
    // Where `\` is the separator, the same but for the backslash.
    assert_eq!(
        escape_path(hostile, '\\'),
        r#"dir\n\u{1b}[2J\u{202e}devusher: ok \"q\" \ it's"#
    );
    assert_eq!(sanitize_path(hostile), escape_path(hostile, MAIN_SEPARATOR));
    let long_hostile = format!("{}\n{}\u{1b}", "a".repeat(100), "b".repeat(100));
    let out = sanitize_path(&long_hostile);
    assert!(!has_control_characters(&out), "{out:?}");
    assert_eq!(out.chars().count(), 100 + 2 + 100 + 6);
    assert!(out.ends_with(r"\u{1b}"));
}

#[test]
fn a_backslash_in_a_path_stays_only_where_it_is_the_separator() {
    let path = "C:\\acme\\a\u{7}b\\devusher.json";
    let escaped = r"C:\\acme\\a\u{7}b\\devusher.json";
    let windows = r"C:\acme\a\u{7}b\devusher.json";
    assert_eq!(escape_path(path, '/'), escaped);
    assert_eq!(escape_path(path, '\\'), windows);
    let expected = if MAIN_SEPARATOR == '\\' {
        windows
    } else {
        escaped
    };
    assert_eq!(sanitize_path(path), expected);
    assert!(!has_control_characters(&sanitize_path(path)));
    // Untrusted text escapes every backslash on every platform.
    assert_eq!(sanitize(path), escaped);
    // Accepted: on Windows a separator followed by an escape reads like a
    // separator followed by a name starting with `u{`.
    assert_eq!(
        escape_path("C:\\acme\\u{202e}x", '\\'),
        escape_path("C:\\acme\u{202e}x", '\\')
    );
}
