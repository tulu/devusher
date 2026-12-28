//! Health checks: URL-to-address parsing, the three kinds of check (TCP
//! connect, HTTP `GET`, Docker container state) and the polling thread.
//!
//! Every service is checked every 2 s, each on its own thread, so a slow
//! check never delays the others. A service that was up is reported down
//! after two failed polls in a row. No async runtime: plain threads, `std::net`
//! and a Docker daemon connection from `platform`.

use std::fmt;
use std::net::{Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::http;

/// How long a single TCP connect attempt may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
/// Delay between two polling rounds.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Connect timeout for `devusher --check`, which checks once and has no
/// second chance, so it waits longer than the polling thread.
pub const CHECK_ONCE_TIMEOUT: Duration = Duration::from_secs(1);
/// Timeout of an HTTP check without `timeout_ms`.
pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_millis(2000);
/// Timeout of a Docker check (connect, request and response).
pub const DOCKER_TIMEOUT: Duration = Duration::from_secs(1);

/// Result of a health check, as shown by the sidebar dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Up,
    Down,
    /// No check is configured for this service (grey dot).
    Unknown,
}

/// The result of one check of one service.
///
/// `health` drives the sidebar dot and `--check`. `reachable` drives the tab
/// (the "not loaded" page, loading when the service comes back, reload): an
/// HTTP server answering 503 is unhealthy but its page can still be shown.
/// Both are equal except for HTTP checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub health: Status,
    pub reachable: Status,
}

impl Outcome {
    /// An outcome whose health and reachability are both `status`.
    pub fn same(status: Status) -> Outcome {
        Outcome {
            health: status,
            reachable: status,
        }
    }

    /// Both up when `up`, both down otherwise.
    fn from_up(up: bool) -> Outcome {
        Outcome::same(if up { Status::Up } else { Status::Down })
    }
}

/// What the health thread reports: one entry per service, in config order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Debounced health, for the sidebar dots.
    pub dots: Vec<Status>,
    /// Debounced reachability, for the tabs.
    pub reach: Vec<Status>,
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

/// What the health thread does for one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// Up when a TCP connect succeeds.
    Tcp(Target),
    /// Up when `GET path` answers with a status below 500 within `timeout`.
    /// `path` is the request target, ready to send.
    Http {
        target: Target,
        path: String,
        timeout: Duration,
    },
    /// Up when the container is running (and healthy, if it has a
    /// healthcheck), asked to the Docker daemon.
    Docker { container: String },
}

impl Check {
    /// The name used by `--list` and in the config: `tcp`, `http` or `docker`.
    pub fn kind(&self) -> &'static str {
        match self {
            Check::Tcp(_) => "tcp",
            Check::Http { .. } => "http",
            Check::Docker { .. } => "docker",
        }
    }
}

/// What was checked, as shown by `--check`: `host:port`,
/// `http://host:port/path` or `docker:<container>`.
impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Check::Tcp(target) => write!(f, "{target}"),
            Check::Http { target, path, .. } => write!(f, "http://{target}{path}"),
            Check::Docker { container } => write!(f, "docker:{container}"),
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

/// Whether `url` starts with `https://` (any case).
pub fn is_https_url(url: &str) -> bool {
    strip_prefix_ignore_case(url, "https://").is_some()
}

/// The request target of an HTTP check: `path` when given, otherwise the path
/// and query of `url` (`/` when it has none). The fragment is dropped and
/// bytes outside visible ASCII are percent-encoded.
pub fn request_target(url: &str, path: Option<&str>) -> String {
    let raw = match path {
        Some(path) => path,
        None => {
            let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
            let start = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            &rest[start..]
        }
    };
    let raw = raw.split('#').next().unwrap_or_default();
    let mut target = String::with_capacity(raw.len() + 1);
    if !raw.starts_with('/') {
        target.push('/');
    }
    for byte in raw.bytes() {
        if byte.is_ascii_graphic() {
            target.push(char::from(byte));
        } else {
            target.push_str(&format!("%{byte:02X}"));
        }
    }
    target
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

/// Maps the status code of an HTTP check (`None` when no valid status line
/// came back: refused, timed out or malformed) to an outcome. Healthy below
/// 500; reachable whenever the server answered at all.
pub fn http_outcome(status: Option<u16>) -> Outcome {
    match status {
        Some(code) => Outcome {
            health: if code < 500 { Status::Up } else { Status::Down },
            reachable: Status::Up,
        },
        None => Outcome::same(Status::Down),
    }
}

/// Sends `GET path` to the first address of `target` that accepts a
/// connection and maps the answer with [`http_outcome`]. Only the status line
/// is read and redirects are not followed. Everything (connect, request,
/// status line) has to fit in `timeout`; each address may spend its share of
/// the time left on connecting (see [`connect_share`]).
pub fn check_http(target: &Target, path: &str, timeout: Duration) -> Outcome {
    http_outcome(http_status(target, path, timeout))
}

/// The status code of `GET path`, or `None` without a valid status line.
fn http_status(target: &Target, path: &str, timeout: Duration) -> Option<u16> {
    let deadline = Instant::now() + timeout;
    let addrs: Vec<SocketAddr> = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .ok()?
        .collect();
    let mut stream = addrs.iter().enumerate().find_map(|(index, addr)| {
        let left = deadline.saturating_duration_since(Instant::now());
        let share = connect_share(left, addrs.len() - index)?;
        TcpStream::connect_timeout(addr, share).ok()
    })?;
    let left = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())?;
    stream.set_read_timeout(Some(left)).ok()?;
    stream.set_write_timeout(Some(left)).ok()?;
    let host = target.to_string();
    http::get(&mut stream, &host, path, http::Until::StatusLine, deadline)
        .ok()
        .map(|response| response.status)
}

/// How long the next connect attempt of an HTTP check may take: an equal
/// share of the time `left` before the deadline among the `addresses` still
/// to try, this one included. A first address that fails slowly (Windows
/// takes about 2 s to refuse a loopback connection) then still leaves time
/// for the others, and the attempts together never take more than `left`.
/// `None` when no time is left.
fn connect_share(left: Duration, addresses: usize) -> Option<Duration> {
    left.checked_div(u32::try_from(addresses).unwrap_or(u32::MAX))
        .filter(|share| !share.is_zero())
}

/// Where the Docker daemon listens: a unix socket, or a Windows named pipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerEndpoint {
    Unix(PathBuf),
    /// A Win32 pipe path such as `\\.\pipe\docker_engine`.
    Pipe(String),
}

/// Endpoints to try, in order. `DOCKER_HOST` when set: `unix://` or
/// `npipe://` (the latter mapped from `npipe:////./pipe/NAME` to
/// `\\.\pipe\NAME`). An empty list means the daemon is unreachable:
/// `DOCKER_HOST` uses another scheme (`tcp://`, `ssh://`, ...), an empty
/// path, or an `npipe://` address that is not a local pipe. When
/// `DOCKER_HOST` is unset or empty, the platform defaults from
/// [`crate::platform::docker_default_endpoints`].
pub fn docker_endpoints(docker_host: Option<&str>, home: Option<&Path>) -> Vec<DockerEndpoint> {
    match docker_host.filter(|value| !value.is_empty()) {
        Some(value) => parse_docker_host(value).into_iter().collect(),
        None => crate::platform::docker_default_endpoints(home),
    }
}

fn parse_docker_host(value: &str) -> Option<DockerEndpoint> {
    if let Some(path) = value.strip_prefix("unix://") {
        return (!path.is_empty()).then(|| DockerEndpoint::Unix(PathBuf::from(path)));
    }
    if let Some(rest) = value.strip_prefix("npipe://") {
        return npipe_path(rest).map(DockerEndpoint::Pipe);
    }
    None
}

/// Maps the part of an `npipe://` URL after the scheme to a Win32 pipe path.
/// `npipe:////./pipe/NAME` leaves `//./pipe/NAME`, which becomes `\\.\pipe\NAME`.
fn npipe_path(rest: &str) -> Option<String> {
    if rest.is_empty() {
        return None;
    }
    let normalized = rest.replace('/', "\\");
    let name = normalized
        .strip_prefix(r"\\.\pipe\")
        .or_else(|| normalized.strip_prefix(r".\pipe\"))?;
    if name.is_empty() || name.contains('\\') {
        return None;
    }
    Some(format!(r"\\.\pipe\{name}"))
}

/// Maps a Docker `GET /containers/<name>/json` answer to a status: up when
/// `State.Running` is true, `State.Restarting` and `State.Paused` are not
/// true (missing counts as false) and `State.Health` is missing or `healthy`.
/// Any other status code (404 for an unknown container), a missing `State` or
/// invalid JSON is down.
pub fn docker_status(http_status: u16, body: &[u8]) -> Status {
    if http_status != 200 {
        return Status::Down;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return Status::Down;
    };
    let state = &value["State"];
    let is_true = |field: &str| state[field] == serde_json::Value::Bool(true);
    if !is_true("Running") || is_true("Restarting") || is_true("Paused") {
        return Status::Down;
    }
    match &state["Health"] {
        serde_json::Value::Null => Status::Up,
        health => match health["Status"].as_str() {
            // "none" is what the daemon reports for a container without a
            // healthcheck.
            Some("healthy" | "none") => Status::Up,
            _ => Status::Down,
        },
    }
}

/// Asks the Docker daemon (endpoints from [`docker_endpoints`] and the
/// environment) whether `container` is up. Never runs the `docker` command.
/// Tries each endpoint until one connects; the whole check (connect, request
/// and response) stays within [`DOCKER_TIMEOUT`].
pub fn check_docker(container: &str) -> Status {
    let docker_host = std::env::var("DOCKER_HOST").ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let endpoints = docker_endpoints(docker_host.as_deref(), home.as_deref());
    if endpoints.is_empty() {
        return Status::Down;
    }
    let deadline = Instant::now() + DOCKER_TIMEOUT;
    let mut stream = None;
    for endpoint in &endpoints {
        let Some(left) = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        else {
            return Status::Down;
        };
        if let Ok(connected) = crate::platform::connect_docker(endpoint, left) {
            stream = Some(connected);
            break;
        }
    }
    let Some(mut stream) = stream else {
        return Status::Down;
    };
    let path = format!("/containers/{container}/json");
    match http::get(&mut stream, "localhost", &path, http::Until::Body, deadline) {
        Ok(response) => docker_status(response.status, &response.body),
        Err(_) => Status::Down,
    }
}

/// Checks one service: `None` means "no check configured" (both unknown).
/// `timeout` is the TCP connect timeout; HTTP checks use their own timeout
/// and Docker checks `DOCKER_TIMEOUT`.
pub fn check_service(check: Option<&Check>, timeout: Duration) -> Outcome {
    match check {
        None => Outcome::same(Status::Unknown),
        Some(Check::Tcp(target)) => Outcome::from_up(check_tcp(target, timeout)),
        Some(Check::Http {
            target,
            path,
            timeout,
        }) => check_http(target, path, *timeout),
        Some(Check::Docker { container }) => Outcome::same(check_docker(container)),
    }
}

/// Checks every service once, one thread per service, so the whole round
/// takes about one timeout instead of one per service. Returns the health of
/// each service (what `--check` reports), in input order.
pub fn check_all(checks: &[Option<Check>], timeout: Duration) -> Vec<Status> {
    thread::scope(|scope| {
        let handles: Vec<_> = checks
            .iter()
            .map(|check| scope.spawn(move || check_service(check.as_ref(), timeout).health))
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
/// Every service with a check gets its own checker thread, which checks it,
/// waits `interval` and starts over, so a slow or hanging check only delays
/// itself. Health and reachability are debounced separately, each by its own
/// [`Debounce`], so a health flap never hides a reachable page. `on_change` is
/// called with the full [`Report`] for the first round and afterwards **only
/// when a reported health or reachability changes**. The first round waits at
/// most `interval` (at least `CONNECT_TIMEOUT`) for slow checks, which stay
/// unknown until they answer. `on_change` returns `false` when the receiver
/// is gone, which ends the thread (the checker threads end at their next
/// result).
pub fn spawn_health_thread<F>(
    checks: Vec<Option<Check>>,
    interval: Duration,
    mut on_change: F,
) -> thread::JoinHandle<()>
where
    F: FnMut(Report) -> bool + Send + 'static,
{
    thread::Builder::new()
        .name("devusher-health".to_string())
        .spawn(move || {
            let (sender, results) = mpsc::channel();
            let mut waiting: Vec<bool> = checks
                .iter()
                .enumerate()
                .map(|(index, check)| match check {
                    Some(check) => spawn_checker(index, check.clone(), interval, sender.clone()),
                    None => false,
                })
                .collect();
            drop(sender);

            let mut services = vec![ServiceDebounce::default(); checks.len()];
            let report = |services: &[ServiceDebounce]| Report {
                dots: services.iter().map(|s| s.health.status()).collect(),
                reach: services.iter().map(|s| s.reachable.status()).collect(),
            };
            let first_round_end = Instant::now() + interval.max(CONNECT_TIMEOUT);
            while waiting.contains(&true) {
                let Some(left) = first_round_end.checked_duration_since(Instant::now()) else {
                    break;
                };
                let Ok((index, outcome)) = results.recv_timeout(left) else {
                    break;
                };
                services[index].update(outcome);
                waiting[index] = false;
            }
            if !on_change(report(&services)) {
                return;
            }

            while let Ok((index, outcome)) = results.recv() {
                let mut changed = services[index].update(outcome);
                // Results that arrived together are reported together.
                while let Ok((index, outcome)) = results.try_recv() {
                    changed |= services[index].update(outcome);
                }
                if changed && !on_change(report(&services)) {
                    return;
                }
            }
        })
        .expect("the OS refused to spawn the health thread")
}

/// The two debouncers of one service: health (dot) and reachability (tab).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServiceDebounce {
    pub health: Debounce,
    pub reachable: Debounce,
}

impl ServiceDebounce {
    /// Feeds one raw outcome to both. Returns true if either reported status
    /// changed.
    pub fn update(&mut self, outcome: Outcome) -> bool {
        let health = self.health.update(outcome.health).is_some();
        let reachable = self.reachable.update(outcome.reachable).is_some();
        health || reachable
    }
}

/// Starts the thread that checks service `index` forever, sending each raw
/// outcome. It ends when the receiver is gone. Returns false if the OS refused
/// to start it (the service then stays unknown).
fn spawn_checker(
    index: usize,
    check: Check,
    interval: Duration,
    sender: mpsc::Sender<(usize, Outcome)>,
) -> bool {
    thread::Builder::new()
        .name(format!("devusher-check-{index}"))
        .spawn(move || loop {
            let raw = check_service(Some(&check), CONNECT_TIMEOUT);
            if sender.send((index, raw)).is_err() {
                return;
            }
            thread::sleep(interval);
        })
        .is_ok()
}

#[cfg(test)]
mod tests;
