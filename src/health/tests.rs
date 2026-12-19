use super::*;
use std::net::TcpListener;
use std::sync::mpsc;

fn addr(url: &str) -> Result<(String, u16), UrlError> {
    parse_url_address(url).map(|t| (t.host, t.port))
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
    assert_eq!(check_service(Some(&target), CONNECT_TIMEOUT), Status::Up);
}

#[test]
fn tcp_check_sees_a_closed_port() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let target = Target::new("127.0.0.1", port);
    assert!(!check_tcp(&target, Duration::from_millis(500)));
    assert_eq!(check_service(Some(&target), CONNECT_TIMEOUT), Status::Down);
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
    assert_eq!(check_service(None, CONNECT_TIMEOUT), Status::Unknown);
}

#[test]
fn check_all_keeps_the_input_order() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up = listener.local_addr().unwrap().port();
    let down = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let targets = vec![
        Some(Target::new("127.0.0.1", down)),
        None,
        Some(Target::new("127.0.0.1", up)),
    ];
    assert_eq!(
        check_all(&targets, CHECK_ONCE_TIMEOUT),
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
    let targets = vec![Some(Target::new("127.0.0.1", port)), None];

    let (tx, rx) = mpsc::channel();
    // Returning `false` models "the event loop is gone": the thread must end.
    let handle = spawn_health_thread(targets, Duration::from_millis(20), move |statuses| {
        let keep_going = statuses[0] != Status::Down;
        tx.send(statuses).is_ok() && keep_going
    });

    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first, vec![Status::Up, Status::Unknown]);

    // Nothing changes while the listener stays open: no second message.
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());

    drop(listener);
    let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(second, vec![Status::Down, Status::Unknown]);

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
