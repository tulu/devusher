//! `--verbose` diagnostics: one line each on stderr, prefixed `devusher: `,
//! without timestamps or colors. Only the window logs, and only the config it
//! loaded, debounced health and reachability changes and ignored IPC messages.
//!
//! The lines are built by pure functions, so they are unit tested; `Logger`
//! only decides whether to write them.

use std::fmt;
use std::io::Write;
use std::path::Path;

use crate::config::Service;
use crate::groups::sections;
use crate::health::Status;
use crate::ipc::{Ignored, Source};

/// Most characters of an ignored message that are logged, counted after
/// escaping. Longer messages are cut and end with `...`.
pub const MAX_LOGGED_CHARS: usize = 80;

/// Whether `--verbose` is on. Copied into whatever needs to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Logger {
    enabled: bool,
}

impl Logger {
    pub fn new(enabled: bool) -> Logger {
        Logger { enabled }
    }

    /// Writes `devusher: <message>` to stderr when verbose. A closed stderr
    /// is not an error.
    pub fn log(self, message: impl fmt::Display) {
        if self.enabled {
            let _ = writeln!(std::io::stderr().lock(), "devusher: {message}");
        }
    }
}

/// `loaded <path>: <n> services, <m> groups`.
pub fn config_loaded(path: &Path, services: &[Service]) -> String {
    let groups = sections(services)
        .iter()
        .filter(|section| section.name.is_some())
        .count();
    format!(
        "loaded {}: {}, {}",
        path.display(),
        count(services.len(), "service", "services"),
        count(groups, "group", "groups")
    )
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `<name>: <old> -> <new>` for a sidebar dot, or `None` when it did not
/// change.
pub fn health_transition(name: &str, old: Status, new: Status) -> Option<String> {
    (old != new).then(|| format!("{name}: {} -> {}", old.as_str(), new.as_str()))
}

/// `<name>: tab <old> -> <new>` for the reachability that drives a tab, or
/// `None` when it did not change.
pub fn reach_transition(name: &str, old: Status, new: Status) -> Option<String> {
    (old != new).then(|| format!("{name}: tab {} -> {}", reach_word(old), reach_word(new)))
}

fn reach_word(status: Status) -> &'static str {
    match status {
        Status::Up => "reachable",
        Status::Down => "unreachable",
        Status::Unknown => "unknown",
    }
}

/// Who sent a message: `the sidebar`, `the toolbar`, `the menu` or
/// `tab "<name>"`.
pub fn sender(source: Source, services: &[Service]) -> String {
    match source {
        Source::Sidebar => "the sidebar".to_string(),
        Source::Toolbar => "the toolbar".to_string(),
        Source::Menu => "the menu".to_string(),
        Source::Tab(index) => {
            let name = services.get(index).map_or("?", |s| s.name.as_str());
            format!("tab \"{name}\"")
        }
    }
}

/// `ignored "<message>" from <sender>: <reason>`, with the message passed
/// through [`sanitize`].
pub fn ignored_message(text: &str, sender: &str, ignored: Ignored) -> String {
    format!(
        "ignored \"{}\" from {sender}: {}",
        sanitize(text),
        ignored.reason()
    )
}

/// Makes text sent by a web page safe for a single log line: quotes,
/// backslashes, control characters (newlines, escape sequences) and other
/// invisible characters (bidi overrides) are escaped like Rust's `{:?}`, then
/// the result is cut to `MAX_LOGGED_CHARS` without splitting an escape and
/// marked with `...`.
pub fn sanitize(text: &str) -> String {
    let mut out = String::new();
    let mut chars = 0;
    for c in text.chars() {
        let escaped: String = match c {
            '\'' => "'".to_string(),
            c => c.escape_debug().collect(),
        };
        let len = escaped.chars().count();
        if chars + len > MAX_LOGGED_CHARS {
            out.push_str("...");
            break;
        }
        out.push_str(&escaped);
        chars += len;
    }
    out
}

#[cfg(test)]
mod tests;
