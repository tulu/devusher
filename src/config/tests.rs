use super::*;

fn parse(json: &str) -> Result<Config, ConfigError> {
    Config::from_json(json)
}

fn one(service_json: &str) -> Result<Service, ConfigError> {
    let doc = format!(r#"{{"services":[{service_json}]}}"#);
    parse(&doc).map(|mut config| config.services.remove(0))
}

#[test]
fn parses_a_typical_config() {
    let config = parse(
        r#"{
          "services": [
            { "name": "API",     "url": "http://localhost:3001" },
            { "name": "Mailpit", "url": "http://localhost:8025" },
            { "name": "Mongo",   "tcp": 27017 },
            { "name": "Console", "url": "https://console.example.com", "check": "none" }
          ]
        }"#,
    )
    .unwrap();
    assert_eq!(config.services.len(), 4);
    assert!(config.services[0].has_tab());
    assert_eq!(
        config.services[0].health,
        Some(Target::new("localhost", 3001))
    );
    assert!(!config.services[2].has_tab());
    assert_eq!(
        config.services[2].health,
        Some(Target::new("localhost", 27017))
    );
    assert_eq!(config.services[3].health, None);
}

#[test]
fn rejects_invalid_json() {
    assert!(matches!(parse("{"), Err(ConfigError::Parse(_))));
    assert!(matches!(parse("[]"), Err(ConfigError::Parse(_))));
    assert!(matches!(parse("{}"), Err(ConfigError::Parse(_))));
}

#[test]
fn rejects_unknown_fields() {
    assert!(matches!(
        parse(r#"{"services":[],"extra":1}"#),
        Err(ConfigError::Parse(_))
    ));
    assert!(matches!(
        one(r#"{"name":"A","url":"http://localhost","chek":"none"}"#),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn rejects_empty_services() {
    assert_eq!(parse(r#"{"services":[]}"#), Err(ConfigError::NoServices));
}

#[test]
fn rejects_missing_or_empty_name() {
    assert_eq!(
        one(r#"{"url":"http://localhost"}"#),
        Err(ConfigError::MissingName { index: 0 })
    );
    assert_eq!(
        one(r#"{"name":"","url":"http://localhost"}"#),
        Err(ConfigError::MissingName { index: 0 })
    );
    assert_eq!(
        one(r#"{"name":"   ","url":"http://localhost"}"#),
        Err(ConfigError::MissingName { index: 0 })
    );
}

#[test]
fn reports_the_position_of_the_nameless_service() {
    let err = parse(r#"{"services":[{"name":"A","tcp":1},{"tcp":2}]}"#).unwrap_err();
    assert_eq!(err, ConfigError::MissingName { index: 1 });
    assert!(err.to_string().contains("#2"));
}

#[test]
fn rejects_duplicate_names() {
    let err = parse(r#"{"services":[{"name":"A","tcp":1},{"name":"A","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, ConfigError::DuplicateName { name: "A".into() });
}

#[test]
fn names_are_stored_trimmed() {
    let service = one(r#"{"name":"  API \t","tcp":1}"#).unwrap();
    assert_eq!(service.name, "API");
}

#[test]
fn rejects_names_that_are_duplicates_after_trimming() {
    let err =
        parse(r#"{"services":[{"name":"API","tcp":1},{"name":" API ","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, ConfigError::DuplicateName { name: "API".into() });

    let err =
        parse(r#"{"services":[{"name":"API  ","tcp":1},{"name":"\tAPI","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, ConfigError::DuplicateName { name: "API".into() });
}

#[test]
fn inner_whitespace_is_part_of_the_name() {
    assert!(parse(r#"{"services":[{"name":"My API","tcp":1},{"name":"MyAPI","tcp":2}]}"#).is_ok());
}

#[test]
fn names_are_case_sensitive_for_uniqueness() {
    assert!(parse(r#"{"services":[{"name":"A","tcp":1},{"name":"a","tcp":2}]}"#).is_ok());
}

#[test]
fn requires_url_or_tcp() {
    assert_eq!(
        one(r#"{"name":"A"}"#),
        Err(ConfigError::MissingTarget { name: "A".into() })
    );
    assert_eq!(
        one(r#"{"name":"A","check":"none"}"#),
        Err(ConfigError::MissingTarget { name: "A".into() })
    );
}

#[test]
fn rejects_bad_url_schemes() {
    for url in [
        "ftp://localhost",
        "file:///tmp/x",
        "javascript:alert(1)",
        "localhost:3000",
    ] {
        let err = one(&format!(r#"{{"name":"A","url":"{url}"}}"#)).unwrap_err();
        assert!(matches!(err, ConfigError::BadUrl { .. }), "{url}");
    }
}

#[test]
fn rejects_urls_without_a_host_or_with_a_bad_port() {
    assert!(matches!(
        one(r#"{"name":"A","url":"http://"}"#),
        Err(ConfigError::BadUrl { .. })
    ));
    assert!(matches!(
        one(r#"{"name":"A","url":"http://localhost:99999"}"#),
        Err(ConfigError::BadUrl { .. })
    ));
}

#[test]
fn rejects_bad_tcp_ports() {
    for port in ["0", "-1", "65536", "99999999999"] {
        let err = one(&format!(r#"{{"name":"A","tcp":{port}}}"#)).unwrap_err();
        assert_eq!(err, ConfigError::BadPort { name: "A".into() }, "{port}");
    }
    assert!(matches!(
        one(r#"{"name":"A","tcp":"80"}"#),
        Err(ConfigError::Parse(_))
    ));
    assert!(matches!(
        one(r#"{"name":"A","tcp":80.5}"#),
        Err(ConfigError::Parse(_))
    ));
    assert!(one(r#"{"name":"A","tcp":65535}"#).is_ok());
    assert!(one(r#"{"name":"A","tcp":1}"#).is_ok());
}

#[test]
fn rejects_unknown_check_values() {
    for value in ["http", "docker", "TCP", ""] {
        let err = one(&format!(
            r#"{{"name":"A","url":"http://localhost","check":"{value}"}}"#
        ))
        .unwrap_err();
        assert_eq!(
            err,
            ConfigError::BadCheck {
                name: "A".into(),
                value: value.into()
            }
        );
    }
}

#[test]
fn url_service_gets_a_tab_and_a_health_target_from_the_url() {
    let service = one(r#"{"name":"A","url":"http://localhost:3001/docs?x=1"}"#).unwrap();
    assert!(service.has_tab());
    assert_eq!(service.health, Some(Target::new("localhost", 3001)));
}

#[test]
fn url_default_ports_are_used_for_health() {
    let http = one(r#"{"name":"A","url":"http://localhost"}"#).unwrap();
    let https = one(r#"{"name":"B","url":"https://localhost"}"#).unwrap();
    assert_eq!(http.health, Some(Target::new("localhost", 80)));
    assert_eq!(https.health, Some(Target::new("localhost", 443)));
}

#[test]
fn tcp_only_service_has_no_tab_but_has_health() {
    let service = one(r#"{"name":"Mongo","tcp":27017}"#).unwrap();
    assert!(!service.has_tab());
    assert_eq!(service.url, None);
    assert_eq!(service.health, Some(Target::new("localhost", 27017)));
}

#[test]
fn precedence_tcp_beats_url_for_health_but_url_gives_the_tab() {
    let service = one(r#"{"name":"A","url":"http://localhost:3000","tcp":4000}"#).unwrap();
    assert!(service.has_tab());
    assert_eq!(service.url.as_deref(), Some("http://localhost:3000"));
    assert_eq!(service.health, Some(Target::new("localhost", 4000)));
}

#[test]
fn precedence_check_none_beats_tcp_and_url() {
    let both =
        one(r#"{"name":"A","url":"http://localhost:3000","tcp":4000,"check":"none"}"#).unwrap();
    assert!(both.has_tab());
    assert_eq!(both.health, None);

    let tcp_only = one(r#"{"name":"B","tcp":4000,"check":"none"}"#).unwrap();
    assert_eq!(tcp_only.health, None);

    let url_only = one(r#"{"name":"C","url":"http://localhost:3000","check":"none"}"#).unwrap();
    assert_eq!(url_only.health, None);
}

#[test]
fn the_configured_tcp_port_is_kept_even_when_not_checked() {
    let unchecked = one(r#"{"name":"A","tcp":4000,"check":"none"}"#).unwrap();
    assert_eq!(unchecked.tcp, Some(4000));

    let url_only = one(r#"{"name":"B","url":"http://localhost:3000"}"#).unwrap();
    assert_eq!(url_only.tcp, None);
}

#[test]
fn explicit_check_tcp_matches_the_default_for_local_hosts() {
    let service = one(r#"{"name":"A","url":"http://localhost:3000","check":"tcp"}"#).unwrap();
    assert_eq!(service.health, Some(Target::new("localhost", 3000)));
}

#[test]
fn non_local_hosts_default_to_no_check() {
    let service = one(r#"{"name":"Console","url":"https://console.example.com"}"#).unwrap();
    assert!(service.has_tab());
    assert_eq!(service.health, None);
}

#[test]
fn non_local_hosts_are_checked_when_check_is_explicit() {
    let service =
        one(r#"{"name":"Console","url":"https://console.example.com","check":"tcp"}"#).unwrap();
    assert_eq!(
        service.health,
        Some(Target::new("console.example.com", 443))
    );
}

#[test]
fn tcp_port_on_a_service_with_a_remote_url_still_checks_localhost() {
    let service = one(r#"{"name":"A","url":"https://console.example.com","tcp":5432}"#).unwrap();
    assert_eq!(service.health, Some(Target::new("localhost", 5432)));
}

#[test]
fn local_host_list() {
    for host in [
        "localhost",
        "LOCALHOST",
        "127.0.0.1",
        "::1",
        "app.localhost",
        "api.test",
    ] {
        assert!(is_local_host(host), "{host}");
    }
    for host in [
        "example.com",
        "localhost.example.com",
        "notlocalhost",
        "mytest",
        "192.168.1.5",
        "0.0.0.0",
    ] {
        assert!(!is_local_host(host), "{host}");
    }
}

#[test]
fn subdomain_hosts_default_to_checked() {
    let service = one(r#"{"name":"A","url":"http://app.localhost:3000"}"#).unwrap();
    assert_eq!(service.health, Some(Target::new("app.localhost", 3000)));
    let service = one(r#"{"name":"B","url":"https://api.test"}"#).unwrap();
    assert_eq!(service.health, Some(Target::new("api.test", 443)));
}

#[test]
fn ipv6_loopback_url_is_checked() {
    let service = one(r#"{"name":"A","url":"http://[::1]:3000"}"#).unwrap();
    assert_eq!(service.health, Some(Target::new("::1", 3000)));
}

#[test]
fn group_is_optional_and_kept() {
    let grouped = one(r#"{"name":"A","tcp":1,"group":"Data"}"#).unwrap();
    assert_eq!(grouped.group.as_deref(), Some("Data"));
    let plain = one(r#"{"name":"B","tcp":1}"#).unwrap();
    assert_eq!(plain.group, None);
}

#[test]
fn error_messages_are_single_line_and_specific() {
    let errors = [
        ConfigError::NoServices,
        ConfigError::MissingName { index: 3 },
        ConfigError::DuplicateName { name: "A".into() },
        ConfigError::MissingTarget { name: "A".into() },
        ConfigError::BadPort { name: "A".into() },
        ConfigError::BadCheck {
            name: "A".into(),
            value: "x".into(),
        },
        ConfigError::BadUrl {
            name: "A".into(),
            reason: "nope".into(),
        },
    ];
    for err in errors {
        let text = err.to_string();
        assert!(!text.contains('\n'), "{text}");
        assert!(text.starts_with("invalid config: "), "{text}");
    }
}

#[test]
fn only_a_missing_default_config_gets_the_friendly_message() {
    assert!(is_missing_default_config(false, io::ErrorKind::NotFound));
    assert!(!is_missing_default_config(
        false,
        io::ErrorKind::PermissionDenied
    ));
    assert!(!is_missing_default_config(true, io::ErrorKind::NotFound));
    assert!(!is_missing_default_config(
        true,
        io::ErrorKind::PermissionDenied
    ));
}

fn read_error(path: &str, kind: io::ErrorKind) -> ConfigError {
    ConfigError::Read {
        path: path.into(),
        kind,
        reason: "boom".into(),
    }
}

#[test]
fn missing_default_config_message_explains_how_to_fix_it() {
    let err = read_error(DEFAULT_CONFIG_PATH, io::ErrorKind::NotFound);
    assert_eq!(
        load_error_message(&err, false),
        "no config found at ./devusher.json\n\
         Create one (see the README) or pass a path: devusher path/to/devusher.json"
    );
}

#[test]
fn other_read_failures_keep_the_original_message() {
    let denied = read_error(DEFAULT_CONFIG_PATH, io::ErrorKind::PermissionDenied);
    assert_eq!(
        load_error_message(&denied, false),
        "cannot read ./devusher.json: boom"
    );
    let explicit = read_error("nope.json", io::ErrorKind::NotFound);
    assert_eq!(
        load_error_message(&explicit, true),
        "cannot read nope.json: boom"
    );
    let parse = ConfigError::Parse("bad".into());
    assert_eq!(load_error_message(&parse, false), "invalid config: bad");
}

#[test]
fn load_reports_a_missing_file() {
    let err = Config::load(Path::new("/definitely/not/here/devusher.json")).unwrap_err();
    assert!(matches!(err, ConfigError::Read { .. }));
    assert!(err
        .to_string()
        .starts_with("cannot read /definitely/not/here"));
}

#[test]
fn load_reads_a_file_from_disk() {
    let dir = std::env::temp_dir().join(format!("devusher-config-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("devusher.json");
    fs::write(&path, r#"{"services":[{"name":"A","tcp":8080}]}"#).unwrap();
    let config = Config::load(&path).unwrap();
    assert_eq!(config.services.len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_example_config_is_valid_and_covers_the_demo() {
    let config = parse(include_str!("../../examples/devusher.json")).unwrap();
    let services = &config.services;

    assert!(services.iter().filter(|s| s.has_tab()).count() >= 10);
    assert!(services.iter().any(|s| s.name.chars().count() >= 60));
    assert!(services.iter().any(|s| !s.has_tab() && s.health.is_some()));

    let mut groups: Vec<&str> = services.iter().filter_map(|s| s.group.as_deref()).collect();
    groups.sort_unstable();
    groups.dedup();
    assert!(groups.len() >= 2, "{groups:?}");

    let external = services
        .iter()
        .find(|s| s.url.as_deref() == Some("https://example.com"))
        .unwrap();
    assert_eq!(external.health, None);
}
