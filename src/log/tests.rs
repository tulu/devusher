use super::*;
use crate::text::MAX_SHOWN_CHARS as MAX_LOGGED_CHARS;
use std::path::PathBuf;

fn service(name: &str, group: Option<&str>) -> Service {
    Service {
        name: name.to_string(),
        group: group.map(str::to_string),
        url: Some("http://localhost:1".to_string()),
        tcp: None,
        health: None,
    }
}

#[test]
fn config_loaded_names_the_path_and_counts_services_and_groups() {
    let services = vec![
        service("Web", Some("Apps")),
        service("Db", Some("Data")),
        service("Api", Some("Apps")),
        service("Mail", None),
    ];
    assert_eq!(
        config_loaded(&PathBuf::from("examples/devusher.json"), &services),
        "loaded examples/devusher.json: 4 services, 2 groups"
    );
}

#[test]
fn config_loaded_says_one_service_and_zero_groups() {
    assert_eq!(
        config_loaded(&PathBuf::from("./devusher.json"), &[service("Web", None)]),
        "loaded ./devusher.json: 1 service, 0 groups"
    );
    assert_eq!(
        config_loaded(&PathBuf::from("a.json"), &[service("Web", Some("Apps"))]),
        "loaded a.json: 1 service, 1 group"
    );
}

#[test]
fn health_transition_logs_only_changes() {
    assert_eq!(
        health_transition("Page A", Status::Unknown, Status::Up),
        Some("Page A: unknown -> up".to_string())
    );
    assert_eq!(
        health_transition("Flaky", Status::Up, Status::Down),
        Some("Flaky: up -> down".to_string())
    );
    assert_eq!(
        health_transition("Flaky", Status::Down, Status::Up),
        Some("Flaky: down -> up".to_string())
    );
    let all = [Status::Up, Status::Down, Status::Unknown];
    for status in all {
        assert_eq!(health_transition("X", status, status), None, "{status:?}");
    }
    for old in all {
        for new in all {
            assert_eq!(health_transition("X", old, new).is_some(), old != new);
        }
    }
}

#[test]
fn reach_transition_talks_about_the_tab() {
    assert_eq!(
        reach_transition("Flaky", Status::Up, Status::Down),
        Some("Flaky: tab reachable -> unreachable".to_string())
    );
    assert_eq!(
        reach_transition("Flaky", Status::Down, Status::Up),
        Some("Flaky: tab unreachable -> reachable".to_string())
    );
    assert_eq!(
        reach_transition("Page A", Status::Unknown, Status::Up),
        Some("Page A: tab unknown -> reachable".to_string())
    );
    for status in [Status::Up, Status::Down, Status::Unknown] {
        assert_eq!(reach_transition("X", status, status), None, "{status:?}");
    }
}

#[test]
fn sender_names_the_webview() {
    let services = vec![service("Page A", None), service("Page B", None)];
    assert_eq!(sender(Source::Sidebar, &services), "the sidebar");
    assert_eq!(sender(Source::Toolbar, &services), "the toolbar");
    assert_eq!(sender(Source::Menu, &services), "the menu");
    assert_eq!(sender(Source::Tab(1), &services), "tab \"Page B\"");
    assert_eq!(sender(Source::Tab(9), &services), "tab \"?\"");
}

#[test]
fn ignored_message_has_the_message_the_sender_and_the_reason() {
    assert_eq!(
        ignored_message("tab:1", "tab \"Page A\"", Ignored::TabNotNav),
        "ignored \"tab:1\" from tab \"Page A\": a tab may only send nav"
    );
    assert_eq!(
        ignored_message("select:99", "the sidebar", Ignored::SelectOutOfRange),
        "ignored \"select:99\" from the sidebar: select: no service at that index"
    );
}

#[test]
fn ignored_message_is_one_line_even_for_hostile_text() {
    let line = ignored_message("a\nb\r\u{1b}[2J\u{7}", "the sidebar", Ignored::Malformed);
    assert_eq!(
        line,
        r#"ignored "a\nb\r\u{1b}[2J\u{7}" from the sidebar: malformed: not a known message"#
    );
    assert!(!line.chars().any(char::is_control), "{line:?}");
}

#[test]
fn sanitize_keeps_plain_text() {
    assert_eq!(sanitize("select:12"), "select:12");
    assert_eq!(sanitize("it's ünïcödé ✓"), "it's ünïcödé ✓");
    assert_eq!(sanitize(""), "");
}

#[test]
fn sanitize_escapes_control_characters() {
    assert_eq!(sanitize("a\nb"), r"a\nb");
    assert_eq!(sanitize("\r\t\0"), r"\r\t\0");
    assert_eq!(
        sanitize("\u{1b}[31mred\u{1b}[0m"),
        r"\u{1b}[31mred\u{1b}[0m"
    );
    assert_eq!(sanitize("\u{7f}"), r"\u{7f}");
    // C1 controls, including the one-byte CSI.
    assert_eq!(sanitize("\u{9b}2J"), r"\u{9b}2J");
    for c in (0..0x20u32).chain(0x7f..0xa0).filter_map(char::from_u32) {
        let out = sanitize(&c.to_string());
        assert!(!out.chars().any(char::is_control), "{c:?} -> {out:?}");
    }
}

#[test]
fn sanitize_escapes_invisible_characters_quotes_and_backslashes() {
    // A right-to-left override would make the rest of the line read backwards.
    assert_eq!(sanitize("\u{202e}evil"), r"\u{202e}evil");
    assert_eq!(sanitize("\u{2028}"), r"\u{2028}");
    assert_eq!(sanitize(r#"say "hi" \o/"#), r#"say \"hi\" \\o/"#);
}

#[test]
fn sanitize_keeps_up_to_80_characters() {
    let exact = "a".repeat(MAX_LOGGED_CHARS);
    assert_eq!(sanitize(&exact), exact);
    let long = "b".repeat(MAX_LOGGED_CHARS + 1);
    assert_eq!(
        sanitize(&long),
        format!("{}...", "b".repeat(MAX_LOGGED_CHARS))
    );
    let huge = "c".repeat(10_000);
    assert_eq!(sanitize(&huge).chars().count(), MAX_LOGGED_CHARS + 3);
    // Counted in characters, not bytes.
    let wide = "é".repeat(MAX_LOGGED_CHARS + 5);
    assert_eq!(
        sanitize(&wide),
        format!("{}...", "é".repeat(MAX_LOGGED_CHARS))
    );
    assert_eq!(MAX_LOGGED_CHARS, 80);
}

#[test]
fn sanitize_counts_escapes_and_never_splits_one() {
    // 64 newlines are 128 escaped characters: 40 fit.
    let newlines = "\n".repeat(64);
    assert_eq!(sanitize(&newlines), format!("{}...", r"\n".repeat(40)));
    // 78 characters, then an escape that would need 6 more: cut before it.
    let text = format!("{}\u{1b}tail", "x".repeat(78));
    assert_eq!(sanitize(&text), format!("{}...", "x".repeat(78)));
    // 74 + 6 = 80: the escape fits, the rest does not.
    let text = format!("{}\u{1b}tail", "x".repeat(74));
    assert_eq!(sanitize(&text), format!("{}\\u{{1b}}...", "x".repeat(74)));
}
