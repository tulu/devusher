//! Parsing and validation of `devusher.json`.
//!
//! Everything here is pure (no GUI, no network) so it is unit tested.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use crate::health::{parse_url_address, Target};

/// Default config file, relative to the working directory.
pub const DEFAULT_CONFIG_PATH: &str = "./devusher.json";

/// A validated service, ready to be shown and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// Sidebar group. Parsed and forwarded to the sidebar, which does not render it yet.
    pub group: Option<String>,
    /// A service with a `url` gets a tab.
    pub url: Option<String>,
    /// The `tcp` port as written in the config, even when `check: "none"` ignores it.
    pub tcp: Option<u16>,
    /// What the health thread connects to. `None` means "no check" (grey dot).
    pub health: Option<Target>,
}

impl Service {
    pub fn has_tab(&self) -> bool {
        self.url.is_some()
    }
}

/// A validated configuration with at least one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub services: Vec<Service>,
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
                 (expected \"tcp\" or \"none\")"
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
        for (index, raw_service) in raw.services.into_iter().enumerate() {
            let service = validate_service(index, raw_service)?;
            if services.iter().any(|s| s.name == service.name) {
                return Err(ConfigError::DuplicateName { name: service.name });
            }
            services.push(service);
        }
        Ok(Config { services })
    }
}

fn validate_service(index: usize, raw: RawService) -> Result<Service, ConfigError> {
    let name = match raw.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => return Err(ConfigError::MissingName { index }),
    };

    if raw.url.is_none() && raw.tcp.is_none() {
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

    let explicit_tcp = match raw.check.as_deref() {
        None => false,
        Some("tcp") => true,
        Some("none") => false,
        Some(other) => {
            return Err(ConfigError::BadCheck {
                name,
                value: other.to_string(),
            })
        }
    };
    let check_disabled = raw.check.as_deref() == Some("none");

    // Health source precedence: `check: "none"` > `tcp` > `url`.
    let health = if check_disabled {
        None
    } else if let Some(port) = tcp_port {
        Some(Target::new("localhost", port))
    } else {
        // Non-local hosts are never polled unless `check: "tcp"` is explicit.
        url_target.filter(|target| explicit_tcp || is_local_host(&target.host))
    };

    Ok(Service {
        name,
        group: raw.group,
        url: raw.url,
        tcp: tcp_port,
        health,
    })
}

#[cfg(test)]
mod tests;
