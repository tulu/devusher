use super::*;
use crate::config::Config;
use serde_json::{json, Value};

fn services(json: &str) -> Vec<Service> {
    Config::from_json(json).unwrap().services
}

fn sample() -> Vec<Service> {
    services(
        r#"{
          "services": [
            { "name": "Web", "url": "http://localhost:3000" },
            { "name": "Postgres", "tcp": 5432 },
            { "name": "Console", "url": "https://console.example.com" },
            { "name": "Docs", "url": "http://localhost:4000", "tcp": 4001, "check": "none" }
          ]
        }"#,
    )
}

#[test]
fn list_text_aligns_columns_in_config_order() {
    assert_eq!(
        list_text(&sample()),
        "\
Web       http://localhost:3000        tcp   tab
Postgres  tcp 5432                     tcp   no tab
Console   https://console.example.com  none  tab
Docs      http://localhost:4000        none  tab
"
    );
}

#[test]
fn list_text_aligns_by_characters_not_bytes() {
    let text = list_text(&services(
        r#"{"services":[
          {"name":"Café ☕","tcp":1},
          {"name":"Abcdef","tcp":22}
        ]}"#,
    ));
    assert_eq!(
        text,
        "Café ☕  tcp 1   tcp  no tab\nAbcdef  tcp 22  tcp  no tab\n"
    );
}

#[test]
fn text_lines_have_no_trailing_spaces() {
    let services = sample();
    let results: Vec<CheckResult> = services
        .iter()
        .map(|service| CheckResult {
            name: &service.name,
            status: Status::Unknown,
            target: service.health.as_ref(),
        })
        .collect();
    for text in [list_text(&services), check_text(&results)] {
        for line in text.lines() {
            assert_eq!(line, line.trim_end(), "{line:?}");
        }
    }
}

#[test]
fn check_kind_follows_the_app_precedence() {
    let kinds: Vec<&str> = sample().iter().map(check_kind).collect();
    assert_eq!(kinds, ["tcp", "tcp", "none", "none"]);
}

#[test]
fn list_json_shape() {
    let value: Value = serde_json::from_str(&list_json(&sample())).unwrap();
    assert_eq!(
        value,
        json!([
            { "name": "Web", "url": "http://localhost:3000", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Postgres", "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Console", "url": "https://console.example.com", "tcp": null,
              "check": "none", "has_tab": true },
            { "name": "Docs", "url": "http://localhost:4000", "tcp": 4001,
              "check": "none", "has_tab": true }
        ])
    );
}

#[test]
fn list_json_keeps_the_documented_field_order() {
    let text = list_json(&sample()[..1]);
    let positions: Vec<usize> = ["\"name\"", "\"url\"", "\"tcp\"", "\"check\"", "\"has_tab\""]
        .iter()
        .map(|field| text.find(field).unwrap())
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
    assert!(text.ends_with("]\n"));
}

fn check_results(targets: &[Target]) -> Vec<CheckResult<'_>> {
    vec![
        CheckResult {
            name: "Web",
            status: Status::Up,
            target: Some(&targets[0]),
        },
        CheckResult {
            name: "Database",
            status: Status::Down,
            target: Some(&targets[1]),
        },
        CheckResult {
            name: "Console",
            status: Status::Unknown,
            target: None,
        },
    ]
}

#[test]
fn check_text_aligns_columns_and_shows_a_dash_without_target() {
    let targets = [Target::new("localhost", 3000), Target::new("::1", 5432)];
    assert_eq!(
        check_text(&check_results(&targets)),
        "\
up       Web       localhost:3000
down     Database  [::1]:5432
unknown  Console   -
"
    );
}

#[test]
fn check_json_shape_with_null_target() {
    let targets = [Target::new("localhost", 3000), Target::new("::1", 5432)];
    let value: Value = serde_json::from_str(&check_json(&check_results(&targets))).unwrap();
    assert_eq!(
        value,
        json!([
            { "name": "Web", "status": "up", "target": "localhost:3000" },
            { "name": "Database", "status": "down", "target": "[::1]:5432" },
            { "name": "Console", "status": "unknown", "target": null }
        ])
    );
}

#[test]
fn json_escapes_quotes_backslashes_and_keeps_unicode() {
    let name = "Say \"hi\" \\ to Zoë ☕";
    let results = [CheckResult {
        name,
        status: Status::Up,
        target: None,
    }];
    let text = check_json(&results);
    assert!(text.contains(r#""Say \"hi\" \\ to Zoë ☕""#), "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value[0]["name"], name);

    let listed = services(r#"{"services":[{"name":"Tab\t\"quoted\" ✓","tcp":1}]}"#);
    let text = list_json(&listed);
    assert!(text.contains(r#""Tab\t\"quoted\" ✓""#), "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value[0]["name"], "Tab\t\"quoted\" ✓");
}

#[test]
fn empty_inputs() {
    assert_eq!(list_text(&[]), "");
    assert_eq!(check_text(&[]), "");
    assert_eq!(list_json(&[]), "[]\n");
    assert_eq!(check_json(&[]), "[]\n");
}
