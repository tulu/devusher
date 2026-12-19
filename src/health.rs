//! Health checks: URL-to-address parsing, TCP probing and the polling thread.
//!
//! v0 only knows TCP connects (300 ms timeout, every 2 s). A service that was
//! up is reported down after two failed polls in a row. No async runtime:
//! plain threads and `std::net`.

use std::fmt;
use std::net::{Ipv6Addr, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::Duration;

/// How long a single TCP connect attempt may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
/// Delay between two polling rounds.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Connect timeout for `devusher --check`, which checks once and has no
/// second chance, so it waits longer than the polling thread.
pub const CHECK_ONCE_TIMEOUT: Duration = Duration::from_secs(1);

/// Result of a health check, as shown by the sidebar dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Up,
    Down,
    /// No check is configured for this service (grey dot).
    Unknown,
}

impl Status {
    /// The wire name used by `window.setStatus` in the sidebar.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Up => "up",
            Status::Down => "down",
            Status::Unknown => "unknown",
        }
    }
}

/// A host and port that a TCP check connects to.
///
/// IPv6 hosts are stored without brackets (`::1`, not `[::1]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: u16,
}

impl Target {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Target {
            host: host.into(),
            port,
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// Why a URL could not be turned into an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    /// The URL does not start with `http://` or `https://`.
    UnsupportedScheme,
    /// The host part is missing, empty or contains forbidden characters.
    InvalidHost,
    /// The port is not a number in 1..=65535.
    InvalidPort,
    /// The URL contains whitespace or control characters.
    InvalidCharacters,
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            UrlError::UnsupportedScheme => "only http:// and https:// URLs are supported",
            UrlError::InvalidHost => "the URL has no valid host",
            UrlError::InvalidPort => "the URL port must be a number between 1 and 65535",
            UrlError::InvalidCharacters => "the URL contains whitespace or control characters",
        };
        f.write_str(text)
    }
}

impl std::error::Error for UrlError {}

/// Extracts the host and port from an `http(s)` URL.
///
/// The port defaults to 80 for `http` and 443 for `https`. Userinfo, path,
/// query and fragment are ignored. The host is lowercased.
pub fn parse_url_address(url: &str) -> Result<Target, UrlError> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(UrlError::InvalidCharacters);
    }

    let (default_port, rest) = if let Some(rest) = strip_prefix_ignore_case(url, "http://") {
        (80, rest)
    } else if let Some(rest) = strip_prefix_ignore_case(url, "https://") {
        (443, rest)
    } else {
        return Err(UrlError::UnsupportedScheme);
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    // Userinfo (`user:pass@`) ends at the last `@` of the authority.
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);

    let (host, port_text) = if let Some(bracketed) = host_port.strip_prefix('[') {
        let (inside, after) = bracketed.split_once(']').ok_or(UrlError::InvalidHost)?;
        inside
            .parse::<Ipv6Addr>()
            .map_err(|_| UrlError::InvalidHost)?;
        let port_text = match after {
            "" => None,
            _ => Some(after.strip_prefix(':').ok_or(UrlError::InvalidHost)?),
        };
        (inside, port_text)
    } else {
        match host_port.split_once(':') {
            Some((host, port_text)) => (host, Some(port_text)),
            None => (host_port, None),
        }
    };

    if !is_valid_hostname(host, host_port.starts_with('[')) {
        return Err(UrlError::InvalidHost);
    }

    let port = match port_text {
        // `http://host:/` is valid and means "default port".
        None | Some("") => default_port,
        Some(text) => parse_port(text)?,
    };

    Ok(Target::new(host.to_ascii_lowercase(), port))
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

fn is_valid_hostname(host: &str, is_ipv6_literal: bool) -> bool {
    if host.is_empty() {
        return false;
    }
    if is_ipv6_literal {
        // Already validated as an `Ipv6Addr` by the caller.
        return true;
    }
    host.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

fn parse_port(text: &str) -> Result<u16, UrlError> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(UrlError::InvalidPort);
    }
    match text.parse::<u16>() {
        Ok(port) if port != 0 => Ok(port),
        _ => Err(UrlError::InvalidPort),
    }
}

/// Returns true if connecting to a TCP port can reach the target.
///
/// The host is resolved with `to_socket_addrs` and **every** address is tried,
/// because `localhost` may resolve to `::1`, `127.0.0.1` or both.
pub fn check_tcp(target: &Target, timeout: Duration) -> bool {
    let Ok(addrs) = (target.host.as_str(), target.port).to_socket_addrs() else {
        return false;
    };
    addrs
        .into_iter()
        .any(|addr| TcpStream::connect_timeout(&addr, timeout).is_ok())
}

/// Checks one service: `None` means "no check configured".
pub fn check_service(target: Option<&Target>, timeout: Duration) -> Status {
    match target {
        None => Status::Unknown,
        Some(target) if check_tcp(target, timeout) => Status::Up,
        Some(_) => Status::Down,
    }
}

/// Checks every target once, one thread per target, so the whole round takes
/// about one `timeout` instead of one per target. Results are in input order.
pub fn check_all(targets: &[Option<Target>], timeout: Duration) -> Vec<Status> {
    thread::scope(|scope| {
        let handles: Vec<_> = targets
            .iter()
            .map(|target| scope.spawn(move || check_service(target.as_ref(), timeout)))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("a check thread panicked"))
            .collect()
    })
}

/// Consecutive failed polls needed before a service that was up is reported
/// down, so one slow connect does not flip a dot (and a tab) to down.
pub const DOWN_AFTER_FAILURES: u8 = 2;

/// Turns raw check results for one service into the reported status.
///
/// `Up -> Down` is reported after `DOWN_AFTER_FAILURES` consecutive failures;
/// every other change (including the first result, `Unknown -> Down`, and
/// `Down -> Up`) is reported at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Debounce {
    reported: Status,
    failures: u8,
}

impl Default for Debounce {
    fn default() -> Self {
        Debounce::new()
    }
}

impl Debounce {
    pub fn new() -> Self {
        Debounce {
            reported: Status::Unknown,
            failures: 0,
        }
    }

    /// The status currently reported for this service.
    pub fn status(&self) -> Status {
        self.reported
    }

    /// Feeds one raw result. Returns the new reported status if it changed.
    pub fn update(&mut self, raw: Status) -> Option<Status> {
        if raw == Status::Down && self.reported == Status::Up {
            self.failures = self.failures.saturating_add(1);
            if self.failures < DOWN_AFTER_FAILURES {
                return None;
            }
        }
        self.failures = 0;
        if raw == self.reported {
            return None;
        }
        self.reported = raw;
        Some(raw)
    }
}

/// Starts the health thread.
///
/// It checks every target once per `interval`, debounced by [`Debounce`].
/// `on_change` is called with the full status list (one entry per target, in
/// order) for the first round and afterwards **only when a reported status
/// changes**. It returns `false` when the receiver is gone, which ends the
/// thread.
pub fn spawn_health_thread<F>(
    targets: Vec<Option<Target>>,
    interval: Duration,
    mut on_change: F,
) -> thread::JoinHandle<()>
where
    F: FnMut(Vec<Status>) -> bool + Send + 'static,
{
    thread::Builder::new()
        .name("devusher-health".to_string())
        .spawn(move || {
            let mut services = vec![Debounce::new(); targets.len()];
            let mut first_round = true;
            loop {
                let mut changed = first_round;
                for (target, service) in targets.iter().zip(&mut services) {
                    let raw = check_service(target.as_ref(), CONNECT_TIMEOUT);
                    changed |= service.update(raw).is_some();
                }
                if changed {
                    if !on_change(services.iter().map(Debounce::status).collect()) {
                        return;
                    }
                    first_round = false;
                }
                thread::sleep(interval);
            }
        })
        .expect("the OS refused to spawn the health thread")
}

#[cfg(test)]
mod tests;
