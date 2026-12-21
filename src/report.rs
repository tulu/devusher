//! Output of `devusher --list` and `devusher --check`, as text and as JSON.
//!
//! Pure (data in, `String` out) so it is unit tested. The JSON field names are
//! a public contract documented in docs/json-output.md: never rename them
//! without a major version.

use serde::Serialize;

use crate::config::Service;
use crate::health::{Check, Status};

/// Space between two text columns.
const COLUMN_GAP: &str = "  ";

/// The result of checking one service once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult<'a> {
    pub name: &'a str,
    pub status: Status,
    /// What was checked; `None` when the service has no check.
    pub target: Option<&'a Check>,
}

/// The check the app runs for this service: `"tcp"`, `"http"`, `"docker"` or
/// `"none"`. An `http` check on an `https://` URL runs as `tcp`.
pub fn check_kind(service: &Service) -> &'static str {
    service.health.as_ref().map_or("none", Check::kind)
}

/// The address shown by `--list`: the URL, or `tcp <port>` without one.
fn address(service: &Service) -> String {
    match (&service.url, service.tcp) {
        (Some(url), _) => url.clone(),
        (None, Some(port)) => format!("tcp {port}"),
        (None, None) => "-".to_string(),
    }
}

/// `--list`: one line per service, in config order, with name, group (`-`
/// without one), address, check and tab.
pub fn list_text(services: &[Service]) -> String {
    let rows: Vec<[String; 5]> = services
        .iter()
        .map(|service| {
            [
                service.name.clone(),
                service.group_name().unwrap_or("-").to_string(),
                address(service),
                check_kind(service).to_string(),
                if service.has_tab() { "tab" } else { "no tab" }.to_string(),
            ]
        })
        .collect();
    table(&rows)
}

#[derive(Serialize)]
struct ListEntry<'a> {
    name: &'a str,
    group: Option<&'a str>,
    url: Option<&'a str>,
    tcp: Option<u16>,
    check: &'static str,
    has_tab: bool,
}

/// `--list --json`.
pub fn list_json(services: &[Service]) -> String {
    let entries: Vec<ListEntry> = services
        .iter()
        .map(|service| ListEntry {
            name: &service.name,
            group: service.group_name(),
            url: service.url.as_deref(),
            tcp: service.tcp,
            check: check_kind(service),
            has_tab: service.has_tab(),
        })
        .collect();
    to_json(&entries)
}

/// `--check`: one line per service with status, name and target.
pub fn check_text(results: &[CheckResult]) -> String {
    let rows: Vec<[String; 3]> = results
        .iter()
        .map(|result| {
            [
                result.status.as_str().to_string(),
                result.name.to_string(),
                result
                    .target
                    .map_or_else(|| "-".to_string(), Check::to_string),
            ]
        })
        .collect();
    table(&rows)
}

#[derive(Serialize)]
struct CheckEntry<'a> {
    name: &'a str,
    status: &'static str,
    target: Option<String>,
}

/// `--check --json`.
pub fn check_json(results: &[CheckResult]) -> String {
    let entries: Vec<CheckEntry> = results
        .iter()
        .map(|result| CheckEntry {
            name: result.name,
            status: result.status.as_str(),
            target: result.target.map(Check::to_string),
        })
        .collect();
    to_json(&entries)
}

/// Left-aligned columns separated by `COLUMN_GAP`. The last column is not
/// padded, so lines have no trailing spaces. Widths count characters.
pub fn table<const N: usize>(rows: &[[String; N]]) -> String {
    let mut widths = [0; N];
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    for row in rows {
        let mut line = String::new();
        for (column, cell) in row.iter().enumerate() {
            if column + 1 == N {
                line.push_str(cell);
            } else {
                line.push_str(&format!(
                    "{cell:<width$}{COLUMN_GAP}",
                    width = widths[column]
                ));
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn to_json<T: Serialize>(value: &T) -> String {
    let mut text =
        serde_json::to_string_pretty(value).expect("plain structs always serialize to JSON");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests;
