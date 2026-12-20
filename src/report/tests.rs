use super::*;
use crate::config::Config;
use crate::health::Target;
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
Web       -  http://localhost:3000        tcp   tab
Postgres  -  tcp 5432                     tcp   no tab
Console   -  https://console.example.com  none  tab
Docs      -  http://localhost:4000        none  tab
"
    );
}

fn grouped() -> Vec<Service> {
    services(
        r#"{
          "services": [
            { "name": "Web", "group": "Apps", "url": "http://localhost:3000" },
            { "name": "Postgres", "group": " Data ", "tcp": 5432 },
            { "name": "Console", "url": "https://console.example.com" },
            { "name": "Api", "group": "Apps", "url": "http://localhost:3001" },
            { "name": "Blank", "group": "  ", "tcp": 1 }
          ]
        }"#,
    )
}

#[test]
fn list_text_shows_the_group_and_keeps_config_order() {
    assert_eq!(
        list_text(&grouped()),
        "\
Web       Apps  http://localhost:3000        tcp   tab
Postgres  Data  tcp 5432                     tcp   no tab
Console   -     https://console.example.com  none  tab
Api       Apps  http://localhost:3001        tcp   tab
Blank     -     tcp 1                        tcp   no tab
"
    );
}

#[test]
fn list_json_has_the_trimmed_group_or_null() {
    let value: Value = serde_json::from_str(&list_json(&grouped())).unwrap();
    let groups: Vec<&Value> = value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| &entry["group"])
        .collect();
    assert_eq!(
        groups,
        [
            &json!("Apps"),
            &json!("Data"),
            &Value::Null,
            &json!("Apps"),
            &Value::Null
        ]
    );
    let names: Vec<&str> = value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Web", "Postgres", "Console", "Api", "Blank"]);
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
        "Café ☕  -  tcp 1   tcp  no tab\nAbcdef  -  tcp 22  tcp  no tab\n"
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
            { "name": "Web", "group": null, "url": "http://localhost:3000", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Postgres", "group": null, "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Console", "group": null, "url": "https://console.example.com",
              "tcp": null, "check": "none", "has_tab": true },
            { "name": "Docs", "group": null, "url": "http://localhost:4000", "tcp": 4001,
              "check": "none", "has_tab": true }
        ])
    );
}

#[test]
fn list_json_keeps_the_documented_field_order() {
    let text = list_json(&grouped()[..1]);
    let positions: Vec<usize> = [
        "\"name\"",
        "\"group\"",
        "\"url\"",
        "\"tcp\"",
        "\"check\"",
        "\"has_tab\"",
    ]
    .iter()
    .map(|field| text.find(field).unwrap())
    .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
    assert!(text.ends_with("]\n"));
}

fn check_results(targets: &[Check]) -> Vec<CheckResult<'_>> {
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

fn tcp(host: &str, port: u16) -> Check {
    Check::Tcp(Target::new(host, port))
}

#[test]
fn check_text_aligns_columns_and_shows_a_dash_without_target() {
    let targets = [tcp("localhost", 3000), tcp("::1", 5432)];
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
    let targets = [tcp("localhost", 3000), tcp("::1", 5432)];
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

    // The config rejects control characters in names; the JSON escapes them anyway.
    let listed = [Service {
        name: "Tab\t\"quoted\" ✓".to_string(),
        group: None,
        url: None,
        tcp: Some(1),
        health: None,
    }];
    let text = list_json(&listed);
    assert!(text.contains(r#""Tab\t\"quoted\" ✓""#), "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value[0]["name"], "Tab\t\"quoted\" ✓");
}

fn checked_kinds() -> Vec<Service> {
    services(
        r#"{
          "services": [
            { "name": "Web", "url": "http://localhost:3000", "check": "http", "path": "/health" },
            { "name": "Secure", "url": "https://localhost:8443", "check": "http" },
            { "name": "Worker", "check": "docker", "container": "worker-1" },
            { "name": "Admin", "url": "http://localhost:8080", "check": "docker", "container": "admin" },
            { "name": "Db", "tcp": 5432 },
            { "name": "Off", "url": "http://localhost:4000", "check": "none" }
          ]
        }"#,
    )
}

#[test]
fn list_shows_the_check_actually_used() {
    let services = checked_kinds();
    let kinds: Vec<&str> = services.iter().map(check_kind).collect();
    // The https:// service falls back to tcp.
    assert_eq!(kinds, ["http", "tcp", "docker", "docker", "tcp", "none"]);
    assert_eq!(
        list_text(&services),
        "\
Web     -  http://localhost:3000   http    tab
Secure  -  https://localhost:8443  tcp     tab
Worker  -  -                       docker  no tab
Admin   -  http://localhost:8080   docker  tab
Db      -  tcp 5432                tcp     no tab
Off     -  http://localhost:4000   none    tab
"
    );
}

#[test]
fn list_json_adds_no_field_for_the_new_kinds() {
    let value: Value = serde_json::from_str(&list_json(&checked_kinds())).unwrap();
    assert_eq!(
        value,
        json!([
            { "name": "Web", "group": null, "url": "http://localhost:3000", "tcp": null,
              "check": "http", "has_tab": true },
            { "name": "Secure", "group": null, "url": "https://localhost:8443", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Worker", "group": null, "url": null, "tcp": null,
              "check": "docker", "has_tab": false },
            { "name": "Admin", "group": null, "url": "http://localhost:8080", "tcp": null,
              "check": "docker", "has_tab": true },
            { "name": "Db", "group": null, "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Off", "group": null, "url": "http://localhost:4000", "tcp": null,
              "check": "none", "has_tab": true }
        ])
    );
}

#[test]
fn check_output_describes_every_kind_of_target() {
    let services = checked_kinds();
    let statuses = [
        Status::Up,
        Status::Down,
        Status::Down,
        Status::Up,
        Status::Up,
        Status::Unknown,
    ];
    let results: Vec<CheckResult> = services
        .iter()
        .zip(statuses)
        .map(|(service, status)| CheckResult {
            name: &service.name,
            status,
            target: service.health.as_ref(),
        })
        .collect();
    assert_eq!(
        check_text(&results),
        "\
up       Web     http://localhost:3000/health
down     Secure  localhost:8443
down     Worker  docker:worker-1
up       Admin   docker:admin
up       Db      localhost:5432
unknown  Off     -
"
    );
    let value: Value = serde_json::from_str(&check_json(&results)).unwrap();
    assert_eq!(
        value,
        json!([
            { "name": "Web", "status": "up", "target": "http://localhost:3000/health" },
            { "name": "Secure", "status": "down", "target": "localhost:8443" },
            { "name": "Worker", "status": "down", "target": "docker:worker-1" },
            { "name": "Admin", "status": "up", "target": "docker:admin" },
            { "name": "Db", "status": "up", "target": "localhost:5432" },
            { "name": "Off", "status": "unknown", "target": null }
        ])
    );
}

#[test]
fn empty_inputs() {
    assert_eq!(list_text(&[]), "");
    assert_eq!(check_text(&[]), "");
    assert_eq!(list_json(&[]), "[]\n");
    assert_eq!(check_json(&[]), "[]\n");
}
