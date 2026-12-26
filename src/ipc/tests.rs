use super::*;
use crate::health::Target;
use std::time::Duration;

fn tcp(host: &str, port: u16) -> Check {
    Check::Tcp(Target::new(host, port))
}

fn service(name: &str, url: Option<&str>) -> Service {
    Service {
        name: name.to_string(),
        group: None,
        url: url.map(str::to_string),
        tcp: None,
        health: Some(tcp("localhost", 1)),
    }
}

/// More services than any tab list below names: only the `select:<i>` reason
/// depends on it, never the action.
const SERVICES: usize = 6;

/// What `decide` does, without the reason it gives for ignoring a message.
fn action(text: &str, source: Source, active: Option<usize>, tabs: &[usize]) -> Option<Action> {
    decide(text, source, active, tabs, SERVICES).ok()
}

#[test]
fn parses_every_accepted_message() {
    assert_eq!(parse_message("ready"), Some(Message::Ready));
    assert_eq!(parse_message("select:0"), Some(Message::Select(0)));
    assert_eq!(parse_message("select:12"), Some(Message::Select(12)));
    assert_eq!(parse_message("tab:1"), Some(Message::Tab(1)));
    assert_eq!(parse_message("tab:9"), Some(Message::Tab(9)));
    assert_eq!(parse_message("reload"), Some(Message::Reload));
    assert_eq!(parse_message("devtools"), Some(Message::DevTools));
}

#[test]
fn ignores_everything_else() {
    for text in [
        "",
        " ",
        "Ready",
        "ready ",
        " ready",
        "ready\n",
        "reload:1",
        "devtools:",
        "select",
        "select:",
        "select:-1",
        "select:+1",
        "select: 1",
        "select:1 ",
        "select:01",
        "select:1.0",
        "select:1e3",
        "select:٣",
        "select:9999999",
        "select:99999999999999999999999999",
        "tab:",
        "tab:0",
        "tab:10",
        "tab:a",
        "tab: 1",
        "tab:1\0",
        "tab:١",
        "open:http://example.com",
        "eval:alert(1)",
    ] {
        assert_eq!(parse_message(text), None, "{text:?}");
    }
}

#[test]
fn ignores_messages_longer_than_the_limit() {
    let ok = format!("select:{}", "1".repeat(MAX_MESSAGE_BYTES - "select:".len()));
    // Too many digits for an index, but still within the byte limit: ignored by the grammar.
    assert_eq!(parse_message(&ok), None);
    let long = format!("select:{}", "1".repeat(MAX_MESSAGE_BYTES));
    assert_eq!(parse_message(&long), None);
    let padded = format!("ready{}", " ".repeat(MAX_MESSAGE_BYTES));
    assert_eq!(parse_message(&padded), None);
}

#[test]
fn tab_services_skips_services_without_a_url() {
    let services = vec![
        service("A", Some("http://localhost:1")),
        service("B", None),
        service("C", Some("http://localhost:3")),
    ];
    assert_eq!(tab_services(&services), vec![0, 2]);
}

fn grouped(name: &str, group: Option<&str>, url: Option<&str>) -> Service {
    Service {
        group: group.map(str::to_string),
        ..service(name, url)
    }
}

/// Config order: Web(Apps) Db(Data, no tab) Mail(-) Api(Apps) Admin(Data)
/// Worker(Apps, no tab). Sidebar order: Apps [Web Api Worker], Data [Db
/// Admin], Ungrouped [Mail].
fn grouped_services() -> Vec<Service> {
    vec![
        grouped("Web", Some("Apps"), Some("http://localhost:1")),
        grouped("Db", Some("Data"), None),
        grouped("Mail", None, Some("http://localhost:3")),
        grouped("Api", Some("Apps"), Some("http://localhost:4")),
        grouped("Admin", Some("Data"), Some("http://localhost:5")),
        grouped("Worker", Some("Apps"), None),
    ]
}

#[test]
fn tab_services_follow_the_sidebar_order() {
    assert_eq!(tab_services(&grouped_services()), vec![0, 3, 4, 2]);
}

#[test]
fn tab_services_keep_config_order_without_groups() {
    let mut services = grouped_services();
    for service in &mut services {
        service.group = None;
    }
    assert_eq!(tab_services(&services), vec![0, 2, 3, 4]);
}

#[test]
fn the_tabs_menu_lists_the_first_nine_tabs_in_sidebar_order() {
    assert_eq!(
        tab_names(&grouped_services()),
        ["Web", "Api", "Admin", "Mail"]
    );
    let many: Vec<Service> = (0..12)
        .map(|i| {
            let group = if i == 0 || i >= 6 { "Early" } else { "Late" };
            grouped(&format!("S{i}"), Some(group), Some("http://localhost:1"))
        })
        .collect();
    assert_eq!(
        tab_names(&many),
        ["S0", "S6", "S7", "S8", "S9", "S10", "S11", "S1", "S2"]
    );
}

#[test]
fn tab_k_and_select_use_the_sidebar_order_and_config_indices() {
    let tabs = tab_services(&grouped_services());
    let expected = [(1, 0), (2, 3), (3, 4), (4, 2)];
    for (k, index) in expected {
        for source in [Source::Menu, Source::Sidebar, Source::Toolbar] {
            assert_eq!(
                action(&format!("tab:{k}"), source, None, &tabs),
                Some(Action::SelectService(index)),
                "tab:{k} from {source:?}"
            );
        }
    }
    assert_eq!(action("tab:5", Source::Menu, Some(0), &tabs), None);
    // `select:<i>` still names a config index, whatever its position.
    for index in [0, 2, 3, 4] {
        assert_eq!(
            action(&format!("select:{index}"), Source::Sidebar, None, &tabs),
            Some(Action::SelectService(index))
        );
    }
    for index in [1, 5, 6] {
        assert_eq!(
            action(&format!("select:{index}"), Source::Sidebar, None, &tabs),
            None
        );
    }
}

#[test]
fn ready_and_select_only_come_from_the_sidebar() {
    let tabs = [0, 2];
    assert_eq!(
        action("ready", Source::Sidebar, None, &tabs),
        Some(Action::SendState)
    );
    assert_eq!(action("ready", Source::Tab(0), Some(0), &tabs), None);
    assert_eq!(
        action("select:2", Source::Sidebar, Some(0), &tabs),
        Some(Action::SelectService(2))
    );
    assert_eq!(action("select:2", Source::Tab(0), Some(0), &tabs), None);
}

#[test]
fn select_needs_an_existing_service_with_a_tab() {
    let tabs = [0, 2];
    assert_eq!(action("select:1", Source::Sidebar, Some(0), &tabs), None);
    assert_eq!(action("select:3", Source::Sidebar, Some(0), &tabs), None);
    assert_eq!(action("select:999", Source::Sidebar, Some(0), &tabs), None);
}

#[test]
fn tab_k_selects_the_kth_service_that_has_a_tab() {
    let tabs = [0, 2, 5];
    assert_eq!(
        action("tab:1", Source::Sidebar, None, &tabs),
        Some(Action::SelectService(0))
    );
    assert_eq!(
        action("tab:2", Source::Menu, Some(0), &tabs),
        Some(Action::SelectService(2))
    );
    assert_eq!(
        action("tab:3", Source::Sidebar, Some(0), &tabs),
        Some(Action::SelectService(5))
    );
    assert_eq!(action("tab:4", Source::Sidebar, Some(0), &tabs), None);
    assert_eq!(action("tab:9", Source::Menu, Some(0), &tabs), None);
}

#[test]
fn tab_k_with_no_tabs_is_ignored() {
    assert_eq!(action("tab:1", Source::Sidebar, None, &[]), None);
}

#[test]
fn a_hidden_tab_cannot_steer_the_ui() {
    let tabs = [0, 1];
    assert_eq!(action("tab:2", Source::Tab(0), Some(1), &tabs), None);
    assert_eq!(action("reload", Source::Tab(0), Some(1), &tabs), None);
    assert_eq!(action("devtools", Source::Tab(0), Some(1), &tabs), None);
    assert_eq!(action("reload", Source::Tab(0), None, &tabs), None);
}

#[test]
fn a_tab_can_only_send_nav_even_while_active() {
    let tabs = [0, 1];
    for text in [
        "tab:1", "tab:2", "reload", "back", "forward", "devtools", "ready", "select:0", "select:1",
    ] {
        for active in [Some(0), Some(1), None] {
            assert_eq!(
                action(text, Source::Tab(0), active, &tabs),
                None,
                "{text:?} with active {active:?}"
            );
        }
    }
}

#[test]
fn reload_and_devtools_need_an_active_tab() {
    let tabs = [0];
    assert_eq!(
        action("reload", Source::Menu, Some(0), &tabs),
        Some(Action::ReloadActive)
    );
    assert_eq!(
        action("devtools", Source::Sidebar, Some(0), &tabs),
        Some(Action::DevToolsActive)
    );
    assert_eq!(action("reload", Source::Sidebar, None, &tabs), None);
    assert_eq!(action("devtools", Source::Sidebar, None, &tabs), None);
}

#[test]
fn decide_ignores_garbage() {
    let tabs = [0];
    assert_eq!(action("select:999", Source::Sidebar, Some(0), &tabs), None);
    assert_eq!(action("rm -rf /", Source::Sidebar, Some(0), &tabs), None);
}

/// The modifier labels of macOS and Windows, as plain data: the tests never
/// depend on the platform they run on.
const CMD_HINT: &str = "\u{2318}";
const CMD_TEXT: &str = "Cmd+";
const CTRL: &str = "Ctrl+";

fn sidebar(services: &[Service]) -> serde_json::Value {
    serde_json::from_str(&sidebar_json(services, CMD_HINT)).unwrap()
}

#[test]
fn sidebar_json_has_shortcuts_only_for_rows_with_a_tab() {
    let mut services = vec![
        service("API", Some("http://localhost:1")),
        service("Mongo", None),
        service("Mail", Some("http://localhost:3")),
    ];
    services[1].health = None;
    assert_eq!(
        sidebar(&services),
        serde_json::json!({
            "services": [
                {"name": "API", "hasTab": true, "checked": true, "shortcut": 1},
                {"name": "Mongo", "hasTab": false, "checked": false, "shortcut": null},
                {"name": "Mail", "hasTab": true, "checked": true, "shortcut": 2},
            ],
            "sections": [{"name": null, "services": [0, 1, 2]}],
            "modifier": "\u{2318}",
        })
    );
}

#[test]
fn sidebar_json_numbers_shortcuts_in_sidebar_order() {
    assert_eq!(
        sidebar(&grouped_services()),
        serde_json::json!({
            "services": [
                {"name": "Web", "hasTab": true, "checked": true, "shortcut": 1},
                {"name": "Db", "hasTab": false, "checked": true, "shortcut": null},
                {"name": "Mail", "hasTab": true, "checked": true, "shortcut": 4},
                {"name": "Api", "hasTab": true, "checked": true, "shortcut": 2},
                {"name": "Admin", "hasTab": true, "checked": true, "shortcut": 3},
                {"name": "Worker", "hasTab": false, "checked": true, "shortcut": null},
            ],
            "sections": [
                {"name": "Apps", "services": [0, 3, 5]},
                {"name": "Data", "services": [1, 4]},
                {"name": null, "services": [2]},
            ],
            "modifier": "\u{2318}",
        })
    );
}

#[test]
fn sidebar_json_carries_the_modifier_label_as_given() {
    let services = vec![service("API", Some("http://localhost:1"))];
    for modifier in [CMD_HINT, CTRL] {
        let parsed: serde_json::Value =
            serde_json::from_str(&sidebar_json(&services, modifier)).unwrap();
        assert_eq!(parsed["modifier"], modifier);
        assert_eq!(parsed["services"][0]["shortcut"], 1);
    }
}

#[test]
fn sidebar_json_has_no_shortcut_past_nine() {
    let services: Vec<Service> = (0..11)
        .map(|i| service(&format!("S{i}"), Some("http://localhost:1")))
        .collect();
    let parsed = sidebar(&services);
    assert_eq!(parsed["services"][8]["shortcut"], 9);
    assert_eq!(parsed["services"][9]["shortcut"], serde_json::Value::Null);
    assert_eq!(parsed["services"][10]["shortcut"], serde_json::Value::Null);
}

#[test]
fn sidebar_json_stops_shortcuts_at_the_ninth_service_in_sidebar_order() {
    // Config order: B0 A1 B2 A3 ... A11. Sidebar order: B0 B2 ... B10, A1 ... A11.
    let services: Vec<Service> = (0..12)
        .map(|i| {
            let group = if i % 2 == 0 { "B" } else { "A" };
            grouped(
                &format!("{group}{i}"),
                Some(group),
                Some("http://localhost:1"),
            )
        })
        .collect();
    let parsed = sidebar(&services);
    let shortcut = |i: usize| parsed["services"][i]["shortcut"].as_u64();
    for (k, i) in [0, 2, 4, 6, 8, 10, 1, 3, 5].into_iter().enumerate() {
        assert_eq!(shortcut(i), Some(k as u64 + 1), "service {i}");
    }
    for i in [7, 9, 11] {
        assert_eq!(shortcut(i), None, "service {i}");
    }
}

#[test]
fn sidebar_json_never_contains_urls() {
    let services = vec![grouped(
        "API",
        Some("Apps"),
        Some("http://localhost:4242/secret"),
    )];
    let json = sidebar_json(&services, CTRL);
    assert!(!json.contains("4242"));
    assert!(!json.contains("secret"));
}

#[test]
fn sidebar_json_cannot_close_the_script_tag() {
    let hostile = "</script><script>alert(1)</script><!--";
    let services = vec![grouped(hostile, Some(hostile), None)];
    let json = sidebar_json(&services, CMD_HINT);
    assert!(!json.contains("</"), "{json}");
    assert!(!json.contains("<!--"), "{json}");
    // Still the same data once a JS engine unescapes it (`<\/` is `</` in a JS string).
    let parsed: serde_json::Value =
        serde_json::from_str(&json.replace("<\\/", "</").replace("<\\!--", "<!--")).unwrap();
    assert_eq!(parsed["services"][0]["name"], hostile);
    assert_eq!(parsed["sections"][0]["name"], hostile);
}

#[test]
fn render_replaces_the_placeholder_once() {
    let services = vec![grouped("__SIDEBAR__", Some("__SIDEBAR__"), None)];
    let html = render_sidebar_html(
        "<script>const s = __SIDEBAR__;</script>",
        &services,
        CMD_HINT,
    );
    assert!(html.starts_with("<script>const s = {\"services\":[{"));
    // A name equal to the placeholder is data, not a second substitution.
    assert_eq!(html.matches("__SIDEBAR__").count(), 2);
}

#[test]
fn the_sidebar_template_has_the_placeholder_once() {
    let template = include_str!("../sidebar.html");
    assert_eq!(template.matches(SIDEBAR_PLACEHOLDER).count(), 1);
    assert!(!template.contains("innerHTML"));
}

#[test]
fn render_toolbar_fills_the_placeholder_once_with_the_label() {
    let html = render_toolbar_html("<script>var d = __TOOLBAR__; // __TOOLBAR__</script>", CTRL);
    assert_eq!(
        html,
        "<script>var d = {\"modifier\":\"Ctrl+\"}; // __TOOLBAR__</script>"
    );
}

#[test]
fn toolbar_data_cannot_close_the_script_tag() {
    let hostile = "</script><script>alert(1)</script><!--";
    let html = render_toolbar_html("__TOOLBAR__", hostile);
    assert!(!html.contains("</"), "{html}");
    assert!(!html.contains("<!--"), "{html}");
    let parsed: serde_json::Value =
        serde_json::from_str(&html.replace("<\\/", "</").replace("<\\!--", "<!--")).unwrap();
    assert_eq!(parsed["modifier"], hostile);
}

#[test]
fn the_toolbar_template_has_the_placeholder_once() {
    let template = include_str!("../toolbar.html");
    assert_eq!(template.matches(TOOLBAR_PLACEHOLDER).count(), 1);
    assert!(!template.contains("innerHTML"));
}

#[test]
fn the_placeholder_template_has_the_placeholder_once() {
    let template = include_str!("../placeholder.html");
    assert_eq!(template.matches(DATA_PLACEHOLDER).count(), 1);
    assert!(!template.contains("innerHTML"));
}

#[test]
fn no_template_names_a_platform_modifier() {
    for template in [
        include_str!("../sidebar.html"),
        include_str!("../toolbar.html"),
        include_str!("../placeholder.html"),
    ] {
        for text in ["Cmd", "Ctrl", "\u{2318}", "\\u2318", "&#x2318;"] {
            assert!(!template.contains(text), "a template contains {text:?}");
        }
    }
}

#[test]
fn nav_comes_from_any_tab_and_names_the_sender() {
    let tabs = [0, 1];
    assert_eq!(parse_message("nav"), Some(Message::Nav));
    assert_eq!(parse_message("nav:http://x"), None);
    assert_eq!(
        action("nav", Source::Tab(1), Some(1), &tabs),
        Some(Action::PageLoaded(1))
    );
    // A hidden tab may report that it loaded (no data, no UI change).
    assert_eq!(
        action("nav", Source::Tab(0), Some(1), &tabs),
        Some(Action::PageLoaded(0))
    );
    assert_eq!(
        action("nav", Source::Tab(0), None, &tabs),
        Some(Action::PageLoaded(0))
    );
    assert_eq!(action("nav", Source::Sidebar, Some(1), &tabs), None);
    assert_eq!(action("nav", Source::Toolbar, Some(1), &tabs), None);
    assert_eq!(action("nav", Source::Menu, Some(1), &tabs), None);
}

#[test]
fn parses_back_and_forward() {
    assert_eq!(parse_message("back"), Some(Message::Back));
    assert_eq!(parse_message("forward"), Some(Message::Forward));
    assert_eq!(parse_message("back "), None);
    assert_eq!(parse_message("Back"), None);
    assert_eq!(parse_message("forward:1"), None);
}

#[test]
fn back_and_forward_come_from_the_toolbar_the_sidebar_and_the_menu() {
    let tabs = [0, 1];
    for source in [Source::Toolbar, Source::Sidebar, Source::Menu] {
        assert_eq!(
            action("back", source, Some(1), &tabs),
            Some(Action::BackActive),
            "{source:?}"
        );
        assert_eq!(
            action("forward", source, Some(1), &tabs),
            Some(Action::ForwardActive),
            "{source:?}"
        );
    }
}

#[test]
fn a_tab_cannot_go_back_or_forward() {
    let tabs = [0, 1];
    for active in [Some(0), Some(1)] {
        assert_eq!(action("back", Source::Tab(0), active, &tabs), None);
        assert_eq!(action("forward", Source::Tab(0), active, &tabs), None);
    }
}

#[test]
fn back_and_forward_need_an_active_tab() {
    for source in [Source::Toolbar, Source::Sidebar] {
        assert_eq!(action("back", source, None, &[]), None);
        assert_eq!(action("forward", source, None, &[]), None);
    }
    assert_eq!(action("back", Source::Tab(0), None, &[0]), None);
}

#[test]
fn decodes_a_json_string_payload() {
    assert_eq!(
        decode_url_payload(r#""http://localhost:3000/a?b=1#c""#),
        Some("http://localhost:3000/a?b=1#c".to_string())
    );
    assert_eq!(
        decode_url_payload(r#""http:\/\/localhost\u003a3000\/""#),
        Some("http://localhost:3000/".to_string())
    );
    assert_eq!(
        decode_url_payload(r#""https://example.com/""#),
        Some("https://example.com/".to_string())
    );
}

#[test]
fn ignores_answers_that_are_not_http() {
    for payload in [
        r#""""#,
        r#""about:blank""#,
        r#""data:text/html,hi""#,
        r#""file:///etc/passwd""#,
        r#""javascript:alert(1)""#,
        r#""httpx://x/""#,
        r#""http:/x""#,
    ] {
        assert_eq!(decode_url_payload(payload), None, "{payload}");
    }
}

#[test]
fn only_http_and_https_addresses_count_as_loaded() {
    for url in [
        "http://localhost:3000/",
        "https://example.com",
        "HTTP://LOCALHOST/",
        "Https://x",
        "http://",
    ] {
        assert!(is_http_url(url), "{url:?}");
    }
    for url in [
        "",
        "about:blank",
        "about:srcdoc",
        "data:text/html,x",
        "blob:http://x/1",
        "file:///tmp/x",
        "javascript:alert(1)",
        "ftp://x",
        "http:",
        "http:/x",
        "https:x",
        " http://x",
        "httpx://x",
        "ws://x",
        "ü",
    ] {
        assert!(!is_http_url(url), "{url:?}");
    }
}

#[test]
fn ignores_non_string_json_payloads() {
    for payload in [
        "null",
        "42",
        "true",
        "[]",
        "{}",
        r#"["http://x"]"#,
        r#"{"href":"http://x"}"#,
    ] {
        assert_eq!(decode_url_payload(payload), None, "{payload}");
    }
}

#[test]
fn ignores_garbage_payloads() {
    for payload in [
        "",
        " ",
        "http://localhost:3000",
        r#""unterminated"#,
        r#""a" "b""#,
        r#""bad \x escape""#,
    ] {
        assert_eq!(decode_url_payload(payload), None, "{payload:?}");
    }
}

#[test]
fn drops_addresses_over_the_length_cap() {
    let at_cap = format!("http://x/{}", "a".repeat(MAX_URL_BYTES - "http://x/".len()));
    assert_eq!(at_cap.len(), MAX_URL_BYTES);
    let encoded = serde_json::to_string(&at_cap).unwrap();
    assert_eq!(decode_url_payload(&encoded), Some(at_cap.clone()));

    let over_cap = format!("{at_cap}a");
    let encoded = serde_json::to_string(&over_cap).unwrap();
    assert_eq!(decode_url_payload(&encoded), None);

    let huge = serde_json::to_string(&"a".repeat(MAX_URL_BYTES * 10)).unwrap();
    assert_eq!(decode_url_payload(&huge), None);
}

#[test]
fn the_length_cap_counts_decoded_bytes_not_escapes() {
    // ~2048 escaped characters are 12 KB of JSON but a 2048-byte address.
    let path_bytes = MAX_URL_BYTES - "http://x/".len();
    let escaped = format!("\"http://x/{}\"", "\\u0061".repeat(path_bytes));
    assert_eq!(
        decode_url_payload(&escaped),
        Some(format!("http://x/{}", "a".repeat(path_bytes)))
    );
}

#[test]
fn the_toolbar_can_say_ready_reload_and_open_devtools_but_not_select() {
    let tabs = [0, 1];
    assert_eq!(
        action("ready", Source::Toolbar, Some(0), &tabs),
        Some(Action::SendState)
    );
    assert_eq!(
        action("reload", Source::Toolbar, Some(0), &tabs),
        Some(Action::ReloadActive)
    );
    assert_eq!(
        action("devtools", Source::Toolbar, Some(0), &tabs),
        Some(Action::DevToolsActive)
    );
    assert_eq!(
        action("tab:2", Source::Toolbar, Some(0), &tabs),
        Some(Action::SelectService(1))
    );
    assert_eq!(action("select:1", Source::Toolbar, Some(0), &tabs), None);
}

#[test]
fn the_menu_sends_shortcuts_but_not_page_messages() {
    let tabs = [0, 2];
    let menu = |text| action(text, Source::Menu, Some(0), &tabs);
    assert_eq!(menu("tab:2"), Some(Action::SelectService(2)));
    assert_eq!(menu("tab:3"), None);
    assert_eq!(menu("reload"), Some(Action::ReloadActive));
    assert_eq!(menu("back"), Some(Action::BackActive));
    assert_eq!(menu("forward"), Some(Action::ForwardActive));
    assert_eq!(menu("devtools"), Some(Action::DevToolsActive));
    assert_eq!(menu("ready"), None);
    assert_eq!(menu("select:0"), None);
    assert_eq!(menu("nav"), None);
    // Predefined items (Copy, Quit, ...) have numeric ids: ignored.
    assert_eq!(menu("7"), None);
    assert_eq!(
        action("tab:1", Source::Menu, None, &tabs),
        Some(Action::SelectService(0))
    );
    assert_eq!(action("reload", Source::Menu, None, &tabs), None);
}

#[test]
fn set_url_script_escapes_the_page_provided_url() {
    assert_eq!(
        set_url_script("http://localhost:3000/a?b=1", true),
        r#"window.setUrl("http://localhost:3000/a?b=1", true)"#
    );
    assert_eq!(set_url_script("", false), r#"window.setUrl("", false)"#);
    let hostile = "http://x/\");alert(1);//\n\\";
    for loaded in [true, false] {
        let script = set_url_script(hostile, loaded);
        let literal = script
            .strip_prefix("window.setUrl(")
            .and_then(|rest| rest.strip_suffix(&format!(", {loaded})")))
            .unwrap();
        assert_eq!(serde_json::from_str::<String>(literal).unwrap(), hostile);
        assert!(!script.contains('\n'));
    }
}

#[test]
fn set_url_script_marks_the_configured_address_as_not_loaded() {
    assert_eq!(
        set_url_script("http://127.0.0.1:8106/", false),
        r#"window.setUrl("http://127.0.0.1:8106/", false)"#
    );
}

#[test]
fn placeholder_reason_names_the_tcp_target() {
    assert_eq!(
        placeholder_reason(Some(&tcp("127.0.0.1", 8106))),
        "Nothing is listening on 127.0.0.1:8106"
    );
    assert_eq!(
        placeholder_reason(Some(&tcp("::1", 3000))),
        "Nothing is listening on [::1]:3000"
    );
    assert_eq!(placeholder_reason(None), "The service is not answering");
}

#[test]
fn placeholder_reason_per_kind_of_check() {
    let http = Check::Http {
        target: Target::new("127.0.0.1", 8113),
        path: "/health".into(),
        timeout: Duration::from_secs(2),
    };
    assert_eq!(
        placeholder_reason(Some(&http)),
        "Nothing is answering on 127.0.0.1:8113"
    );
    let http_v6 = Check::Http {
        target: Target::new("::1", 3000),
        path: "/".into(),
        timeout: Duration::from_secs(2),
    };
    assert_eq!(
        placeholder_reason(Some(&http_v6)),
        "Nothing is answering on [::1]:3000"
    );
    let docker = Check::Docker {
        container: "devusher-demo".into(),
    };
    assert_eq!(
        placeholder_reason(Some(&docker)),
        "Docker container devusher-demo is not running"
    );
}

#[test]
fn placeholder_html_carries_name_url_and_reason() {
    let mut s = service("Never started", Some("http://127.0.0.1:8106/"));
    s.health = Some(tcp("127.0.0.1", 8106));
    let html = render_placeholder_html("<script>var data = __DATA__;</script>", &s, CTRL);
    let json = html
        .strip_prefix("<script>var data = ")
        .and_then(|rest| rest.strip_suffix(";</script>"))
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({
            "name": "Never started",
            "url": "http://127.0.0.1:8106/",
            "reason": "Nothing is listening on 127.0.0.1:8106",
            "modifier": "Ctrl+",
        })
    );
}

#[test]
fn placeholder_html_cannot_close_the_script_tag() {
    let s = service(
        "</script><script>alert(1)</script><!--",
        Some("http://localhost:1/</script><!--"),
    );
    let html = render_placeholder_html("__DATA__", &s, CMD_TEXT);
    assert!(!html.contains("</"), "{html}");
    assert!(!html.contains("<!--"), "{html}");
    let parsed: serde_json::Value =
        serde_json::from_str(&html.replace("<\\/", "</").replace("<\\!--", "<!--")).unwrap();
    assert_eq!(parsed["name"], "</script><script>alert(1)</script><!--");
    assert_eq!(parsed["url"], "http://localhost:1/</script><!--");
}

#[test]
fn placeholder_html_replaces_the_placeholder_once() {
    let s = service("__DATA__", Some("http://localhost:1/__DATA__"));
    let html = render_placeholder_html("a __DATA__ b", &s, CMD_TEXT);
    assert!(html.starts_with("a {"));
    assert_eq!(html.matches("__DATA__").count(), 2);
}

#[test]
fn host_to_sidebar_scripts() {
    assert_eq!(
        set_status_script(&[Status::Up, Status::Down, Status::Unknown]),
        r#"window.setStatus(["up","down","unknown"])"#
    );
    assert_eq!(set_status_script(&[]), "window.setStatus([])");
    assert_eq!(set_active_script(Some(3)), "window.setActive(3)");
    assert_eq!(set_active_script(None), "window.setActive(-1)");
}

/// Config indices 0 and 2 have a tab, 1 does not; there are 3 services.
fn why(text: &str, source: Source, active: Option<usize>) -> Result<Action, Ignored> {
    decide(text, source, active, &[0, 2], 3)
}

#[test]
fn malformed_messages_say_so() {
    for text in [
        "",
        "Ready",
        "ready\n",
        "select:01",
        "tab:0",
        "eval:alert(1)",
        "7",
    ] {
        for source in [
            Source::Sidebar,
            Source::Toolbar,
            Source::Menu,
            Source::Tab(0),
        ] {
            assert_eq!(
                why(text, source, Some(0)),
                Err(Ignored::Malformed),
                "{text:?} from {source:?}"
            );
        }
    }
}

#[test]
fn messages_over_the_byte_limit_are_too_long() {
    let at_limit = "a".repeat(MAX_MESSAGE_BYTES);
    assert_eq!(
        why(&at_limit, Source::Sidebar, None),
        Err(Ignored::Malformed)
    );
    let over = "a".repeat(MAX_MESSAGE_BYTES + 1);
    assert_eq!(why(&over, Source::Sidebar, None), Err(Ignored::TooLong));
    let padded = format!("ready{}", " ".repeat(MAX_MESSAGE_BYTES));
    assert_eq!(why(&padded, Source::Tab(0), None), Err(Ignored::TooLong));
    assert_eq!(
        MAX_MESSAGE_BYTES, 64,
        "Ignored::TooLong's reason names the limit"
    );
}

#[test]
fn select_past_the_last_service_is_out_of_range() {
    for text in ["select:3", "select:4", "select:999999"] {
        assert_eq!(
            why(text, Source::Sidebar, Some(0)),
            Err(Ignored::SelectOutOfRange),
            "{text}"
        );
    }
}

#[test]
fn select_of_a_service_without_a_tab_says_so() {
    assert_eq!(
        why("select:1", Source::Sidebar, Some(0)),
        Err(Ignored::SelectWithoutTab)
    );
    assert_eq!(
        why("select:2", Source::Sidebar, Some(0)),
        Ok(Action::SelectService(2))
    );
}

#[test]
fn tab_k_past_the_last_tab_is_out_of_range() {
    for source in [Source::Sidebar, Source::Toolbar, Source::Menu] {
        assert_eq!(
            why("tab:2", source, None),
            Ok(Action::SelectService(2)),
            "{source:?}"
        );
        for text in ["tab:3", "tab:9"] {
            assert_eq!(
                why(text, source, None),
                Err(Ignored::TabOutOfRange),
                "{text} from {source:?}"
            );
        }
    }
    assert_eq!(
        decide("tab:1", Source::Menu, None, &[], 0),
        Err(Ignored::TabOutOfRange)
    );
}

#[test]
fn a_tab_sending_anything_but_nav_says_so() {
    for text in [
        "ready", "select:0", "select:1", "select:9", "tab:1", "tab:9", "reload", "devtools",
        "back", "forward",
    ] {
        for active in [Some(0), Some(2), None] {
            assert_eq!(
                why(text, Source::Tab(0), active),
                Err(Ignored::TabNotNav),
                "{text:?} with active {active:?}"
            );
        }
    }
    assert_eq!(why("nav", Source::Tab(2), None), Ok(Action::PageLoaded(2)));
}

#[test]
fn valid_messages_from_the_wrong_sender_say_so() {
    for (text, source) in [
        ("ready", Source::Menu),
        ("select:0", Source::Toolbar),
        ("select:0", Source::Menu),
        ("select:9", Source::Menu),
        ("nav", Source::Sidebar),
        ("nav", Source::Toolbar),
        ("nav", Source::Menu),
    ] {
        assert_eq!(
            why(text, source, Some(0)),
            Err(Ignored::WrongSender),
            "{text:?} from {source:?}"
        );
    }
}

#[test]
fn active_tab_commands_without_one_say_so() {
    for text in ["reload", "devtools", "back", "forward"] {
        for source in [Source::Sidebar, Source::Toolbar, Source::Menu] {
            assert_eq!(
                why(text, source, None),
                Err(Ignored::NoActiveTab),
                "{text:?} from {source:?}"
            );
            assert!(
                why(text, source, Some(0)).is_ok(),
                "{text:?} from {source:?}"
            );
        }
    }
}

#[test]
fn every_reason_is_one_short_line() {
    for ignored in [
        Ignored::TooLong,
        Ignored::Malformed,
        Ignored::TabNotNav,
        Ignored::WrongSender,
        Ignored::SelectOutOfRange,
        Ignored::SelectWithoutTab,
        Ignored::TabOutOfRange,
        Ignored::NoActiveTab,
    ] {
        let reason = ignored.reason();
        assert!(
            !reason.is_empty() && reason.len() < 40,
            "{ignored:?}: {reason}"
        );
        assert!(!reason.contains('\n'), "{ignored:?}");
    }
}

#[test]
fn the_service_count_never_changes_the_action() {
    let tabs = [0, 2];
    for text in [
        "select:0", "select:1", "select:2", "select:3", "tab:1", "tab:3",
    ] {
        let reference = decide(text, Source::Sidebar, Some(0), &tabs, 3).ok();
        for count in [0, 1, 3, 100] {
            assert_eq!(
                decide(text, Source::Sidebar, Some(0), &tabs, count).ok(),
                reference,
                "{text} with {count} services"
            );
        }
    }
}
