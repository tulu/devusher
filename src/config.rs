//! Parsing and validation of `devusher.json`.
//!
//! Everything here is pure (no GUI, no network) so it is unit tested.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::health::{
    is_https_url, parse_url_address, request_target, Check, Target, DEFAULT_HTTP_TIMEOUT,
};

/// Default config file, relative to the working directory.
pub const DEFAULT_CONFIG_PATH: &str = "./devusher.json";

/// Accepted range of `timeout_ms`, in milliseconds.
pub const TIMEOUT_MS_RANGE: std::ops::RangeInclusive<i64> = 100..=30_000;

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
    /// Problems that do not stop devusher, one line each (without the
    /// `devusher: warning: ` prefix), printed to stderr once the config is
    /// loaded.
    pub warnings: Vec<String>,
}

/// Everything that can be wrong with the config file. Each variant renders as
/// a single, specific line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Read {
        path: String,
        kind: io::ErrorKind,
        reason: String,
    },
    Parse(String),
    NoServices,
    MissingName {
        index: usize,
    },
    DuplicateName {
        name: String,
    },
    MissingTarget {
        name: String,
    },
    BadUrl {
        name: String,
        reason: String,
    },
    BadPort {
        name: String,
    },
    BadCheck {
        name: String,
        value: String,
    },
    /// `path`, `timeout_ms` or `container` with a `check` they do not apply to.
    NotForCheck {
        name: String,
        field: &'static str,
        check: &'static str,
    },
    HttpNeedsUrl {
        name: String,
    },
    BadPath {
        name: String,
    },
    BadTimeout {
        name: String,
    },
    DockerNeedsContainer {
        name: String,
    },
    BadContainer {
        name: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Read { path, reason, .. } => write!(f, "cannot read {path}: {reason}"),
            ConfigError::Parse(reason) => write!(f, "invalid config: {reason}"),
            ConfigError::NoServices => write!(f, "invalid config: \"services\" must not be empty"),
            ConfigError::MissingName { index } => write!(
                f,
                "invalid config: service #{} needs a non-empty \"name\"",
                index + 1
            ),
            ConfigError::DuplicateName { name } => {
                write!(f, "invalid config: duplicate service name \"{name}\"")
            }
            ConfigError::MissingTarget { name } => write!(
                f,
                "invalid config: service \"{name}\" needs a \"url\" or a \"tcp\" port"
            ),
            ConfigError::BadUrl { name, reason } => {
                write!(f, "invalid config: service \"{name}\": {reason}")
            }
            ConfigError::BadPort { name } => write!(
                f,
                "invalid config: service \"{name}\": \"tcp\" must be a port between 1 and 65535"
            ),
            ConfigError::BadCheck { name, value } => write!(
                f,
                "invalid config: service \"{name}\": unknown \"check\" value \"{value}\" \
                 (expected \"tcp\", \"http\", \"docker\" or \"none\")"
            ),
            ConfigError::NotForCheck { name, field, check } => write!(
                f,
                "invalid config: service \"{name}\": \"{field}\" only applies to check \"{check}\""
            ),
            ConfigError::HttpNeedsUrl { name } => write!(
                f,
                "invalid config: service \"{name}\": check \"http\" needs a \"url\""
            ),
            ConfigError::BadPath { name } => write!(
                f,
                "invalid config: service \"{name}\": \"path\" must start with \"/\" and \
                 contain no whitespace or control characters"
            ),
            ConfigError::BadTimeout { name } => write!(
                f,
                "invalid config: service \"{name}\": \"timeout_ms\" must be an integer \
                 between {} and {}",
                TIMEOUT_MS_RANGE.start(),
                TIMEOUT_MS_RANGE.end()
            ),
            ConfigError::DockerNeedsContainer { name } => write!(
                f,
                "invalid config: service \"{name}\": check \"docker\" needs a \"container\""
            ),
            ConfigError::BadContainer { name } => write!(
                f,
                "invalid config: service \"{name}\": \"container\" must be a container name \
                 (a letter or digit, then letters, digits, \"_\", \".\" or \"-\")"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

/// True when the user did not name a config (we fell back to
/// `DEFAULT_CONFIG_PATH`) and that default file does not exist. Every other
/// failure keeps its original message.
pub fn is_missing_default_config(explicit_path: bool, kind: io::ErrorKind) -> bool {
    !explicit_path && kind == io::ErrorKind::NotFound
}

/// The text printed (after the `devusher: ` prefix) when loading fails.
pub fn load_error_message(err: &ConfigError, explicit_path: bool) -> String {
    match err {
        ConfigError::Read { kind, .. } if is_missing_default_config(explicit_path, *kind) => {
            format!(
                "no config found at {DEFAULT_CONFIG_PATH}\n\
                 Create one (see the README) or pass a path: devusher path/to/devusher.json"
            )
        }
        other => other.to_string(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    services: Vec<RawService>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawService {
    name: Option<String>,
    group: Option<String>,
    url: Option<String>,
    tcp: Option<i64>,
    check: Option<String>,
    path: Option<String>,
    timeout_ms: Option<i64>,
    container: Option<String>,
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
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = fs::read_to_string(path).map_err(|err| ConfigError::Read {
            path: path.display().to_string(),
            kind: err.kind(),
            reason: err.to_string(),
        })?;
        Config::from_json(&text)
    }

    /// Parses and validates a config document.
    pub fn from_json(text: &str) -> Result<Config, ConfigError> {
        let raw: RawConfig =
            serde_json::from_str(text).map_err(|err| ConfigError::Parse(err.to_string()))?;
        if raw.services.is_empty() {
            return Err(ConfigError::NoServices);
        }

        let mut services: Vec<Service> = Vec::with_capacity(raw.services.len());
        let mut warnings = Vec::new();
        for (index, raw_service) in raw.services.into_iter().enumerate() {
            let (service, warning) = validate_service(index, raw_service)?;
            if services.iter().any(|s| s.name == service.name) {
                return Err(ConfigError::DuplicateName { name: service.name });
            }
            services.push(service);
            warnings.extend(warning);
        }
        Ok(Config { services, warnings })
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

/// Validates one service. Returns it with an optional warning line.
fn validate_service(
    index: usize,
    raw: RawService,
) -> Result<(Service, Option<String>), ConfigError> {
    let name = match raw.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => return Err(ConfigError::MissingName { index }),
    };

    // A Docker check needs neither: the container is the target.
    if raw.url.is_none() && raw.tcp.is_none() && raw.check.as_deref() != Some("docker") {
        return Err(ConfigError::MissingTarget { name });
    }

    // `url` is validated even when `tcp` or `check: "none"` makes it irrelevant
    // for health, because a service with a `url` gets a tab.
    let url_target = match &raw.url {
        Some(url) => Some(parse_url_address(url).map_err(|err| ConfigError::BadUrl {
            name: name.clone(),
            reason: err.to_string(),
        })?),
        None => None,
    };

    let tcp_port = match raw.tcp {
        Some(port) => Some(
            u16::try_from(port)
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| ConfigError::BadPort { name: name.clone() })?,
        ),
        None => None,
    };

    let kind = match raw.check.as_deref() {
        None => None,
        Some("tcp") => Some(CheckKind::Tcp),
        Some("http") => Some(CheckKind::Http),
        Some("docker") => Some(CheckKind::Docker),
        Some("none") => Some(CheckKind::None),
        Some(other) => {
            return Err(ConfigError::BadCheck {
                name,
                value: other.to_string(),
            })
        }
    };

    let not_for_check = |field, check| ConfigError::NotForCheck {
        name: name.clone(),
        field,
        check,
    };
    if kind != Some(CheckKind::Http) {
        if raw.path.is_some() {
            return Err(not_for_check("path", "http"));
        }
        if raw.timeout_ms.is_some() {
            return Err(not_for_check("timeout_ms", "http"));
        }
    }
    if kind != Some(CheckKind::Docker) && raw.container.is_some() {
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
            let (Some(url), Some(target)) = (raw.url.as_deref(), url_target) else {
                return Err(ConfigError::HttpNeedsUrl { name });
            };
            if raw.path.as_deref().is_some_and(|p| !is_valid_check_path(p)) {
                return Err(ConfigError::BadPath { name });
            }
            let timeout = match raw.timeout_ms {
                None => DEFAULT_HTTP_TIMEOUT,
                Some(ms) if TIMEOUT_MS_RANGE.contains(&ms) => {
                    Duration::from_millis(ms.unsigned_abs())
                }
                Some(_) => return Err(ConfigError::BadTimeout { name }),
            };
            if is_https_url(url) {
                warning = Some(format!(
                    "service \"{name}\": check \"http\" does not support https:// yet; \
                     checking the port with tcp instead"
                ));
                Some(Check::Tcp(target))
            } else {
                Some(Check::Http {
                    target,
                    path: request_target(url, raw.path.as_deref()),
                    timeout,
                })
            }
        }
        Some(CheckKind::Docker) => match raw.container {
            None => return Err(ConfigError::DockerNeedsContainer { name }),
            Some(container) if is_valid_container_name(&container) => {
                Some(Check::Docker { container })
            }
            Some(_) => return Err(ConfigError::BadContainer { name }),
        },
    };

    let service = Service {
        name,
        group: raw.group,
        url: raw.url,
        tcp: tcp_port,
        health,
    };
    Ok((service, warning))
}

#[cfg(test)]
mod tests;
