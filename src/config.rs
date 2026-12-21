//! Parsing and validation of `devusher.json`.
//!
//! Everything here is pure (no GUI, no network) so it is unit tested.

mod discover;
mod json;

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::health::{
    is_https_url, parse_url_address, request_target, Check, Target, UrlError, DEFAULT_HTTP_TIMEOUT,
};
use crate::text::{has_control_characters, sanitize, sanitize_path};
pub use discover::{discover_on_disk, Discovery};
use json::Json;

/// Default config file, relative to the working directory.
pub const DEFAULT_CONFIG_PATH: &str = "./devusher.json";

/// Second line of the missing-config message, indented.
const MISSING_CONFIG_HINT: &str =
    "Create one (see the README) or pass a path: devusher path/to/devusher.json";

/// Accepted range of `timeout_ms`, in milliseconds.
pub const TIMEOUT_MS_RANGE: std::ops::RangeInclusive<i64> = 100..=30_000;

/// Every field a service may have, as documented in docs/configuration.md.
pub const SERVICE_FIELDS: [&str; 8] = [
    "name",
    "group",
    "url",
    "tcp",
    "check",
    "path",
    "timeout_ms",
    "container",
];

/// A validated service, ready to be shown and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// Sidebar group as written in the config. Use `group_name` to read it.
    pub group: Option<String>,
    /// A service with a `url` gets a tab.
    pub url: Option<String>,
    /// The `tcp` port as written in the config, even when `check: "none"` ignores it.
    pub tcp: Option<u16>,
    /// What the health thread does. `None` means "no check" (grey dot).
    pub health: Option<Check>,
}

impl Service {
    pub fn has_tab(&self) -> bool {
        self.url.is_some()
    }

    /// The group, trimmed. `None` when it is missing, empty or only
    /// whitespace. Names are compared exactly (case-sensitive).
    pub fn group_name(&self) -> Option<&str> {
        self.group
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }
}

/// A validated configuration with at least one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub services: Vec<Service>,
    /// Problems that do not stop devusher, one line each, starting with the
    /// service (`service #1 "Web": ...`). Printed to stderr by
    /// `warning_message` once the config is loaded.
    pub warnings: Vec<String>,
}

/// The service a problem is about: its 1-based position, and its name when
/// it has a valid one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRef {
    /// 0-based; shown 1-based.
    pub index: usize,
    pub name: Option<String>,
}

impl fmt::Display for ServiceRef {
    /// `service #2 "Web"`, or `service #2` without a valid name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "service #{}", self.index + 1)?;
        match &self.name {
            Some(name) => write!(f, " \"{}\"", sanitize(name)),
            None => Ok(()),
        }
    }
}

/// Everything that can be wrong with the text of a config. Each variant
/// renders as a single line, without the file (see `LoadError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// Nothing but whitespace. Rendered after the path: `<path> is empty...`.
    Empty,
    /// Rendered after the path: `<path> is not valid UTF-8`.
    NotUtf8,
    Syntax {
        line: usize,
        column: usize,
        reason: String,
    },
    NotAnObject {
        found: &'static str,
    },
    UnknownRootField {
        field: String,
    },
    DuplicateRootField {
        field: String,
    },
    MissingServices,
    ServicesNotAnArray,
    NoServices,
    ServiceNotAnObject {
        index: usize,
    },
    Service {
        service: ServiceRef,
        problem: Problem,
    },
}

/// What is wrong inside one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    UnknownField(String),
    DuplicateField(String),
    MissingName,
    /// `name`, `group`, `url`, `path` or `container` is not a string.
    NotAString(&'static str),
    /// `name` or `group` has a control character.
    ControlCharacters(&'static str),
    /// The name is already used by the service at this 0-based index.
    DuplicateName {
        first: usize,
    },
    MissingTarget,
    EmptyUrl,
    BadUrl(UrlError),
    BadPort,
    BadCheck {
        found: Found,
    },
    /// `path`, `timeout_ms` or `container` with a `check` they do not apply to.
    NotForCheck {
        field: &'static str,
        check: &'static str,
    },
    HttpNeedsUrl,
    BadPath,
    BadTimeout,
    DockerNeedsContainer,
    BadContainer,
}

/// The value found where another one was expected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A string, shown escaped and cut.
    Text(String),
    /// Anything else, by its kind (`a number`, `an array`, ...).
    Kind(&'static str),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Empty => write!(f, "is empty; expected {{\"services\": [...]}}"),
            ConfigError::NotUtf8 => write!(f, "is not valid UTF-8"),
            ConfigError::Syntax {
                line,
                column,
                reason,
            } => write!(f, "invalid JSON at line {line} column {column}: {reason}"),
            ConfigError::NotAnObject { found } => write!(
                f,
                "the config must be a JSON object like {{\"services\": [...]}}, found {found}"
            ),
            ConfigError::UnknownRootField { field } => write!(
                f,
                "unknown field \"{}\" (the only field is \"services\")",
                sanitize(field)
            ),
            ConfigError::DuplicateRootField { field } => {
                write!(f, "duplicate field \"{}\"", sanitize(field))
            }
            ConfigError::MissingServices => write!(
                f,
                "the config needs a \"services\" array, like {{\"services\": [...]}}"
            ),
            ConfigError::ServicesNotAnArray => {
                write!(f, "\"services\" must be an array of services")
            }
            ConfigError::NoServices => write!(f, "\"services\" must not be empty"),
            ConfigError::ServiceNotAnObject { index } => write!(
                f,
                "service #{} must be an object like {{\"name\": \"...\", \"url\": \"...\"}}",
                index + 1
            ),
            ConfigError::Service { service, problem } => write!(f, "{service}: {problem}"),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::UnknownField(field) => write!(
                f,
                "unknown field \"{}\" (known fields: {})",
                sanitize(field),
                SERVICE_FIELDS.join(", ")
            ),
            Problem::DuplicateField(field) => write!(f, "duplicate field \"{}\"", sanitize(field)),
            Problem::MissingName => write!(f, "needs a non-empty \"name\""),
            Problem::NotAString(field) => write!(f, "\"{field}\" must be a string"),
            Problem::ControlCharacters(field) => {
                write!(f, "\"{field}\" must not contain control characters")
            }
            Problem::DuplicateName { first } => {
                write!(f, "\"name\" is already used by service #{}", first + 1)
            }
            Problem::MissingTarget => write!(f, "needs a \"url\" or a \"tcp\" port"),
            Problem::EmptyUrl => write!(f, "\"url\" must not be empty"),
            Problem::BadUrl(err) => write!(f, "\"url\" is invalid: {err}"),
            Problem::BadPort => write!(
                f,
                "\"tcp\" must be a port number between 1 and 65535 (the host is always localhost)"
            ),
            Problem::BadCheck { found } => {
                write!(
                    f,
                    "\"check\" must be one of \"tcp\", \"http\", \"docker\", \"none\" (found "
                )?;
                match found {
                    Found::Text(text) => write!(f, "\"{}\")", sanitize(text)),
                    Found::Kind(kind) => write!(f, "{kind})"),
                }
            }
            Problem::NotForCheck { field, check } => {
                write!(f, "\"{field}\" only applies to check \"{check}\"")
            }
            Problem::HttpNeedsUrl => write!(f, "check \"http\" needs a \"url\""),
            Problem::BadPath => write!(
                f,
                "\"path\" must start with \"/\" and contain no whitespace or control characters"
            ),
            Problem::BadTimeout => write!(
                f,
                "\"timeout_ms\" must be an integer between {} and {}",
                TIMEOUT_MS_RANGE.start(),
                TIMEOUT_MS_RANGE.end()
            ),
            Problem::DockerNeedsContainer => write!(f, "check \"docker\" needs a \"container\""),
            Problem::BadContainer => write!(
                f,
                "\"container\" must be a container name (a letter or digit, then letters, \
                 digits, \"_\", \".\" or \"-\")"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Why `Config::load` failed: the file could not be read, or its contents
/// are not a valid config. Renders as a single line naming the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Read {
        path: String,
        kind: io::ErrorKind,
        reason: String,
    },
    Invalid {
        path: String,
        error: ConfigError,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Read { path, reason, .. } => {
                write!(f, "cannot read {}: {reason}", sanitize_path(path))
            }
            LoadError::Invalid {
                path,
                error: error @ (ConfigError::Empty | ConfigError::NotUtf8),
            } => write!(f, "{} {error}", sanitize_path(path)),
            LoadError::Invalid { path, error } => write!(f, "{}: {error}", sanitize_path(path)),
        }
    }
}

impl std::error::Error for LoadError {}

/// True when the user did not name a config (we fell back to
/// `DEFAULT_CONFIG_PATH`) and that default file does not exist. Every other
/// failure keeps its original message.
pub fn is_missing_default_config(explicit_path: bool, kind: io::ErrorKind) -> bool {
    !explicit_path && kind == io::ErrorKind::NotFound
}

/// The text printed (after the `devusher: ` prefix) when loading fails. Only
/// the missing default config takes two lines; the second is indented.
pub fn load_error_message(err: &LoadError, explicit_path: bool) -> String {
    match err {
        LoadError::Read { kind, .. } if is_missing_default_config(explicit_path, *kind) => {
            missing_config_message(None)
        }
        other => other.to_string(),
    }
}

/// The text printed (after the `devusher: ` prefix) when no path was given
/// and no config was found: two lines, the second indented. `searched` is the
/// starting directory and the repository root when the search went above the
/// starting directory; `None` when only the current directory was checked.
pub fn missing_config_message(searched: Option<(&Path, &Path)>) -> String {
    match searched {
        None => format!("no config found at {DEFAULT_CONFIG_PATH}\n  {MISSING_CONFIG_HINT}"),
        Some((start, root)) => format!(
            "no devusher.json found in {} or its parent directories up to {}\n  \
             {MISSING_CONFIG_HINT}",
            sanitize_path(&start.display().to_string()),
            sanitize_path(&root.display().to_string())
        ),
    }
}

/// The text printed (after the `devusher: warning: ` prefix) for one of
/// `Config::warnings`.
pub fn warning_message(path: &Path, warning: &str) -> String {
    format!("{}: {warning}", sanitize_path(&path.display().to_string()))
}

/// The `check` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckKind {
    Tcp,
    Http,
    Docker,
    None,
}

/// Hosts that are polled by default. Anything else (a hosted console, for
/// example) defaults to no check, so third-party hosts are never polled unless
/// the config sets `check: "tcp"` explicitly.
pub fn is_local_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
        || host.ends_with(".localhost")
        || host.ends_with(".test")
}

impl Config {
    /// Reads and validates the config file at `path`.
    pub fn load(path: &Path) -> Result<Config, LoadError> {
        let shown = path.display().to_string();
        let bytes = fs::read(path).map_err(|err| LoadError::Read {
            path: shown.clone(),
            kind: err.kind(),
            reason: err.to_string(),
        })?;
        let invalid = |error| LoadError::Invalid {
            path: shown.clone(),
            error,
        };
        let text = String::from_utf8(bytes).map_err(|_| invalid(ConfigError::NotUtf8))?;
        Config::from_json(&text).map_err(invalid)
    }

    /// Parses and validates a config document. A leading UTF-8 BOM is
    /// skipped.
    pub fn from_json(text: &str) -> Result<Config, ConfigError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r')) {
            return Err(ConfigError::Empty);
        }
        let root = json::parse(text).map_err(|err| ConfigError::Syntax {
            line: err.line(),
            column: err.column(),
            reason: json::syntax_reason(&err),
        })?;

        let raw_services = services_array(root)?;
        let mut services: Vec<Service> = Vec::with_capacity(raw_services.len());
        let mut warnings = Vec::new();
        for (index, raw_service) in raw_services.iter().enumerate() {
            let (service, warning) = validate_service(index, raw_service)?;
            if let Some(first) = services.iter().position(|s| s.name == service.name) {
                return Err(ConfigError::Service {
                    service: ServiceRef {
                        index,
                        name: Some(service.name),
                    },
                    problem: Problem::DuplicateName { first },
                });
            }
            services.push(service);
            warnings.extend(warning);
        }
        Ok(Config { services, warnings })
    }
}

/// The non-empty `services` array of the root object.
fn services_array(root: Json) -> Result<Vec<Json>, ConfigError> {
    let Json::Object(entries) = root else {
        return Err(ConfigError::NotAnObject { found: root.kind() });
    };
    let mut services = None;
    for (field, value) in entries {
        if field != "services" {
            return Err(ConfigError::UnknownRootField { field });
        }
        if services.is_some() {
            return Err(ConfigError::DuplicateRootField { field });
        }
        services = Some(value);
    }
    match services {
        None => Err(ConfigError::MissingServices),
        Some(Json::Array(items)) if items.is_empty() => Err(ConfigError::NoServices),
        Some(Json::Array(items)) => Ok(items),
        Some(_) => Err(ConfigError::ServicesNotAnArray),
    }
}

/// Docker container names: `[a-zA-Z0-9][a-zA-Z0-9_.-]*`. The name goes into
/// an API path, so nothing else is accepted.
pub fn is_valid_container_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// A `path` for an HTTP check: starts with `/`, no whitespace or control
/// characters.
pub fn is_valid_check_path(path: &str) -> bool {
    path.starts_with('/') && !path.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The trimmed name, when it is a non-empty string without control
/// characters.
fn valid_name(value: Option<&Json>) -> Option<&str> {
    match value {
        Some(Json::String(name)) => {
            let name = name.trim();
            (!name.is_empty() && !has_control_characters(name)).then_some(name)
        }
        _ => None,
    }
}

/// A `tcp` port in 1..=65535. Anything else (a string, a fraction, a number
/// out of range) is `None`.
fn tcp_port(value: &Json) -> Option<u16> {
    match value {
        Json::Integer(port) => u16::try_from(*port).ok().filter(|port| *port != 0),
        _ => None,
    }
}

/// Validates one service. Returns it with an optional warning line.
fn validate_service(index: usize, raw: &Json) -> Result<(Service, Option<String>), ConfigError> {
    let Json::Object(entries) = raw else {
        return Err(ConfigError::ServiceNotAnObject { index });
    };
    // The first value of a field; `null` is the same as leaving it out.
    let field = |key: &str| {
        entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value)
            .filter(|value| **value != Json::Null)
    };
    let service_ref = ServiceRef {
        index,
        name: valid_name(field("name")).map(str::to_string),
    };
    let fail = |problem| ConfigError::Service {
        service: service_ref.clone(),
        problem,
    };

    let mut seen: Vec<&str> = Vec::with_capacity(entries.len());
    for (key, _) in entries {
        if !SERVICE_FIELDS.contains(&key.as_str()) {
            return Err(fail(Problem::UnknownField(key.clone())));
        }
        if seen.contains(&key.as_str()) {
            return Err(fail(Problem::DuplicateField(key.clone())));
        }
        seen.push(key);
    }

    let string = |key: &'static str| match field(key) {
        None => Ok(None),
        Some(Json::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(fail(Problem::NotAString(key))),
    };

    let name = match field("name") {
        None => return Err(fail(Problem::MissingName)),
        Some(Json::String(name)) if name.trim().is_empty() => {
            return Err(fail(Problem::MissingName))
        }
        Some(Json::String(name)) if has_control_characters(name.trim()) => {
            return Err(fail(Problem::ControlCharacters("name")))
        }
        Some(Json::String(name)) => name.trim().to_string(),
        Some(_) => return Err(fail(Problem::NotAString("name"))),
    };

    let group = string("group")?;
    if group.is_some_and(|group| has_control_characters(group.trim())) {
        return Err(fail(Problem::ControlCharacters("group")));
    }
    let url = string("url")?;
    let tcp = field("tcp");
    let kind = match field("check") {
        None => None,
        Some(Json::String(check)) => match check.as_str() {
            "tcp" => Some(CheckKind::Tcp),
            "http" => Some(CheckKind::Http),
            "docker" => Some(CheckKind::Docker),
            "none" => Some(CheckKind::None),
            other => {
                return Err(fail(Problem::BadCheck {
                    found: Found::Text(other.to_string()),
                }))
            }
        },
        Some(other) => {
            return Err(fail(Problem::BadCheck {
                found: Found::Kind(other.kind()),
            }))
        }
    };
    let path = string("path")?;
    let timeout_ms = field("timeout_ms");
    let container = string("container")?;

    // A Docker check needs neither: the container is the target.
    if url.is_none() && tcp.is_none() && kind != Some(CheckKind::Docker) {
        return Err(fail(Problem::MissingTarget));
    }

    // `url` is validated even when `tcp` or `check: "none"` makes it irrelevant
    // for health, because a service with a `url` gets a tab.
    let url_target = match url {
        Some("") => return Err(fail(Problem::EmptyUrl)),
        Some(url) => Some(parse_url_address(url).map_err(|err| fail(Problem::BadUrl(err)))?),
        None => None,
    };

    let tcp_port = match tcp {
        Some(value) => Some(tcp_port(value).ok_or_else(|| fail(Problem::BadPort))?),
        None => None,
    };

    let not_for_check = |field, check| fail(Problem::NotForCheck { field, check });
    if kind != Some(CheckKind::Http) {
        if path.is_some() {
            return Err(not_for_check("path", "http"));
        }
        if timeout_ms.is_some() {
            return Err(not_for_check("timeout_ms", "http"));
        }
    }
    if kind != Some(CheckKind::Docker) && container.is_some() {
        return Err(not_for_check("container", "docker"));
    }

    let mut warning = None;
    let health = match kind {
        Some(CheckKind::None) => None,
        // Without `check` (or with `check: "tcp"`): `tcp` > `url`.
        None | Some(CheckKind::Tcp) => match tcp_port {
            Some(port) => Some(Check::Tcp(Target::new("localhost", port))),
            // Non-local hosts are never polled unless `check` is explicit.
            None => url_target
                .filter(|target| kind.is_some() || is_local_host(&target.host))
                .map(Check::Tcp),
        },
        Some(CheckKind::Http) => {
            let (Some(url), Some(target)) = (url, url_target) else {
                return Err(fail(Problem::HttpNeedsUrl));
            };
            if path.is_some_and(|p| !is_valid_check_path(p)) {
                return Err(fail(Problem::BadPath));
            }
            let timeout = match timeout_ms {
                None => DEFAULT_HTTP_TIMEOUT,
                Some(Json::Integer(ms)) if TIMEOUT_MS_RANGE.contains(ms) => {
                    Duration::from_millis(ms.unsigned_abs())
                }
                Some(_) => return Err(fail(Problem::BadTimeout)),
            };
            if is_https_url(url) {
                warning = Some(format!(
                    "{service_ref}: check \"http\" does not support https:// yet; \
                     checking the port with tcp instead"
                ));
                Some(Check::Tcp(target))
            } else {
                Some(Check::Http {
                    target,
                    path: request_target(url, path),
                    timeout,
                })
            }
        }
        Some(CheckKind::Docker) => match container {
            None => return Err(fail(Problem::DockerNeedsContainer)),
            Some(container) if is_valid_container_name(container) => Some(Check::Docker {
                container: container.to_string(),
            }),
            Some(_) => return Err(fail(Problem::BadContainer)),
        },
    };

    let service = Service {
        name,
        group: group.map(str::to_string),
        url: url.map(str::to_string),
        tcp: tcp_port,
        health,
    };
    Ok((service, warning))
}

#[cfg(test)]
mod tests;
