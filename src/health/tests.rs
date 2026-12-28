use super::*;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

fn addr(url: &str) -> Result<(String, u16), UrlError> {
    parse_url_address(url).map(|t| (t.host, t.port))
}

/// `health`/`reachable` pairs.
const UP_UP: Outcome = Outcome {
    health: Status::Up,
    reachable: Status::Up,
};
const DOWN_UP: Outcome = Outcome {
    health: Status::Down,
    reachable: Status::Up,
};
const DOWN_DOWN: Outcome = Outcome {
    health: Status::Down,
    reachable: Status::Down,
};

fn tcp(host: &str, port: u16) -> Check {
    Check::Tcp(Target::new(host, port))
}

fn http_check(port: u16, path: &str, timeout_ms: u64) -> Check {
    Check::Http {
        target: Target::new("127.0.0.1", port),
        path: path.to_string(),
        timeout: Duration::from_millis(timeout_ms),
    }
}

/// A one-thread HTTP server on 127.0.0.1 that answers every request with
/// `response` and records the request lines.
fn serve(response: &str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let response = response.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            // The whole head is read, so closing does not reset the connection.
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            log.lock().unwrap().push(first.trim_end().to_string());
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (port, seen)
}

#[test]
fn http_defaults_to_port_80() {
    assert_eq!(addr("http://localhost"), Ok(("localhost".into(), 80)));
}

#[test]
fn https_defaults_to_port_443() {
    assert_eq!(addr("https://localhost"), Ok(("localhost".into(), 443)));
}

#[test]
fn explicit_port_wins() {
    assert_eq!(
        addr("http://localhost:3001"),
        Ok(("localhost".into(), 3001))
    );
    assert_eq!(
        addr("https://localhost:8443"),
        Ok(("localhost".into(), 8443))
    );
}

#[test]
fn path_query_and_fragment_are_ignored() {
    assert_eq!(
        addr("http://localhost:3001/a/b"),
        Ok(("localhost".into(), 3001))
    );
    assert_eq!(
        addr("http://localhost:3001?x=1"),
        Ok(("localhost".into(), 3001))
    );
    assert_eq!(
        addr("http://localhost:3001#top"),
        Ok(("localhost".into(), 3001))
    );
    assert_eq!(
        addr("https://example.com/p?q=a:b#c"),
        Ok(("example.com".into(), 443))
    );
}

#[test]
fn scheme_and_host_are_case_insensitive() {
    assert_eq!(addr("HTTP://LocalHost:81"), Ok(("localhost".into(), 81)));
}

#[test]
fn userinfo_is_ignored() {
    assert_eq!(
        addr("http://user:pa:ss@localhost:9000/"),
        Ok(("localhost".into(), 9000))
    );
}

#[test]
fn ipv4_and_ipv6_literals() {
    assert_eq!(
        addr("http://127.0.0.1:8025"),
        Ok(("127.0.0.1".into(), 8025))
    );
    assert_eq!(addr("http://[::1]:3000/x"), Ok(("::1".into(), 3000)));
    assert_eq!(addr("https://[::1]"), Ok(("::1".into(), 443)));
}

#[test]
fn empty_port_means_default() {
    assert_eq!(addr("http://localhost:/"), Ok(("localhost".into(), 80)));
}

#[test]
fn rejects_other_schemes() {
    assert_eq!(addr("ftp://localhost"), Err(UrlError::UnsupportedScheme));
    assert_eq!(addr("file:///etc/passwd"), Err(UrlError::UnsupportedScheme));
    assert_eq!(
        addr("javascript:alert(1)"),
        Err(UrlError::UnsupportedScheme)
    );
    assert_eq!(addr("localhost:3000"), Err(UrlError::UnsupportedScheme));
    assert_eq!(addr("http:localhost"), Err(UrlError::UnsupportedScheme));
    assert_eq!(addr(""), Err(UrlError::UnsupportedScheme));
}

#[test]
fn rejects_bad_hosts() {
    assert_eq!(addr("http://"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http:///path"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http://:3000"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http://[::1"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http://[nope]:80"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http://[::1]x"), Err(UrlError::InvalidHost));
    assert_eq!(addr("http://a b"), Err(UrlError::InvalidCharacters));
    assert_eq!(addr("http://a<b>"), Err(UrlError::InvalidHost));
}

#[test]
fn rejects_bad_ports() {
    assert_eq!(addr("http://localhost:0"), Err(UrlError::InvalidPort));
    assert_eq!(addr("http://localhost:65536"), Err(UrlError::InvalidPort));
    assert_eq!(addr("http://localhost:abc"), Err(UrlError::InvalidPort));
    assert_eq!(addr("http://localhost:-1"), Err(UrlError::InvalidPort));
    assert_eq!(addr("http://localhost:+80"), Err(UrlError::InvalidPort));
}

#[test]
fn rejects_whitespace_and_control_characters() {
    assert_eq!(addr(" http://localhost"), Err(UrlError::InvalidCharacters));
    assert_eq!(addr("http://localhost\n"), Err(UrlError::InvalidCharacters));
    assert_eq!(addr("http://local\0host"), Err(UrlError::InvalidCharacters));
}

#[test]
fn target_display_brackets_ipv6() {
    assert_eq!(Target::new("localhost", 80).to_string(), "localhost:80");
    assert_eq!(Target::new("::1", 80).to_string(), "[::1]:80");
}

#[test]
fn tcp_check_sees_an_open_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let target = Target::new("127.0.0.1", port);
    assert!(check_tcp(&target, Duration::from_millis(500)));
    assert_eq!(
        check_service(Some(&Check::Tcp(target)), CONNECT_TIMEOUT),
        UP_UP
    );
}

#[test]
fn tcp_check_sees_a_closed_port() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let target = Target::new("127.0.0.1", port);
    assert!(!check_tcp(&target, Duration::from_millis(500)));
    assert_eq!(
        check_service(Some(&Check::Tcp(target)), CONNECT_TIMEOUT),
        DOWN_DOWN
    );
}

#[test]
fn tcp_check_tries_every_resolved_address() {
    // `localhost` may resolve to `::1` first; the listener is on IPv4 only.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(check_tcp(
        &Target::new("localhost", port),
        Duration::from_millis(500)
    ));
}

#[test]
fn no_target_means_unknown() {
    assert_eq!(
        check_service(None, CONNECT_TIMEOUT),
        Outcome {
            health: Status::Unknown,
            reachable: Status::Unknown
        }
    );
}

#[test]
fn check_all_keeps_the_input_order() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up = listener.local_addr().unwrap().port();
    let down = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let checks = vec![
        Some(tcp("127.0.0.1", down)),
        None,
        Some(tcp("127.0.0.1", up)),
    ];
    assert_eq!(
        check_all(&checks, CHECK_ONCE_TIMEOUT),
        vec![Status::Down, Status::Unknown, Status::Up]
    );
    assert_eq!(check_all(&[], CHECK_ONCE_TIMEOUT), vec![]);
}

#[test]
fn status_wire_names() {
    assert_eq!(Status::Up.as_str(), "up");
    assert_eq!(Status::Down.as_str(), "down");
    assert_eq!(Status::Unknown.as_str(), "unknown");
}

#[test]
fn health_thread_reports_changes_only_and_stops_when_callback_returns_false() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let checks = vec![Some(tcp("127.0.0.1", port)), None];

    let (tx, rx) = mpsc::channel();
    // Returning `false` models "the event loop is gone": the thread must end.
    let handle = spawn_health_thread(checks, Duration::from_millis(20), move |report| {
        let keep_going = report.dots[0] != Status::Down;
        tx.send(report).is_ok() && keep_going
    });

    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first.dots, vec![Status::Up, Status::Unknown]);
    assert_eq!(first.reach, first.dots);

    // Nothing changes while the listener stays open: no second message.
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());

    drop(listener);
    let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(second.dots, vec![Status::Down, Status::Unknown]);
    assert_eq!(second.reach, second.dots);

    // The callback returned `false` for the "down" report, so the thread ends.
    handle.join().unwrap();
}

fn debounce_at(status: Status) -> Debounce {
    let mut debounce = Debounce::new();
    debounce.update(status);
    assert_eq!(debounce.status(), status);
    debounce
}

#[test]
fn a_single_failure_after_up_is_not_reported() {
    let mut debounce = debounce_at(Status::Up);
    assert_eq!(debounce.update(Status::Down), None);
    assert_eq!(debounce.status(), Status::Up);
}

#[test]
fn two_failures_in_a_row_after_up_report_down() {
    let mut debounce = debounce_at(Status::Up);
    assert_eq!(debounce.update(Status::Down), None);
    assert_eq!(debounce.update(Status::Down), Some(Status::Down));
    assert_eq!(debounce.status(), Status::Down);
}

#[test]
fn a_failure_then_a_success_reports_nothing() {
    let mut debounce = debounce_at(Status::Up);
    assert_eq!(debounce.update(Status::Down), None);
    assert_eq!(debounce.update(Status::Up), None);
    // The failure count starts over: one more failure is still not enough.
    assert_eq!(debounce.update(Status::Down), None);
    assert_eq!(debounce.status(), Status::Up);
}

#[test]
fn the_first_failure_from_unknown_reports_down_at_once() {
    let mut debounce = Debounce::new();
    assert_eq!(debounce.status(), Status::Unknown);
    assert_eq!(debounce.update(Status::Down), Some(Status::Down));
}

#[test]
fn down_stays_down_without_new_reports() {
    let mut debounce = debounce_at(Status::Down);
    for _ in 0..5 {
        assert_eq!(debounce.update(Status::Down), None);
    }
    assert_eq!(debounce.status(), Status::Down);
}

#[test]
fn down_to_up_is_reported_at_once() {
    let mut debounce = debounce_at(Status::Down);
    assert_eq!(debounce.update(Status::Up), Some(Status::Up));
}

#[test]
fn the_first_success_and_no_check_are_reported_as_is() {
    assert_eq!(Debounce::new().update(Status::Up), Some(Status::Up));
    assert_eq!(Debounce::new().update(Status::Unknown), None);
}

#[test]
fn request_target_from_the_url() {
    assert_eq!(request_target("http://localhost:3000", None), "/");
    assert_eq!(request_target("http://localhost:3000/", None), "/");
    assert_eq!(
        request_target("http://localhost:3000/app/x", None),
        "/app/x"
    );
    assert_eq!(
        request_target("http://localhost:3000/app?x=1&y=2", None),
        "/app?x=1&y=2"
    );
    assert_eq!(request_target("http://localhost:3000?x=1", None), "/?x=1");
    assert_eq!(request_target("http://localhost:3000/a#top", None), "/a");
    assert_eq!(request_target("http://localhost:3000#top", None), "/");
    assert_eq!(request_target("http://[::1]:3000/v6", None), "/v6");
    assert_eq!(
        request_target("http://user:pw@localhost:1/private", None),
        "/private"
    );
}

#[test]
fn request_target_path_replaces_the_url_path_and_query() {
    assert_eq!(
        request_target("http://localhost:3000/app?x=1", Some("/health")),
        "/health"
    );
    assert_eq!(
        request_target("http://localhost:3000", Some("/health?full=1#frag")),
        "/health?full=1"
    );
}

#[test]
fn request_target_percent_encodes_non_ascii() {
    assert_eq!(request_target("http://localhost/café", None), "/caf%C3%A9");
    assert_eq!(request_target("http://localhost", Some("/ñ")), "/%C3%B1");
    assert_eq!(request_target("http://localhost", Some("/a%20b")), "/a%20b");
}

#[test]
fn https_urls() {
    assert!(is_https_url("https://localhost"));
    assert!(is_https_url("HTTPS://localhost"));
    assert!(!is_https_url("http://localhost"));
    assert!(!is_https_url("httpsx://localhost"));
}

#[test]
fn check_kinds_and_descriptions() {
    let tcp_v6 = tcp("::1", 5432);
    let http = Check::Http {
        target: Target::new("localhost", 3000),
        path: "/health".into(),
        timeout: DEFAULT_HTTP_TIMEOUT,
    };
    let http_v6 = Check::Http {
        target: Target::new("::1", 80),
        path: "/".into(),
        timeout: DEFAULT_HTTP_TIMEOUT,
    };
    let docker = Check::Docker {
        container: "web".into(),
    };
    assert_eq!(tcp_v6.kind(), "tcp");
    assert_eq!(http.kind(), "http");
    assert_eq!(docker.kind(), "docker");
    assert_eq!(tcp_v6.to_string(), "[::1]:5432");
    assert_eq!(http.to_string(), "http://localhost:3000/health");
    assert_eq!(http_v6.to_string(), "http://[::1]:80/");
    assert_eq!(docker.to_string(), "docker:web");
}

#[test]
fn http_outcome_mapping() {
    assert_eq!(http_outcome(Some(200)), UP_UP);
    assert_eq!(http_outcome(Some(404)), UP_UP);
    assert_eq!(http_outcome(Some(499)), UP_UP);
    assert_eq!(http_outcome(Some(500)), DOWN_UP);
    assert_eq!(http_outcome(Some(503)), DOWN_UP);
    assert_eq!(http_outcome(None), DOWN_DOWN);
}

#[test]
fn http_check_outcomes_for_health_and_reachability() {
    for (response, expected) in [
        ("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", UP_UP),
        ("HTTP/1.1 204 No Content\r\n\r\n", UP_UP),
        ("HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\n\r\n", UP_UP),
        ("HTTP/1.1 404 Not Found\r\n\r\n", UP_UP),
        ("HTTP/1.0 499 Client\r\n\r\n", UP_UP),
        ("HTTP/1.1 500 Internal Server Error\r\n\r\n", DOWN_UP),
        ("HTTP/1.1 503 Service Unavailable\r\n\r\n", DOWN_UP),
        ("not http at all\r\n\r\n", DOWN_DOWN),
        ("\u{0}\u{1}garbage\u{7f}", DOWN_DOWN),
        ("", DOWN_DOWN),
    ] {
        let (port, seen) = serve(response);
        let check = http_check(port, "/health?x=1", 1000);
        assert_eq!(
            check_service(Some(&check), CONNECT_TIMEOUT),
            expected,
            "{response:?}"
        );
        assert_eq!(*seen.lock().unwrap(), ["GET /health?x=1 HTTP/1.1"]);
    }
}

#[test]
fn http_check_redirects_are_not_followed() {
    let (target_port, followed) = serve("HTTP/1.1 500 Oops\r\n\r\n");
    let (port, _) = serve(&format!(
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{target_port}/\r\n\r\n"
    ));
    assert_eq!(
        check_http(&Target::new("127.0.0.1", port), "/", Duration::from_secs(1)),
        UP_UP
    );
    assert!(followed.lock().unwrap().is_empty());
}

#[test]
fn http_check_refused_is_down_and_unreachable() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert_eq!(
        check_service(Some(&http_check(port, "/", 1000)), CONNECT_TIMEOUT),
        DOWN_DOWN
    );
}

#[test]
fn http_check_that_never_answers_times_out() {
    // Accepted by the OS (backlog) but never answered.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let start = Instant::now();
    assert_eq!(
        check_service(Some(&http_check(port, "/", 150)), CONNECT_TIMEOUT),
        DOWN_DOWN
    );
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(140), "{took:?}");
    assert!(took < Duration::from_millis(1000), "{took:?}");
}

#[test]
fn http_check_tries_every_resolved_address() {
    // `localhost` may resolve to `::1` first; the server is on IPv4 only.
    let (port, _) = serve("HTTP/1.1 200 OK\r\n\r\n");
    assert_eq!(
        check_http(&Target::new("localhost", port), "/", Duration::from_secs(1)),
        UP_UP
    );
}

#[test]
fn a_single_address_gets_all_the_time_left() {
    let ms = Duration::from_millis;
    assert_eq!(connect_share(ms(2000), 1), Some(ms(2000)));
    assert_eq!(connect_share(ms(1), 1), Some(ms(1)));
}

#[test]
fn two_addresses_share_the_time_left() {
    let ms = Duration::from_millis;
    // `::1` then `127.0.0.1` with the default 2 s.
    assert_eq!(connect_share(ms(2000), 2), Some(ms(1000)));
    // The first attempt used up its share: the second gets the rest.
    assert_eq!(connect_share(ms(1000), 1), Some(ms(1000)));
    // The first attempt was refused at once: the second gets almost all.
    assert_eq!(connect_share(ms(1999), 1), Some(ms(1999)));
    assert_eq!(connect_share(ms(3000), 3), Some(ms(1000)));
}

#[test]
fn no_time_left_means_no_attempt() {
    assert_eq!(connect_share(Duration::ZERO, 1), None);
    assert_eq!(connect_share(Duration::ZERO, 2), None);
    // Less than a nanosecond each.
    assert_eq!(connect_share(Duration::from_nanos(1), 2), None);
    assert_eq!(connect_share(Duration::from_secs(1), 0), None);
}

#[test]
fn connect_shares_never_exceed_the_total() {
    let total = Duration::from_millis(2000);
    for addresses in 1..=6 {
        // Each attempt uses its whole share (the worst case), then half of it.
        for used in [1, 2] {
            let mut left = total;
            let mut spent = Duration::ZERO;
            for index in 0..addresses {
                let Some(share) = connect_share(left, addresses - index) else {
                    break;
                };
                assert!(share <= left, "{addresses} {used}: {share:?} > {left:?}");
                let took = share / used;
                spent += took;
                left -= took;
            }
            assert!(spent <= total, "{addresses} {used}: {spent:?}");
            if used == 1 {
                // Every address got an equal share and the budget is used up.
                assert_eq!(spent, total, "{addresses}");
            }
        }
    }
}

#[test]
fn a_hanging_check_does_not_delay_the_others() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let silent_port = silent.local_addr().unwrap().port();
    let open = TcpListener::bind("127.0.0.1:0").unwrap();
    let open_port = open.local_addr().unwrap().port();
    let checks = vec![
        Some(http_check(silent_port, "/", 30_000)),
        Some(tcp("127.0.0.1", open_port)),
    ];

    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    let _handle = spawn_health_thread(checks, Duration::from_millis(20), move |report| {
        tx.send(report.dots).is_ok()
    });

    // The first round does not wait for the hanging check...
    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first, vec![Status::Unknown, Status::Up]);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );

    // ...and later changes of the other services are still reported.
    drop(open);
    let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(second, vec![Status::Unknown, Status::Down]);
    drop(silent);
}

#[test]
fn docker_endpoint_resolution() {
    let home = std::env::temp_dir().join(format!("devusher-docker-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);

    assert_eq!(
        docker_endpoints(Some("unix:///tmp/d.sock"), Some(&home)),
        vec![DockerEndpoint::Unix(PathBuf::from("/tmp/d.sock"))]
    );
    assert_eq!(
        docker_endpoints(Some("npipe:////./pipe/acme"), Some(&home)),
        vec![DockerEndpoint::Pipe(r"\\.\pipe\acme".to_string())]
    );
    assert_eq!(
        docker_endpoints(Some(r"npipe://\\.\pipe\web"), Some(&home)),
        vec![DockerEndpoint::Pipe(r"\\.\pipe\web".to_string())]
    );
    for value in [
        "tcp://127.0.0.1:2375",
        "ssh://me@host",
        "unix://",
        "npipe://",
        "npipe:////./pipe/",
        "npipe:////./pipe/acme/extra",
        "/var/run/docker.sock",
    ] {
        assert_eq!(
            docker_endpoints(Some(value), Some(&home)),
            Vec::<DockerEndpoint>::new(),
            "{value}"
        );
    }

    // Both default lists are pure enough to assert on every OS.
    assert_eq!(
        crate::platform::docker::windows_defaults(),
        vec![
            DockerEndpoint::Pipe(r"\\.\pipe\dockerDesktopLinuxEngine".to_string()),
            DockerEndpoint::Pipe(r"\\.\pipe\docker_engine".to_string()),
        ]
    );
    assert_eq!(
        crate::platform::docker::unix_defaults(None),
        vec![DockerEndpoint::Unix(PathBuf::from("/var/run/docker.sock"))]
    );

    #[cfg(not(windows))]
    {
        let desktop = home.join(".docker/run/docker.sock");
        let default = vec![DockerEndpoint::Unix(PathBuf::from("/var/run/docker.sock"))];
        assert_eq!(docker_endpoints(None, Some(&home)), default);
        assert_eq!(docker_endpoints(Some(""), Some(&home)), default);
        assert_eq!(docker_endpoints(None, None), default);
        fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        fs::write(&desktop, "").unwrap();
        assert_eq!(
            docker_endpoints(None, Some(&home)),
            vec![DockerEndpoint::Unix(desktop.clone())]
        );
        assert_eq!(
            docker_endpoints(Some("unix:///tmp/d.sock"), Some(&home)),
            vec![DockerEndpoint::Unix(PathBuf::from("/tmp/d.sock"))]
        );
        fs::remove_dir_all(&home).unwrap();
    }
    #[cfg(windows)]
    {
        let pipes = crate::platform::docker::windows_defaults();
        assert_eq!(docker_endpoints(None, Some(&home)), pipes);
        assert_eq!(docker_endpoints(Some(""), Some(&home)), pipes);
        assert_eq!(docker_endpoints(None, None), pipes);
    }
}

#[test]
fn docker_json_mapping() {
    let cases = [
        (
            r#"{"State":{"Status":"running","Running":true}}"#,
            Status::Up,
        ),
        (
            r#"{"State":{"Running":true,"Health":{"Status":"healthy"}}}"#,
            Status::Up,
        ),
        (
            r#"{"State":{"Running":true,"Health":{"Status":"none"}}}"#,
            Status::Up,
        ),
        (r#"{"State":{"Running":true,"Health":null}}"#, Status::Up),
        (
            r#"{"State":{"Running":true,"Health":{"Status":"starting"}}}"#,
            Status::Down,
        ),
        (
            r#"{"State":{"Running":true,"Health":{"Status":"unhealthy"}}}"#,
            Status::Down,
        ),
        (r#"{"State":{"Running":true,"Health":{}}}"#, Status::Down),
        (
            r#"{"State":{"Status":"exited","Running":false,"ExitCode":0}}"#,
            Status::Down,
        ),
        (r#"{"State":{"Status":"running"}}"#, Status::Down),
        (r#"{"State":{"Running":"true"}}"#, Status::Down),
        (r#"{"Name":"/web"}"#, Status::Down),
        (r#"{"State":null}"#, Status::Down),
        (r#"[]"#, Status::Down),
        ("not json", Status::Down),
        ("", Status::Down),
    ];
    for (body, expected) in cases {
        assert_eq!(docker_status(200, body.as_bytes()), expected, "{body}");
    }
}

#[test]
fn docker_restarting_and_paused_are_down() {
    let cases = [
        (r#"{"State":{"Running":true}}"#, Status::Up),
        (
            r#"{"State":{"Running":true,"Restarting":true}}"#,
            Status::Down,
        ),
        (r#"{"State":{"Running":true,"Paused":true}}"#, Status::Down),
        (r#"{"State":{"Running":true,"Paused":false}}"#, Status::Up),
        (
            r#"{"State":{"Running":true,"Paused":false,"Restarting":false}}"#,
            Status::Up,
        ),
        (
            r#"{"State":{"Status":"paused","Running":true,"Paused":true,"Restarting":false}}"#,
            Status::Down,
        ),
        (
            r#"{"State":{"Running":true,"Restarting":true,"Health":{"Status":"healthy"}}}"#,
            Status::Down,
        ),
        (
            r#"{"State":{"Running":true,"Paused":false,"Health":{"Status":"unhealthy"}}}"#,
            Status::Down,
        ),
        // Only a JSON `true` counts.
        (
            r#"{"State":{"Running":true,"Paused":"true","Restarting":1}}"#,
            Status::Up,
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(docker_status(200, body.as_bytes()), expected, "{body}");
    }
}

#[test]
fn reach_is_debounced_independently_of_health() {
    let mut service = ServiceDebounce::default();
    assert!(service.update(UP_UP));
    // Health flaps (503, 200, 503, 503...) while the server keeps answering.
    for outcome in [DOWN_UP, UP_UP, DOWN_UP, DOWN_UP, DOWN_UP, UP_UP] {
        service.update(outcome);
        assert_eq!(service.reachable.status(), Status::Up, "{outcome:?}");
    }
    // Two unhealthy polls in a row turned the dot red on the way.
    let mut dots = ServiceDebounce::default();
    dots.update(UP_UP);
    dots.update(DOWN_UP);
    assert_eq!(dots.health.status(), Status::Up);
    assert!(dots.update(DOWN_UP));
    assert_eq!(dots.health.status(), Status::Down);
    assert_eq!(dots.reachable.status(), Status::Up);

    // One missed poll does not make a reachable service unreachable.
    let mut missed = ServiceDebounce::default();
    missed.update(UP_UP);
    assert!(!missed.update(DOWN_DOWN));
    assert_eq!(missed.reachable.status(), Status::Up);
    assert!(missed.update(DOWN_DOWN));
    assert_eq!(missed.reachable.status(), Status::Down);
}

#[test]
fn health_thread_reports_an_unhealthy_but_reachable_server() {
    let (port, _) = serve("HTTP/1.1 503 Service Unavailable\r\n\r\n");
    let checks = vec![Some(http_check(port, "/health", 1000)), None];
    let (tx, rx) = mpsc::channel();
    let _handle = spawn_health_thread(checks, Duration::from_millis(20), move |report| {
        tx.send(report).is_ok()
    });
    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        first,
        Report {
            dots: vec![Status::Down, Status::Unknown],
            reach: vec![Status::Up, Status::Unknown],
        }
    );
    // Steady 503s change nothing.
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn docker_non_200_answers_are_down() {
    let running = br#"{"State":{"Running":true}}"#;
    for status in [404, 500, 301, 204] {
        assert_eq!(docker_status(status, running), Status::Down, "{status}");
    }
}

/// Not a check: prints what `http_check_tries_every_resolved_address` relies
/// on (how `localhost` resolves, how long connecting to each address takes,
/// how long a refused connection takes), to compare a platform where it fails
/// with one where it passes. Asserts nothing. Run with
/// `cargo test --bin devusher localhost_diagnostic -- --ignored --nocapture`.
#[test]
#[ignore = "diagnostic: run with --ignored --nocapture"]
fn localhost_diagnostic() {
    fn connect(label: &str, addr: std::net::SocketAddr, timeout: Duration) {
        let start = Instant::now();
        let result = match TcpStream::connect_timeout(&addr, timeout) {
            Ok(_) => "connected".to_string(),
            Err(err) => format!(
                "{:?} (os error {:?}): {err}",
                err.kind(),
                err.raw_os_error()
            ),
        };
        println!(
            "  {label} {addr} within {timeout:?}: {result} after {:?}",
            start.elapsed()
        );
    }
    fn timed<T: fmt::Debug>(label: &str, f: impl FnOnce() -> T) {
        let start = Instant::now();
        let result = f();
        println!("  {label}: {result:?} after {:?}", start.elapsed());
    }

    let (port, seen) = serve("HTTP/1.1 200 OK\r\n\r\n");
    let closed = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|addr| addr.port())
        .unwrap_or(1);
    println!("server on 127.0.0.1:{port} (IPv4 only); closed port {closed}");

    println!("IPv6 loopback:");
    timed("bind [::1]:0", || {
        TcpListener::bind("[::1]:0").and_then(|listener| listener.local_addr())
    });

    println!("(\"localhost\", {port}).to_socket_addrs(), in order:");
    let resolved: Vec<std::net::SocketAddr> = match ("localhost", port).to_socket_addrs() {
        Ok(addrs) => addrs.collect(),
        Err(err) => {
            println!("  error: {err}");
            Vec::new()
        }
    };
    for addr in &resolved {
        println!("  {addr}");
    }

    println!("connect_timeout to each resolved address:");
    for addr in &resolved {
        connect("resolved", *addr, Duration::from_secs(5));
    }
    println!("connect_timeout to both loopbacks explicitly:");
    for host in ["127.0.0.1", "::1"] {
        let ip: std::net::IpAddr = host.parse().unwrap();
        connect("server port", (ip, port).into(), Duration::from_secs(5));
        connect("closed port", (ip, closed).into(), Duration::from_secs(5));
    }
    println!("blocking connect (no timeout) to [::1] on the server port:");
    timed("TcpStream::connect", || {
        TcpStream::connect(("::1", port)).map(|_| "connected")
    });

    println!("the checks themselves:");
    timed("check_tcp localhost, 500ms per address", || {
        check_tcp(&Target::new("localhost", port), Duration::from_millis(500))
    });
    for timeout in [
        Duration::from_secs(1),
        DEFAULT_HTTP_TIMEOUT,
        Duration::from_secs(3),
    ] {
        timed(
            &format!("check_http localhost, {timeout:?} in total"),
            || check_http(&Target::new("localhost", port), "/", timeout),
        );
    }
    timed("check_http 127.0.0.1, 1s in total", || {
        check_http(&Target::new("127.0.0.1", port), "/", Duration::from_secs(1))
    });
    println!("requests the server saw: {:?}", seen.lock().unwrap());
}
