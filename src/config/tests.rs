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

/// A problem in the service at `index`, which has this valid name (or none).
fn at(index: usize, name: Option<&str>, problem: Problem) -> ConfigError {
    ConfigError::Service {
        service: ServiceRef {
            index,
            name: name.map(str::to_string),
        },
        problem,
    }
}

/// A problem in the first service, named "A".
fn in_a(problem: Problem) -> ConfigError {
    at(0, Some("A"), problem)
}

/// The whole message for a document, as `load` renders it for `x.json`.
fn message(json: &str) -> String {
    LoadError::Invalid {
        path: "x.json".into(),
        error: parse(json).unwrap_err(),
    }
    .to_string()
}

/// The whole message for a one-service config.
fn service_message(service_json: &str) -> String {
    message(&format!(r#"{{"services":[{service_json}]}}"#))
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
    assert!(matches!(parse("{"), Err(ConfigError::Syntax { .. })));
    assert_eq!(
        parse("[]"),
        Err(ConfigError::NotAnObject { found: "an array" })
    );
    assert_eq!(parse("{}"), Err(ConfigError::MissingServices));
}

#[test]
fn rejects_unknown_fields() {
    assert_eq!(
        parse(r#"{"services":[],"extra":1}"#),
        Err(ConfigError::UnknownRootField {
            field: "extra".into()
        })
    );
    assert_eq!(
        one(r#"{"name":"A","url":"http://localhost","chek":"none"}"#),
        Err(in_a(Problem::UnknownField("chek".into())))
    );
}

#[test]
fn rejects_empty_services() {
    assert_eq!(parse(r#"{"services":[]}"#), Err(ConfigError::NoServices));
}

#[test]
fn rejects_missing_or_empty_name() {
    for name in ["", r#","name":"""#, r#","name":"   ""#, r#","name":null"#] {
        assert_eq!(
            one(&format!(r#"{{"url":"http://localhost"{name}}}"#)),
            Err(at(0, None, Problem::MissingName)),
            "{name}"
        );
    }
}

#[test]
fn reports_the_position_of_the_nameless_service() {
    let err = parse(r#"{"services":[{"name":"A","tcp":1},{"tcp":2}]}"#).unwrap_err();
    assert_eq!(err, at(1, None, Problem::MissingName));
    assert!(err.to_string().contains("#2"));
}

#[test]
fn rejects_duplicate_names() {
    let err = parse(r#"{"services":[{"name":"A","tcp":1},{"name":"A","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, at(1, Some("A"), Problem::DuplicateName { first: 0 }));
}

#[test]
fn names_are_stored_trimmed() {
    let service = one(r#"{"name":"  API \t","tcp":1}"#).unwrap();
    assert_eq!(service.name, "API");
}

#[test]
fn rejects_names_that_are_duplicates_after_trimming() {
    let duplicate = at(1, Some("API"), Problem::DuplicateName { first: 0 });
    let err =
        parse(r#"{"services":[{"name":"API","tcp":1},{"name":" API ","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, duplicate);

    let err =
        parse(r#"{"services":[{"name":"API  ","tcp":1},{"name":"\tAPI","tcp":2}]}"#).unwrap_err();
    assert_eq!(err, duplicate);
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
    assert_eq!(one(r#"{"name":"A"}"#), Err(in_a(Problem::MissingTarget)));
    assert_eq!(
        one(r#"{"name":"A","check":"none"}"#),
        Err(in_a(Problem::MissingTarget))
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
        assert_eq!(
            err,
            in_a(Problem::BadUrl(UrlError::UnsupportedScheme)),
            "{url}"
        );
    }
}

#[test]
fn rejects_urls_without_a_host_or_with_a_bad_port() {
    assert_eq!(
        one(r#"{"name":"A","url":"http://"}"#),
        Err(in_a(Problem::BadUrl(UrlError::InvalidHost)))
    );
    assert_eq!(
        one(r#"{"name":"A","url":"http://localhost:99999"}"#),
        Err(in_a(Problem::BadUrl(UrlError::InvalidPort)))
    );
}

#[test]
fn rejects_bad_tcp_ports() {
    for port in [
        "0",
        "-1",
        "65536",
        "99999999999",
        "99999999999999999999",
        r#""80""#,
        "80.5",
        "80.0",
        "8e1",
        "true",
        "[80]",
    ] {
        let err = one(&format!(r#"{{"name":"A","tcp":{port}}}"#)).unwrap_err();
        assert_eq!(err, in_a(Problem::BadPort), "{port}");
    }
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
            in_a(Problem::BadCheck {
                found: Found::Text(value.into())
            })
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
    let mut errors = vec![
        ConfigError::Empty,
        ConfigError::NotUtf8,
        ConfigError::Syntax {
            line: 1,
            column: 2,
            reason: "trailing comma".into(),
        },
        ConfigError::NotAnObject { found: "null" },
        ConfigError::UnknownRootField { field: "x".into() },
        ConfigError::DuplicateRootField {
            field: "services".into(),
        },
        ConfigError::MissingServices,
        ConfigError::ServicesNotAnArray,
        ConfigError::NoServices,
        ConfigError::ServiceNotAnObject { index: 0 },
    ];
    let problems = [
        Problem::UnknownField("x".into()),
        Problem::DuplicateField("name".into()),
        Problem::MissingName,
        Problem::NotAString("url"),
        Problem::ControlCharacters("name"),
        Problem::DuplicateName { first: 0 },
        Problem::MissingTarget,
        Problem::EmptyUrl,
        Problem::BadUrl(UrlError::InvalidHost),
        Problem::BadPort,
        Problem::BadCheck {
            found: Found::Kind("a number"),
        },
        Problem::NotForCheck {
            field: "path",
            check: "http",
        },
        Problem::HttpNeedsUrl,
        Problem::BadPath,
        Problem::BadTimeout,
        Problem::DockerNeedsContainer,
        Problem::BadContainer,
    ];
    errors.extend(problems.iter().map(|p| at(3, Some("A"), p.clone())));
    errors.extend(problems.iter().map(|p| at(3, None, p.clone())));
    for err in errors {
        let text = LoadError::Invalid {
            path: "x.json".into(),
            error: err.clone(),
        }
        .to_string();
        assert!(!text.contains('\n'), "{text}");
        assert!(text.starts_with("x.json"), "{text}");
        for leak in ["Raw", "i64", "sequence", "map", "struct", "`"] {
            assert!(!text.contains(leak), "{leak}: {text}");
        }
        if let ConfigError::Service { service, .. } = &err {
            let prefix = match &service.name {
                Some(name) => format!("x.json: service #4 \"{name}\": "),
                None => "x.json: service #4: ".to_string(),
            };
            assert!(text.starts_with(&prefix), "{text}");
        }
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

fn read_error(path: &str, kind: io::ErrorKind) -> LoadError {
    LoadError::Read {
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
        "no config found at ./devusher.json\n  \
         Create one (see the README) or pass a path: devusher path/to/devusher.json"
    );
}

#[test]
fn missing_config_message_says_where_it_looked() {
    assert_eq!(
        missing_config_message(None),
        "no config found at ./devusher.json\n  \
         Create one (see the README) or pass a path: devusher path/to/devusher.json"
    );
    assert_eq!(
        missing_config_message(Some((
            Path::new("/work/acme/apps/web"),
            Path::new("/work/acme")
        ))),
        "no devusher.json found in /work/acme/apps/web or its parent directories up to \
         /work/acme\n  \
         Create one (see the README) or pass a path: devusher path/to/devusher.json"
    );
}

#[test]
fn missing_config_message_escapes_both_paths_in_full() {
    let long = "d".repeat(150);
    let start = format!("/work/{long}/a\n\u{1b}[2J\u{202e}b");
    let root = format!("/work/{long}/r\u{7}");
    let text = missing_config_message(Some((Path::new(&start), Path::new(&root))));
    let (first, hint) = text.split_once('\n').unwrap();
    assert_eq!(
        first,
        format!(
            r"no devusher.json found in /work/{long}/a\n\u{{1b}}[2J\u{{202e}}b or its parent directories up to /work/{long}/r\u{{7}}"
        )
    );
    assert!(!has_control_characters(first), "{first:?}");
    assert!(hint.starts_with("  Create one"), "{hint:?}");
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
    let invalid = LoadError::Invalid {
        path: DEFAULT_CONFIG_PATH.into(),
        error: ConfigError::NoServices,
    };
    assert_eq!(
        load_error_message(&invalid, false),
        r#"./devusher.json: "services" must not be empty"#
    );
}

#[test]
fn load_reports_a_missing_file() {
    let err = Config::load(Path::new("/definitely/not/here/devusher.json")).unwrap_err();
    assert!(matches!(err, LoadError::Read { .. }));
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
    for ms in [
        "99",
        "30001",
        "0",
        "-5",
        "99999999999",
        "99999999999999999999",
        r#""2000""#,
        "2000.5",
        "2000.0",
        "true",
        "[2000]",
    ] {
        let json = format!(
            r#"{{"name":"A","url":"http://localhost:1","check":"http","timeout_ms":{ms}}}"#
        );
        assert_eq!(one(&json), Err(in_a(Problem::BadTimeout)), "{ms}");
    }
    // `null` is the same as leaving the field out.
    let json = r#"{"name":"A","url":"http://localhost:1","check":"http","timeout_ms":null}"#;
    assert_eq!(one(json).unwrap().health, http("localhost", 1, "/", 2000));
}

#[test]
fn check_http_needs_a_url() {
    assert_eq!(
        one(r#"{"name":"A","tcp":3000,"check":"http"}"#),
        Err(in_a(Problem::HttpNeedsUrl))
    );
    // Without `url` and `tcp` the existing error comes first.
    assert_eq!(
        one(r#"{"name":"A","check":"http"}"#),
        Err(in_a(Problem::MissingTarget))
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
            "service #1 \"Secure\": check \"http\" does not support https:// yet; \
             checking the port with tcp instead",
            "service #3 \"Remote\": check \"http\" does not support https:// yet; \
             checking the port with tcp instead",
        ]
    );
    assert_eq!(
        warning_message(Path::new("./devusher.json"), &config.warnings[0]),
        "./devusher.json: service #1 \"Secure\": check \"http\" does not support https:// yet; \
         checking the port with tcp instead"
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
        Err(in_a(Problem::BadPath))
    );
    assert_eq!(
        one(r#"{"name":"A","url":"https://localhost","check":"http","timeout_ms":1}"#),
        Err(in_a(Problem::BadTimeout))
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
        assert_eq!(one(&json), Err(in_a(Problem::BadPath)), "{path}");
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
    let needs_container = at(0, Some("D"), Problem::DockerNeedsContainer);
    assert_eq!(
        one(r#"{"name":"D","check":"docker"}"#),
        Err(needs_container.clone())
    );
    assert_eq!(
        one(r#"{"name":"D","url":"http://localhost:1","check":"docker"}"#),
        Err(needs_container)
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
            Err(at(0, Some("D"), Problem::BadContainer)),
            "{name}"
        );
    }
    assert_eq!(
        one(r#"{"name":"D","check":"docker","container":5}"#),
        Err(at(0, Some("D"), Problem::NotAString("container")))
    );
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
                Err(in_a(Problem::NotForCheck {
                    field,
                    check: "http"
                })),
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
            Err(in_a(Problem::NotForCheck {
                field: "container",
                check: "docker"
            })),
            "{json}"
        );
    }
}

#[test]
fn validation_messages_name_the_file_the_service_and_the_field() {
    for (service, expected) in [
        (
            r#"{"name":"X","url":"http://localhost:1","path":"/health"}"#,
            r#"x.json: service #1 "X": "path" only applies to check "http""#,
        ),
        (
            r#"{"name":"X","tcp":1,"check":"tcp","timeout_ms":500}"#,
            r#"x.json: service #1 "X": "timeout_ms" only applies to check "http""#,
        ),
        (
            r#"{"name":"X","url":"http://localhost:1","check":"http","container":"c"}"#,
            r#"x.json: service #1 "X": "container" only applies to check "docker""#,
        ),
        (
            r#"{"name":"X","tcp":1,"check":"http"}"#,
            r#"x.json: service #1 "X": check "http" needs a "url""#,
        ),
        (
            r#"{"name":"X","url":"http://localhost:1","check":"http","path":"health"}"#,
            r#"x.json: service #1 "X": "path" must start with "/" and contain no whitespace or control characters"#,
        ),
        (
            r#"{"name":"X","url":"http://localhost:1","check":"http","timeout_ms":50}"#,
            r#"x.json: service #1 "X": "timeout_ms" must be an integer between 100 and 30000"#,
        ),
        (
            r#"{"name":"X","check":"docker"}"#,
            r#"x.json: service #1 "X": check "docker" needs a "container""#,
        ),
        (
            r#"{"name":"X","check":"docker","container":"a/b"}"#,
            r#"x.json: service #1 "X": "container" must be a container name (a letter or digit, then letters, digits, "_", "." or "-")"#,
        ),
        (
            r#"{"name":"X","tcp":1,"check":"ping"}"#,
            r#"x.json: service #1 "X": "check" must be one of "tcp", "http", "docker", "none" (found "ping")"#,
        ),
        (
            r#"{"name":"X"}"#,
            r#"x.json: service #1 "X": needs a "url" or a "tcp" port"#,
        ),
        (
            r#"{"name":"X","tcp":0}"#,
            r#"x.json: service #1 "X": "tcp" must be a port number between 1 and 65535 (the host is always localhost)"#,
        ),
        (
            r#"{"name":"X","url":"ftp://x"}"#,
            r#"x.json: service #1 "X": "url" is invalid: only http:// and https:// URLs are supported"#,
        ),
        (
            r#"{"name":"X","url":"http://localhost:0"}"#,
            r#"x.json: service #1 "X": "url" is invalid: the URL port must be a number between 1 and 65535"#,
        ),
        (
            r#"{"url":"http://localhost"}"#,
            r#"x.json: service #1: needs a non-empty "name""#,
        ),
    ] {
        assert_eq!(service_message(service), expected, "{service}");
    }
    assert_eq!(
        message(r#"{"services":[]}"#),
        r#"x.json: "services" must not be empty"#
    );
    assert_eq!(
        message(r#"{"services":[{"name":"A","tcp":1},{"name":"B","tcp":2},{"name":"A","tcp":3}]}"#),
        r#"x.json: service #3 "A": "name" is already used by service #1"#
    );
}

#[test]
fn the_root_must_be_an_object() {
    for (json, found) in [
        ("[]", "an array"),
        (r#"[{"services":[]}]"#, "an array"),
        (r#""hello""#, "a string"),
        ("42", "a number"),
        ("4.2", "a number"),
        ("null", "null"),
        ("true", "a boolean"),
    ] {
        assert_eq!(
            message(json),
            format!(
                r#"x.json: the config must be a JSON object like {{"services": [...]}}, found {found}"#
            ),
            "{json}"
        );
    }
}

#[test]
fn arrays_never_stand_in_for_objects() {
    assert_eq!(
        parse(r#"[[["Web",null,"http://localhost:3000",null,null,null,null,null]]]"#),
        Err(ConfigError::NotAnObject { found: "an array" })
    );
    assert_eq!(
        parse(r#"{"services":[["Web",null,null,5432,null,null,null,null]]}"#),
        Err(ConfigError::ServiceNotAnObject { index: 0 })
    );
}

#[test]
fn an_empty_file_says_what_to_write() {
    for text in ["", " ", "\n\n  \t\r\n", "\u{feff}", "\u{feff}  \n"] {
        assert_eq!(parse(text), Err(ConfigError::Empty), "{text:?}");
    }
    assert_eq!(
        message(""),
        r#"x.json is empty; expected {"services": [...]}"#
    );
}

#[test]
fn services_must_be_a_non_empty_array() {
    for value in ["{}", "null", r#""Web""#, "1", "true"] {
        assert_eq!(
            message(&format!(r#"{{"services":{value}}}"#)),
            r#"x.json: "services" must be an array of services"#,
            "{value}"
        );
    }
    assert_eq!(
        message("{}"),
        r#"x.json: the config needs a "services" array, like {"services": [...]}"#
    );
}

#[test]
fn each_service_must_be_an_object() {
    for value in [r#""Web""#, "42", "null", "true", r#"["Web"]"#] {
        assert_eq!(
            message(&format!(
                r#"{{"services":[{{"name":"A","tcp":1}},{value}]}}"#
            )),
            r#"x.json: service #2 must be an object like {"name": "...", "url": "..."}"#,
            "{value}"
        );
    }
}

#[test]
fn string_fields_of_the_wrong_type_name_the_service_and_the_field() {
    for value in ["42", "4.2", "true", "[]", "{}"] {
        assert_eq!(
            service_message(&format!(r#"{{"name":{value},"tcp":1}}"#)),
            r#"x.json: service #1: "name" must be a string"#,
            "{value}"
        );
        for field in ["group", "url", "path", "container"] {
            assert_eq!(
                service_message(&format!(r#"{{"name":"Web","tcp":1,"{field}":{value}}}"#)),
                format!(r#"x.json: service #1 "Web": "{field}" must be a string"#),
                "{field}: {value}"
            );
        }
    }
}

#[test]
fn an_empty_url_says_so() {
    assert_eq!(
        service_message(r#"{"name":"Web","url":""}"#),
        r#"x.json: service #1 "Web": "url" must not be empty"#
    );
}

#[test]
fn every_bad_tcp_gives_the_same_message() {
    for value in [
        r#""5432""#,
        r#""localhost:5432""#,
        r#""""#,
        "5432.5",
        "-1",
        "0",
        "70000",
        "99999999999999999999",
        "true",
        "[5432]",
    ] {
        assert_eq!(
            service_message(&format!(r#"{{"name":"DB","tcp":{value}}}"#)),
            r#"x.json: service #1 "DB": "tcp" must be a port number between 1 and 65535 (the host is always localhost)"#,
            "{value}"
        );
    }
}

#[test]
fn a_bad_check_lists_the_values_and_shows_what_was_found() {
    for (value, found) in [
        ("1", "a number"),
        ("true", "a boolean"),
        (r#"["tcp"]"#, "an array"),
        ("{}", "an object"),
        (r#""ping""#, r#""ping""#),
        (r#""TCP""#, r#""TCP""#),
    ] {
        assert_eq!(
            service_message(&format!(r#"{{"name":"Web","tcp":1,"check":{value}}}"#)),
            format!(
                r#"x.json: service #1 "Web": "check" must be one of "tcp", "http", "docker", "none" (found {found})"#
            ),
            "{value}"
        );
    }
}

#[test]
fn every_bad_timeout_gives_the_same_message() {
    for value in [r#""2000""#, "2000.5", "2000.0", "-5", "99", "30001", "true"] {
        assert_eq!(
            service_message(&format!(
                r#"{{"name":"API","url":"http://localhost:1","check":"http","timeout_ms":{value}}}"#
            )),
            r#"x.json: service #1 "API": "timeout_ms" must be an integer between 100 and 30000"#,
            "{value}"
        );
    }
}

#[test]
fn null_fields_are_the_same_as_missing_ones() {
    let service = one(
        r#"{"name":"A","url":"http://localhost:1","group":null,"tcp":null,"check":null,
            "path":null,"timeout_ms":null,"container":null}"#,
    )
    .unwrap();
    assert_eq!(service.group, None);
    assert_eq!(service.tcp, None);
    assert_eq!(service.health, tcp("localhost", 1));
}

#[test]
fn unknown_fields_name_the_service_and_list_the_known_ones() {
    let known = "known fields: name, group, url, tcp, check, path, timeout_ms, container";
    assert_eq!(
        service_message(r#"{"name":"Web","url":"http://localhost:1","chek":"http"}"#),
        format!(r#"x.json: service #1 "Web": unknown field "chek" ({known})"#)
    );
    // The name is found wherever it is in the object.
    assert_eq!(
        service_message(r#"{"port":3000,"name":"Web","url":"http://localhost:1"}"#),
        format!(r#"x.json: service #1 "Web": unknown field "port" ({known})"#)
    );
    assert_eq!(
        service_message(r#"{"port":3000}"#),
        format!(r#"x.json: service #1: unknown field "port" ({known})"#)
    );
    assert_eq!(
        message(r#"{"version":1,"services":[{"name":"Web","tcp":1}]}"#),
        r#"x.json: unknown field "version" (the only field is "services")"#
    );
}

#[test]
fn duplicate_fields_are_errors() {
    assert_eq!(
        service_message(r#"{"name":"Web","name":"Web2","url":"http://localhost:1"}"#),
        r#"x.json: service #1 "Web": duplicate field "name""#
    );
    assert_eq!(
        service_message(r#"{"name":"Web","tcp":1,"tcp":2}"#),
        r#"x.json: service #1 "Web": duplicate field "tcp""#
    );
    assert_eq!(
        message(r#"{"services":[{"name":"A","tcp":1}],"services":[]}"#),
        r#"x.json: duplicate field "services""#
    );
}

#[test]
fn a_utf8_bom_is_skipped_only_at_the_start() {
    let config = parse("\u{feff}{\"services\":[{\"name\":\"A\",\"tcp\":1}]}").unwrap();
    assert_eq!(config.services[0].name, "A");
    assert!(matches!(
        parse("{\"services\":\u{feff}[]}"),
        Err(ConfigError::Syntax { .. })
    ));
}

#[test]
fn load_skips_a_bom_and_rejects_invalid_utf8() {
    let dir = std::env::temp_dir().join(format!("devusher-config-utf8-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("devusher.json");

    fs::write(
        &path,
        b"\xef\xbb\xbf{\"services\":[{\"name\":\"A\",\"tcp\":1}]}",
    )
    .unwrap();
    assert_eq!(Config::load(&path).unwrap().services[0].name, "A");

    fs::write(&path, b"{\"services\":[{\"name\":\"W\xff\",\"tcp\":1}]}").unwrap();
    let err = Config::load(&path).unwrap_err();
    assert_eq!(
        err.to_string(),
        format!("{} is not valid UTF-8", path.display())
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn control_characters_in_name_and_group_are_rejected() {
    for bad in [
        r"A\u001bB",
        r"A\nB",
        r"A\u0007",
        r"\u202eabc",
        r"a\u2066b",
        r"a\u0085b",
        r"a\u009bb",
    ] {
        assert_eq!(
            service_message(&format!(r#"{{"name":"{bad}","tcp":1}}"#)),
            r#"x.json: service #1: "name" must not contain control characters"#,
            "{bad}"
        );
        assert_eq!(
            service_message(&format!(r#"{{"name":"Web","tcp":1,"group":"{bad}"}}"#)),
            r#"x.json: service #1 "Web": "group" must not contain control characters"#,
            "{bad}"
        );
    }
    // Whitespace around a name or a group is trimmed before the check.
    let service = one(r#"{"name":"\tWeb\n","tcp":1,"group":" Apps\t"}"#).unwrap();
    assert_eq!(service.name, "Web");
    assert_eq!(service.group_name(), Some("Apps"));
}

#[test]
fn syntax_errors_keep_the_position_in_plain_words() {
    for (json, expected) in [
        (
            r#"{"services":[{"name":"Web","url":"http://localhost:3000"},]}"#,
            "x.json: invalid JSON at line 1 column 59: trailing comma",
        ),
        (
            r#"{"services":[{"name":"Web,"url":"http://localhost:3000"}]}"#,
            r#"x.json: invalid JSON at line 1 column 28: expected "," or "}""#,
        ),
        (
            r#"{"services":[{"name":"Web","url":"http://localhost:3000"}]"#,
            "x.json: invalid JSON at line 1 column 58: EOF while parsing an object",
        ),
        (
            "{\n  \"services\": [\n    {\"name\": \"Web\", \"tcp\": 1},\n  ]\n}\n",
            "x.json: invalid JSON at line 4 column 3: trailing comma",
        ),
        (
            r#"{"services":[]} x"#,
            "x.json: invalid JSON at line 1 column 17: unexpected text after the end of the config",
        ),
        (
            r#"{services:[]}"#,
            "x.json: invalid JSON at line 1 column 2: keys must be strings in double quotes",
        ),
        (
            r#"{"services":tru}"#,
            "x.json: invalid JSON at line 1 column 16: expected true, false or null",
        ),
        (
            r#"{"services":}"#,
            "x.json: invalid JSON at line 1 column 13: expected a value",
        ),
    ] {
        assert_eq!(message(json), expected, "{json}");
    }
    let raw_escape = message("{\"services\":[{\"name\":\"a\u{1b}b\"}]}");
    assert!(
        raw_escape.ends_with(r"control character inside a string (write it as \n, \t or \u001b)"),
        "{raw_escape}"
    );
}

#[test]
fn deep_nesting_is_a_syntax_error() {
    for json in [
        format!("{}{}", "[".repeat(1000), "]".repeat(1000)),
        "[".repeat(1_000_000),
        format!(r#"{{"services":{}"#, "[".repeat(1000)),
    ] {
        let text = message(&json);
        assert!(
            text.starts_with("x.json: invalid JSON at line 1 column "),
            "{text}"
        );
        assert!(text.ends_with(": nested too deeply"), "{text}");
    }
}

#[test]
fn config_text_in_messages_is_escaped_and_cut() {
    let known = "known fields: name, group, url, tcp, check, path, timeout_ms, container";
    assert_eq!(
        service_message(r#"{"name":"Web","tcp":1,"check":"x\n\u001b[2Jdevusher: ok"}"#),
        r#"x.json: service #1 "Web": "check" must be one of "tcp", "http", "docker", "none" (found "x\n\u{1b}[2Jdevusher: ok")"#
    );
    assert_eq!(
        service_message(r#"{"name":"Web","tcp":1,"\u001b[31mevil\u202e":1}"#),
        format!(
            r#"x.json: service #1 "Web": unknown field "\u{{1b}}[31mevil\u{{202e}}" ({known})"#
        )
    );
    assert_eq!(
        message(r#"{"\nversion":1}"#),
        r#"x.json: unknown field "\nversion" (the only field is "services")"#
    );

    let cut = service_message(&format!(
        r#"{{"name":"Web","tcp":1,"check":"{}"}}"#,
        "c".repeat(200)
    ));
    assert!(
        cut.ends_with(&format!(r#"(found "{}...")"#, "c".repeat(80))),
        "{cut}"
    );
    let long_name = service_message(&format!(r#"{{"name":"{}","tcp":0}}"#, "n".repeat(100)));
    assert!(
        long_name.starts_with(&format!(r#"x.json: service #1 "{}...": "#, "n".repeat(80))),
        "{long_name}"
    );
    assert!(service_message(r#"{"name":"say \"hi\" \\o/","tcp":0}"#)
        .starts_with(r#"x.json: service #1 "say \"hi\" \\o/": "#));

    let in_path = LoadError::Invalid {
        path: "a\n\u{1b}[2J.json".into(),
        error: ConfigError::NoServices,
    };
    assert_eq!(
        in_path.to_string(),
        r#"a\n\u{1b}[2J.json: "services" must not be empty"#
    );
    assert_eq!(
        read_error("a\nb.json", io::ErrorKind::NotFound).to_string(),
        r"cannot read a\nb.json: boom"
    );
    assert_eq!(
        warning_message(Path::new("a\u{202e}b.json"), "w"),
        r"a\u{202e}b.json: w"
    );
}

#[test]
fn no_message_carries_a_raw_control_character() {
    let hostile = r"x\n\u001b[2J\u202e\u0007devusher: ok";
    let docs = [
        format!(r#"{{"services":[{{"name":"{hostile}","tcp":1}}]}}"#),
        format!(r#"{{"services":[{{"name":"Web","tcp":1,"group":"{hostile}"}}]}}"#),
        format!(r#"{{"services":[{{"name":"Web","tcp":1,"check":"{hostile}"}}]}}"#),
        format!(r#"{{"services":[{{"name":"Web","tcp":1,"{hostile}":1}}]}}"#),
        format!(r#"{{"{hostile}":1}}"#),
        format!(r#"{{"services":[{{"name":"Web","tcp":"{hostile}"}}]}}"#),
        format!(r#"{{"services":[{{"name":"Web","url":"{hostile}"}}]}}"#),
        format!(
            r#"{{"services":[{{"name":"Web","url":"http://localhost:1","check":"http","path":"{hostile}"}}]}}"#
        ),
        format!(r#"{{"services":[{{"name":"Web","check":"docker","container":"{hostile}"}}]}}"#),
        "{\"services\":[{\"name\":\"a\u{1b}b\"}]}".to_string(),
    ];
    for doc in docs {
        let text = LoadError::Invalid {
            path: "x\u{1b}.json".into(),
            error: parse(&doc).unwrap_err(),
        }
        .to_string();
        assert!(!has_control_characters(&text), "{text:?}");
        assert!(text.starts_with(r"x\u{1b}.json"), "{text}");
    }
}

#[test]
fn a_long_config_path_is_shown_in_full_but_config_text_is_still_cut() {
    let path = format!("{}/devusher.json", "d".repeat(200));
    let full = LoadError::Invalid {
        path: path.clone(),
        error: ConfigError::NoServices,
    };
    assert_eq!(
        full.to_string(),
        format!(r#"{path}: "services" must not be empty"#)
    );
    assert_eq!(
        LoadError::Invalid {
            path: path.clone(),
            error: ConfigError::Empty
        }
        .to_string(),
        format!(r#"{path} is empty; expected {{"services": [...]}}"#)
    );
    assert_eq!(
        read_error(&path, io::ErrorKind::NotFound).to_string(),
        format!("cannot read {path}: boom")
    );
    assert_eq!(warning_message(Path::new(&path), "w"), format!("{path}: w"));
    // The cut still applies to text from inside the config.
    let name = service_message(&format!(r#"{{"name":"{}","tcp":0}}"#, "n".repeat(200)));
    assert!(
        name.contains(&format!("\"{}...\"", "n".repeat(80))),
        "{name}"
    );
}

#[test]
fn a_hostile_config_path_is_escaped_on_one_line_even_when_long() {
    let path = format!("{}\n\u{1b}[2J\u{202e}devusher: ok", "p".repeat(150));
    let escaped = r"\n\u{1b}[2J\u{202e}devusher: ok";
    let text = LoadError::Invalid {
        path: path.clone(),
        error: ConfigError::NoServices,
    }
    .to_string();
    assert_eq!(
        text,
        format!(
            r#"{}{escaped}: "services" must not be empty"#,
            "p".repeat(150)
        )
    );
    assert!(!has_control_characters(&text), "{text:?}");
    assert_eq!(
        read_error(&path, io::ErrorKind::NotFound).to_string(),
        format!("cannot read {}{escaped}: boom", "p".repeat(150))
    );
    assert_eq!(
        warning_message(Path::new(&path), "w"),
        format!("{}{escaped}: w", "p".repeat(150))
    );
}
