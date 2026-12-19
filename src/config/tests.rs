use super::*;

fn parse(json: &str) -> Result<Config, ConfigError> {
    Config::from_json(json)
}

fn one(service_json: &str) -> Result<Service, ConfigError> {
    let doc = format!(r#"{{"services":[{service_json}]}}"#);
    parse(&doc).map(|mut config| config.services.remove(0))
}

fn tcp(host: &str, port: u16) -> Option<Check> {
    Some(Check::Tcp(Target::new(host, port)))
}

fn http(host: &str, port: u16, path: &str, timeout_ms: u64) -> Option<Check> {
    Some(Check::Http {
        target: Target::new(host, port),
        path: path.to_string(),
        timeout: Duration::from_millis(timeout_ms),
    })
}

fn docker(container: &str) -> Option<Check> {
    Some(Check::Docker {
        container: container.to_string(),
    })
}

/// The error message for a one-service config.
fn error(service_json: &str) -> String {
    one(service_json).unwrap_err().to_string()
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
    assert_eq!(config.services[0].health, tcp("localhost", 3001));
    assert!(!config.services[2].has_tab());
    assert_eq!(config.services[2].health, tcp("localhost", 27017));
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
    for value in ["https", "HTTP", "Docker", "TCP", "udp", ""] {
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
    assert_eq!(service.health, tcp("localhost", 3001));
}

#[test]
fn url_default_ports_are_used_for_health() {
    let http = one(r#"{"name":"A","url":"http://localhost"}"#).unwrap();
    let https = one(r#"{"name":"B","url":"https://localhost"}"#).unwrap();
    assert_eq!(http.health, tcp("localhost", 80));
    assert_eq!(https.health, tcp("localhost", 443));
}

#[test]
fn tcp_only_service_has_no_tab_but_has_health() {
    let service = one(r#"{"name":"Mongo","tcp":27017}"#).unwrap();
    assert!(!service.has_tab());
    assert_eq!(service.url, None);
    assert_eq!(service.health, tcp("localhost", 27017));
}

#[test]
fn precedence_tcp_beats_url_for_health_but_url_gives_the_tab() {
    let service = one(r#"{"name":"A","url":"http://localhost:3000","tcp":4000}"#).unwrap();
    assert!(service.has_tab());
    assert_eq!(service.url.as_deref(), Some("http://localhost:3000"));
    assert_eq!(service.health, tcp("localhost", 4000));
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
    assert_eq!(service.health, tcp("localhost", 3000));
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
    assert_eq!(service.health, tcp("console.example.com", 443));
}

#[test]
fn tcp_port_on_a_service_with_a_remote_url_still_checks_localhost() {
    let service = one(r#"{"name":"A","url":"https://console.example.com","tcp":5432}"#).unwrap();
    assert_eq!(service.health, tcp("localhost", 5432));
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
    assert_eq!(service.health, tcp("app.localhost", 3000));
    let service = one(r#"{"name":"B","url":"https://api.test"}"#).unwrap();
    assert_eq!(service.health, tcp("api.test", 443));
}

#[test]
fn ipv6_loopback_url_is_checked() {
    let service = one(r#"{"name":"A","url":"http://[::1]:3000"}"#).unwrap();
    assert_eq!(service.health, tcp("::1", 3000));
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
        ConfigError::NotForCheck {
            name: "A".into(),
            field: "path",
            check: "http",
        },
        ConfigError::HttpNeedsUrl { name: "A".into() },
        ConfigError::BadPath { name: "A".into() },
        ConfigError::BadTimeout { name: "A".into() },
        ConfigError::DockerNeedsContainer { name: "A".into() },
        ConfigError::BadContainer { name: "A".into() },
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
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);

    let health = |name: &str| {
        services
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name} is missing"))
            .health
            .clone()
    };
    assert_eq!(
        health("Healthy page"),
        http("127.0.0.1", 8101, "/health", 2000)
    );
    assert_eq!(
        health("Unhealthy API"),
        http("127.0.0.1", 8113, "/health", 2000)
    );
    assert_eq!(health("Docker demo"), docker("devusher-demo"));
    assert!(services
        .iter()
        .any(|s| s.name == "Docker demo" && s.has_tab()));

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

#[test]
fn check_http_uses_the_path_and_query_of_the_url() {
    let service =
        one(r#"{"name":"A","url":"http://localhost:3001/app?x=1#top","check":"http"}"#).unwrap();
    assert!(service.has_tab());
    assert_eq!(service.health, http("localhost", 3001, "/app?x=1", 2000));

    let bare = one(r#"{"name":"B","url":"http://localhost:3001","check":"http"}"#).unwrap();
    assert_eq!(bare.health, http("localhost", 3001, "/", 2000));
}

#[test]
fn path_replaces_the_path_of_the_url() {
    let service = one(
        r#"{"name":"A","url":"http://127.0.0.1:8101/app?x=1","check":"http","path":"/health"}"#,
    )
    .unwrap();
    assert_eq!(service.health, http("127.0.0.1", 8101, "/health", 2000));
    // The tab still opens the configured URL.
    assert_eq!(
        service.url.as_deref(),
        Some("http://127.0.0.1:8101/app?x=1")
    );

    let with_query =
        one(r#"{"name":"B","url":"http://localhost:1","check":"http","path":"/health?full=1"}"#)
            .unwrap();
    assert_eq!(
        with_query.health,
        http("localhost", 1, "/health?full=1", 2000)
    );
}

#[test]
fn timeout_ms_bounds() {
    for (ms, expected) in [(100, 100), (2500, 2500), (30000, 30000)] {
        let service = one(&format!(
            r#"{{"name":"A","url":"http://localhost:1","check":"http","timeout_ms":{ms}}}"#
        ))
        .unwrap();
        assert_eq!(service.health, http("localhost", 1, "/", expected), "{ms}");
    }
    for ms in ["99", "30001", "0", "-5", "99999999999"] {
        let json = format!(
            r#"{{"name":"A","url":"http://localhost:1","check":"http","timeout_ms":{ms}}}"#
        );
        assert_eq!(
            one(&json),
            Err(ConfigError::BadTimeout { name: "A".into() }),
            "{ms}"
        );
    }
    for ms in [r#""2000""#, "2000.5", "null"] {
        let json = format!(
            r#"{{"name":"A","url":"http://localhost:1","check":"http","timeout_ms":{ms}}}"#
        );
        let result = one(&json);
        if ms == "null" {
            // `null` is the same as leaving the field out.
            assert_eq!(result.unwrap().health, http("localhost", 1, "/", 2000));
        } else {
            assert!(matches!(result, Err(ConfigError::Parse(_))), "{ms}");
        }
    }
}

#[test]
fn check_http_needs_a_url() {
    assert_eq!(
        one(r#"{"name":"A","tcp":3000,"check":"http"}"#),
        Err(ConfigError::HttpNeedsUrl { name: "A".into() })
    );
    // Without `url` and `tcp` the existing error comes first.
    assert_eq!(
        one(r#"{"name":"A","check":"http"}"#),
        Err(ConfigError::MissingTarget { name: "A".into() })
    );
}

#[test]
fn explicit_check_http_beats_the_tcp_port() {
    let service =
        one(r#"{"name":"A","url":"http://localhost:3000","tcp":4000,"check":"http"}"#).unwrap();
    assert_eq!(service.health, http("localhost", 3000, "/", 2000));
    assert_eq!(service.tcp, Some(4000));
}

#[test]
fn explicit_http_and_docker_checks_poll_non_local_hosts() {
    let service =
        one(r#"{"name":"A","url":"http://api.example.com/health","check":"http"}"#).unwrap();
    assert_eq!(service.health, http("api.example.com", 80, "/health", 2000));

    let service =
        one(r#"{"name":"B","url":"https://console.example.com","check":"docker","container":"c"}"#)
            .unwrap();
    assert_eq!(service.health, docker("c"));
}

#[test]
fn check_http_on_https_falls_back_to_tcp_with_one_warning() {
    let config = parse(
        r#"{"services":[
          {"name":"Secure","url":"https://localhost:8443/app","check":"http","path":"/health","timeout_ms":500},
          {"name":"Plain","url":"http://localhost:8080","check":"http"},
          {"name":"Remote","url":"https://api.example.com","check":"http"}
        ]}"#,
    )
    .unwrap();
    assert_eq!(config.services[0].health, tcp("localhost", 8443));
    assert_eq!(
        config.services[1].health,
        http("localhost", 8080, "/", 2000)
    );
    assert_eq!(config.services[2].health, tcp("api.example.com", 443));
    assert_eq!(
        config.warnings,
        [
            "service \"Secure\": check \"http\" does not support https:// yet; \
             checking the port with tcp instead",
            "service \"Remote\": check \"http\" does not support https:// yet; \
             checking the port with tcp instead",
        ]
    );
}

#[test]
fn configs_without_http_checks_have_no_warnings() {
    let config = parse(r#"{"services":[{"name":"A","url":"https://localhost"}]}"#).unwrap();
    assert!(config.warnings.is_empty());
}

#[test]
fn https_fallback_still_validates_path_and_timeout() {
    assert_eq!(
        one(r#"{"name":"A","url":"https://localhost","check":"http","path":"health"}"#),
        Err(ConfigError::BadPath { name: "A".into() })
    );
    assert_eq!(
        one(r#"{"name":"A","url":"https://localhost","check":"http","timeout_ms":1}"#),
        Err(ConfigError::BadTimeout { name: "A".into() })
    );
}

#[test]
fn rejects_bad_paths() {
    for path in [
        "",
        "health",
        "http://x/health",
        "/a b",
        r"/a\nb",
        r"/a\tb",
        r"/a\u0000",
    ] {
        let json =
            format!(r#"{{"name":"A","url":"http://localhost:1","check":"http","path":"{path}"}}"#);
        assert_eq!(
            one(&json),
            Err(ConfigError::BadPath { name: "A".into() }),
            "{path}"
        );
    }
    assert!(is_valid_check_path("/"));
    assert!(is_valid_check_path("/health?full=1&x=%20"));
    assert!(is_valid_check_path("/é"));
}

#[test]
fn check_docker_needs_no_url_and_no_tcp() {
    let service = one(r#"{"name":"D","check":"docker","container":"devusher-demo"}"#).unwrap();
    assert!(!service.has_tab());
    assert_eq!(service.url, None);
    assert_eq!(service.tcp, None);
    assert_eq!(service.health, docker("devusher-demo"));
}

#[test]
fn check_docker_with_a_url_keeps_its_tab_and_ignores_the_tcp_port() {
    let service = one(
        r#"{"name":"D","url":"http://localhost:8080","tcp":5432,"check":"docker","container":"web"}"#,
    )
    .unwrap();
    assert!(service.has_tab());
    assert_eq!(service.tcp, Some(5432));
    assert_eq!(service.health, docker("web"));
}

#[test]
fn check_docker_needs_a_container() {
    assert_eq!(
        one(r#"{"name":"D","check":"docker"}"#),
        Err(ConfigError::DockerNeedsContainer { name: "D".into() })
    );
    assert_eq!(
        one(r#"{"name":"D","url":"http://localhost:1","check":"docker"}"#),
        Err(ConfigError::DockerNeedsContainer { name: "D".into() })
    );
}

#[test]
fn container_names() {
    for name in ["a", "A1", "9", "my.app-1_2", "devusher-demo"] {
        assert!(is_valid_container_name(name), "{name}");
        let json = format!(r#"{{"name":"D","check":"docker","container":"{name}"}}"#);
        assert_eq!(one(&json).unwrap().health, docker(name));
    }
    for name in [
        "", "-x", ".x", "_x", "a/b", "../x", "a b", "a%2F", "x?y", "x#y", "é", "/x",
    ] {
        assert!(!is_valid_container_name(name), "{name}");
        let json = format!(r#"{{"name":"D","check":"docker","container":"{name}"}}"#);
        assert_eq!(
            one(&json),
            Err(ConfigError::BadContainer { name: "D".into() }),
            "{name}"
        );
    }
    assert!(matches!(
        one(r#"{"name":"D","check":"docker","container":5}"#),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn path_and_timeout_only_apply_to_check_http() {
    for check in [
        "",
        r#","check":"tcp""#,
        r#","check":"none""#,
        r#","check":"docker","container":"c""#,
    ] {
        for (field, value) in [("path", r#""/health""#), ("timeout_ms", "1000")] {
            let json =
                format!(r#"{{"name":"A","url":"http://localhost:1"{check},"{field}":{value}}}"#);
            assert_eq!(
                one(&json),
                Err(ConfigError::NotForCheck {
                    name: "A".into(),
                    field,
                    check: "http"
                }),
                "{json}"
            );
        }
    }
}

#[test]
fn container_only_applies_to_check_docker() {
    for check in [
        "",
        r#","check":"tcp""#,
        r#","check":"none""#,
        r#","check":"http""#,
    ] {
        let json = format!(r#"{{"name":"A","url":"http://localhost:1"{check},"container":"c"}}"#);
        assert_eq!(
            one(&json),
            Err(ConfigError::NotForCheck {
                name: "A".into(),
                field: "container",
                check: "docker"
            }),
            "{json}"
        );
    }
}

#[test]
fn new_error_messages() {
    assert_eq!(
        error(r#"{"name":"X","url":"http://localhost:1","path":"/health"}"#),
        r#"invalid config: service "X": "path" only applies to check "http""#
    );
    assert_eq!(
        error(r#"{"name":"X","tcp":1,"check":"tcp","timeout_ms":500}"#),
        r#"invalid config: service "X": "timeout_ms" only applies to check "http""#
    );
    assert_eq!(
        error(r#"{"name":"X","url":"http://localhost:1","check":"http","container":"c"}"#),
        r#"invalid config: service "X": "container" only applies to check "docker""#
    );
    assert_eq!(
        error(r#"{"name":"X","tcp":1,"check":"http"}"#),
        r#"invalid config: service "X": check "http" needs a "url""#
    );
    assert_eq!(
        error(r#"{"name":"X","url":"http://localhost:1","check":"http","path":"health"}"#),
        r#"invalid config: service "X": "path" must start with "/" and contain no whitespace or control characters"#
    );
    assert_eq!(
        error(r#"{"name":"X","url":"http://localhost:1","check":"http","timeout_ms":50}"#),
        r#"invalid config: service "X": "timeout_ms" must be an integer between 100 and 30000"#
    );
    assert_eq!(
        error(r#"{"name":"X","check":"docker"}"#),
        r#"invalid config: service "X": check "docker" needs a "container""#
    );
    assert_eq!(
        error(r#"{"name":"X","check":"docker","container":"a/b"}"#),
        r#"invalid config: service "X": "container" must be a container name (a letter or digit, then letters, digits, "_", "." or "-")"#
    );
    assert_eq!(
        error(r#"{"name":"X","tcp":1,"check":"ping"}"#),
        r#"invalid config: service "X": unknown "check" value "ping" (expected "tcp", "http", "docker" or "none")"#
    );
}

#[test]
fn existing_error_messages_are_unchanged() {
    assert_eq!(
        error(r#"{"name":"X"}"#),
        r#"invalid config: service "X" needs a "url" or a "tcp" port"#
    );
    assert_eq!(
        error(r#"{"name":"X","tcp":0}"#),
        r#"invalid config: service "X": "tcp" must be a port between 1 and 65535"#
    );
    assert_eq!(
        error(r#"{"name":"X","url":"ftp://x"}"#),
        r#"invalid config: service "X": only http:// and https:// URLs are supported"#
    );
    assert_eq!(
        error(r#"{"url":"http://localhost"}"#),
        r#"invalid config: service #1 needs a non-empty "name""#
    );
    assert_eq!(
        parse(r#"{"services":[]}"#).unwrap_err().to_string(),
        r#"invalid config: "services" must not be empty"#
    );
}
