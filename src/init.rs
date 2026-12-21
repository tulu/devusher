//! `devusher init`: a starter `devusher.json` from the workspace packages of
//! the monorepo in the current directory.
//!
//! Detection is pure over a [`Tree`] (the real directory, or an in-memory one
//! in the unit tests) and never guesses: a package becomes a service only when
//! its `scripts.dev` names a port explicitly. Everything shown comes from a
//! cloned repo, so it is untrusted and escaped with `text::sanitize`.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::config::DEFAULT_CONFIG_PATH;
use crate::report::table;
use crate::text::{has_control_characters, sanitize, sanitize_path};

const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";
const PNPM_LOCK: &str = "pnpm-lock.yaml";
const PACKAGE_JSON: &str = "package.json";

/// The service written when nothing was detected.
const EXAMPLE_NAME: &str = "Web";
const EXAMPLE_PORT: u16 = 3000;

/// Larger files are not read (a workspace file or package.json is a few KB).
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Hosts after which `:<port>` in a dev script counts as an explicit port.
const PORT_HOSTS: [&str; 3] = ["localhost:", "127.0.0.1:", "0.0.0.0:"];

/// Read-only access to the directory being scanned. Paths are relative to it,
/// with `/` separators; `""` is the directory itself.
pub trait Tree {
    /// The bytes of a regular file, `None` when it is missing or unreadable.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// The names of the subdirectories of `dir`, in any order.
    fn subdirs(&self, dir: &str) -> Vec<String>;
    fn is_dir(&self, path: &str) -> bool;
    /// Whether `path` is a regular file, whatever its size.
    fn is_file(&self, path: &str) -> bool;
}

/// The real directory tree under `root`.
pub struct Disk {
    root: PathBuf,
}

impl Disk {
    pub fn new(root: impl Into<PathBuf>) -> Disk {
        Disk { root: root.into() }
    }
}

impl Tree for Disk {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let path = self.root.join(path);
        // A FIFO or a device named package.json must not block or flood us.
        let metadata = fs::metadata(&path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(&path)
            .ok()?
            .take(MAX_FILE_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    }

    fn subdirs(&self, dir: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.root.join(dir)) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()
    }

    fn is_dir(&self, path: &str) -> bool {
        self.root.join(path).is_dir()
    }

    fn is_file(&self, path: &str) -> bool {
        self.root.join(path).is_file()
    }
}

/// A service found in a workspace package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub name: String,
    /// The parent directory of the package; `None` for a package at the root.
    pub group: Option<String>,
    pub port: u16,
    /// The package directory, relative to the root.
    pub dir: String,
}

impl Detected {
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

/// Why a workspace pattern is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternProblem {
    /// Starts with `!`.
    Exclusion,
    /// Contains `**`.
    DoubleStar,
    /// `.` or empty: the root itself.
    Root,
    /// Absolute, or with a `..` segment.
    Outside,
    /// Any other glob, or an odd path.
    Unsupported,
}

impl fmt::Display for PatternProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PatternProblem::Exclusion => "exclusions are not supported",
            PatternProblem::DoubleStar => "** is not supported",
            PatternProblem::Root => "the root package is not a service",
            PatternProblem::Outside => "outside this directory",
            PatternProblem::Unsupported => "only directories and whole-segment * are supported",
        })
    }
}

/// Something `devusher init` saw and did not use, shown in the summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skipped {
    Pattern {
        file: &'static str,
        pattern: String,
        problem: PatternProblem,
    },
    /// The workspace list of `file` could not be read at all.
    Workspaces {
        file: &'static str,
        problem: &'static str,
    },
    /// The package.json of this package directory is not a JSON object.
    BadPackageJson {
        dir: String,
    },
    /// Neither the package name nor the directory name is usable.
    NoName {
        dir: String,
    },
    /// The name (or the group) would have control characters.
    ControlCharacters {
        dir: String,
    },
    SeveralPorts {
        dir: String,
        ports: Vec<u16>,
    },
    DuplicatePort {
        dir: String,
        port: u16,
        first: String,
    },
    DuplicateName {
        dir: String,
        name: String,
    },
}

impl fmt::Display for Skipped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Skipped::Pattern {
                file,
                pattern,
                problem,
            } => write!(f, "{file}: \"{}\" ({problem})", sanitize(pattern)),
            Skipped::Workspaces { file, problem } => write!(f, "{file} ({problem})"),
            Skipped::BadPackageJson { dir } => {
                write!(
                    f,
                    "{}/{PACKAGE_JSON} (not a JSON object)",
                    sanitize_path(dir)
                )
            }
            Skipped::NoName { dir } => write!(f, "{} (no usable name)", sanitize_path(dir)),
            Skipped::ControlCharacters { dir } => write!(
                f,
                "{} (its name or group has control characters)",
                sanitize_path(dir)
            ),
            Skipped::SeveralPorts { dir, ports } => {
                let ports: Vec<String> = ports.iter().map(u16::to_string).collect();
                write!(
                    f,
                    "{} (scripts.dev has several ports: {})",
                    sanitize_path(dir),
                    ports.join(", ")
                )
            }
            Skipped::DuplicatePort { dir, port, first } => write!(
                f,
                "{} (port {port} is already used by {})",
                sanitize_path(dir),
                sanitize_path(first)
            ),
            Skipped::DuplicateName { dir, name } => write!(
                f,
                "{} (the name \"{}\" is already used)",
                sanitize_path(dir),
                sanitize(name)
            ),
        }
    }
}

/// What `devusher init` found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detection {
    /// How many workspace packages (directories with a package.json) exist.
    pub packages: usize,
    /// In the order they are written.
    pub services: Vec<Detected>,
    /// Package directories with a `dev` script but no explicit port.
    pub no_port: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// The `packages:` list of a pnpm-workspace.yaml, as written (quotes removed).
/// Only a block list is read:
///
/// ```yaml
/// packages:
///   - 'apps/*'
///   - packages/ui  # a comment
/// ```
///
/// A file without `packages:` has no entries.
pub fn pnpm_packages(text: &str) -> Result<Vec<String>, &'static str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut entries = Vec::new();
    let mut in_list = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        if in_list {
            if let Some(item) = trimmed.strip_prefix('-') {
                if item.is_empty() || item.starts_with([' ', '\t']) {
                    entries.push(yaml_scalar(item.trim()));
                    continue;
                }
            }
            if indented {
                return Err("only a list of \"- path\" lines under packages: is read");
            }
            in_list = false;
        }
        if indented {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("packages:") {
            let rest = rest.trim();
            if !rest.is_empty() && !rest.starts_with('#') {
                return Err("only a list of \"- path\" lines under packages: is read");
            }
            in_list = true;
        }
    }
    Ok(entries)
}

/// A plain, `'single'` or `"double"` quoted YAML scalar, without a trailing
/// comment. Text that is not one of these is returned as written; it then
/// fails `workspace_pattern`.
fn yaml_scalar(raw: &str) -> String {
    let quoted = |quote: char| -> Option<String> {
        let body = raw.strip_prefix(quote)?;
        let end = body.find(quote)?;
        let rest = body[end + quote.len_utf8()..].trim_start();
        (rest.is_empty() || rest.starts_with('#')).then(|| body[..end].to_string())
    };
    if raw.starts_with('\'') || raw.starts_with('"') {
        let quote = raw.chars().next().unwrap_or('"');
        return quoted(quote).unwrap_or_else(|| raw.to_string());
    }
    let end = [" #", "\t#"]
        .iter()
        .filter_map(|marker| raw.find(marker))
        .min()
        .unwrap_or(raw.len());
    raw[..end].trim_end().to_string()
}

/// The `workspaces` of a root package.json: an array of strings, or an object
/// whose `packages` is one. A package.json without it has no entries.
pub fn npm_workspaces(text: &[u8]) -> Result<Vec<String>, &'static str> {
    let root: Value = serde_json::from_slice(text).map_err(|_| "not valid JSON")?;
    let workspaces = match root.get("workspaces") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Object(object)) => object.get("packages"),
        Some(other) => Some(other),
    };
    let shape = "\"workspaces\" must be an array of strings or {\"packages\": [...]}";
    let Some(Value::Array(items)) = workspaces else {
        return Err(shape);
    };
    items
        .iter()
        .map(|item| item.as_str().map(str::to_string).ok_or(shape))
        .collect()
}

/// A workspace entry as a path whose segments are directory names or a
/// whole `*` (`apps/web`, `apps/*`, `plugins/*/*`, `*/web`), without `./` or
/// a trailing `/`.
pub fn workspace_pattern(raw: &str) -> Result<String, PatternProblem> {
    if raw.starts_with('!') {
        return Err(PatternProblem::Exclusion);
    }
    if raw.contains("**") {
        return Err(PatternProblem::DoubleStar);
    }
    let mut pattern = raw;
    while let Some(rest) = pattern.strip_prefix("./") {
        pattern = rest;
    }
    let pattern = pattern.trim_end_matches('/');
    if raw.trim().is_empty() {
        return Err(PatternProblem::Unsupported);
    }
    if pattern.is_empty() || pattern == "." {
        return Err(PatternProblem::Root);
    }
    if pattern.starts_with('/') || pattern.contains(':') || pattern.contains('\\') {
        return Err(PatternProblem::Outside);
    }
    let segments: Vec<&str> = pattern.split('/').collect();
    if segments.contains(&"..") {
        return Err(PatternProblem::Outside);
    }
    for segment in &segments {
        let wildcard = *segment == "*";
        let odd = segment.is_empty()
            || *segment == "."
            || segment
                .chars()
                .any(|c| c.is_control() || "*?[]{}!'\"".contains(c));
        if odd && !wildcard {
            return Err(PatternProblem::Unsupported);
        }
    }
    Ok(pattern.to_string())
}

/// The existing directories a pattern names, sorted. The pattern is walked
/// one segment at a time; a `*` segment matches every subdirectory except
/// hidden ones and node_modules.
pub fn expand(tree: &impl Tree, pattern: &str) -> Vec<String> {
    let mut dirs = vec![String::new()];
    for segment in pattern.split('/') {
        let mut next = Vec::new();
        for dir in &dirs {
            if segment == "*" {
                next.extend(
                    tree.subdirs(dir)
                        .into_iter()
                        .filter(|name| !name.starts_with('.') && name != "node_modules")
                        .map(|name| join(dir, &name)),
                );
            } else {
                let path = join(dir, segment);
                if tree.is_dir(&path) {
                    next.push(path);
                }
            }
        }
        dirs = next;
    }
    dirs.sort();
    dirs
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

/// Every explicit port in a dev script, without duplicates, in the order
/// they appear: `--port N`, `--port=N`, `-p N`, `-p=N`, `PORT=N` among the
/// leading variable assignments, and `:N` after localhost, 127.0.0.1 or
/// 0.0.0.0. In the first five, `N` may also be a variable with the port as
/// its default, `${VAR:-N}` or `${VAR-N}`. Anything else (a variable without
/// a default, a framework default) is not a port.
pub fn dev_ports(script: &str) -> Vec<u16> {
    let mut ports = Vec::new();
    let tokens: Vec<&str> = script
        .split_whitespace()
        .map(|token| token.trim_matches(['"', '\'']))
        .collect();
    let mut leading = true;
    for (index, token) in tokens.iter().enumerate() {
        leading = leading && is_assignment(token);
        let value = if leading {
            token.strip_prefix("PORT=")
        } else {
            match *token {
                "--port" | "-p" => tokens.get(index + 1).copied(),
                _ => token
                    .strip_prefix("--port=")
                    .or_else(|| token.strip_prefix("-p=")),
            }
        };
        ports.extend(value.and_then(port_value));
    }
    for host in PORT_HOSTS {
        for (at, _) in script.match_indices(host) {
            let glued = script[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
            if glued {
                continue;
            }
            let rest = &script[at + host.len()..];
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .map_or(rest, |end| &rest[..end]);
            ports.extend(parse_port(digits));
        }
    }
    let mut distinct = Vec::new();
    for port in ports {
        if !distinct.contains(&port) {
            distinct.push(port);
        }
    }
    distinct
}

/// `NAME=value`, as a shell variable assignment before a command.
fn is_assignment(token: &str) -> bool {
    token
        .split_once('=')
        .is_some_and(|(name, _)| is_variable_name(name))
}

fn is_variable_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The port of an option value: `N`, or `${VAR:-N}` / `${VAR-N}`, whose
/// default is written in the script. Quotes around it are ignored.
fn port_value(text: &str) -> Option<u16> {
    let text = text.trim_matches(['"', '\'']);
    let Some(inner) = text.strip_prefix("${").and_then(|t| t.strip_suffix('}')) else {
        return parse_port(text);
    };
    let (name, default) = inner.split_once(":-").or_else(|| inner.split_once('-'))?;
    if !is_variable_name(name) {
        return None;
    }
    parse_port(default)
}

/// Digits only, 1..=65535.
fn parse_port(text: &str) -> Option<u16> {
    if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u16>().ok().filter(|port| *port != 0)
}

/// The service name for a package: its name without the scope, or the
/// directory name when it has none.
pub fn service_name(package_name: Option<&str>, dir: &str) -> String {
    let unscoped = package_name.map(|name| {
        let name = name.trim();
        match name.strip_prefix('@').and_then(|rest| rest.split_once('/')) {
            Some((_, rest)) => rest.trim(),
            None => name,
        }
    });
    match unscoped {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => dir.rsplit('/').next().unwrap_or(dir).trim().to_string(),
    }
}

/// The parent directory name of a package; `None` at the root.
pub fn group_of(dir: &str) -> Option<String> {
    let (parent, _) = dir.rsplit_once('/')?;
    Some(parent.rsplit('/').next().unwrap_or(parent).to_string())
}

/// One workspace package with a `dev` script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub dir: String,
    pub name: Option<String>,
    pub dev: Option<String>,
}

/// Scans the workspace packages under `tree`.
pub fn detect(tree: &impl Tree) -> Detection {
    let mut skipped = Vec::new();
    let mut entries: Vec<(&'static str, String)> = Vec::new();
    if let Some(bytes) = tree.read(PNPM_WORKSPACE) {
        let parsed = String::from_utf8(bytes)
            .map_err(|_| "not valid UTF-8")
            .and_then(|text| pnpm_packages(&text));
        match parsed {
            Ok(list) => entries.extend(list.into_iter().map(|entry| (PNPM_WORKSPACE, entry))),
            Err(problem) => skipped.push(Skipped::Workspaces {
                file: PNPM_WORKSPACE,
                problem,
            }),
        }
    }
    if let Some(bytes) = tree.read(PACKAGE_JSON) {
        match npm_workspaces(&bytes) {
            Ok(list) => entries.extend(list.into_iter().map(|entry| (PACKAGE_JSON, entry))),
            Err(problem) => skipped.push(Skipped::Workspaces {
                file: PACKAGE_JSON,
                problem,
            }),
        }
    }

    let mut patterns: Vec<String> = Vec::new();
    for (file, entry) in entries {
        match workspace_pattern(&entry) {
            Ok(pattern) if !patterns.contains(&pattern) => patterns.push(pattern),
            Ok(_) => {}
            Err(problem) => skipped.push(Skipped::Pattern {
                file,
                pattern: entry,
                problem,
            }),
        }
    }
    let mut dirs: Vec<String> = Vec::new();
    for pattern in &patterns {
        for dir in expand(tree, pattern) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }

    let mut packages = Vec::new();
    for dir in dirs {
        let Some(bytes) = tree.read(&join(&dir, PACKAGE_JSON)) else {
            continue;
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(object)) => {
                let text =
                    |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
                packages.push(Package {
                    name: text(object.get("name")),
                    dev: text(object.get("scripts").and_then(|s| s.get("dev"))),
                    dir,
                });
            }
            _ => skipped.push(Skipped::BadPackageJson { dir }),
        }
    }
    services_from(&packages, skipped)
}

/// Turns packages (in workspace order) into the detection: ports, names,
/// groups, order and duplicates.
pub fn services_from(packages: &[Package], mut skipped: Vec<Skipped>) -> Detection {
    // Groups in order of first appearance, then directory name.
    let mut groups: Vec<Option<String>> = Vec::new();
    for package in packages {
        let group = group_of(&package.dir);
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    let mut ordered: Vec<&Package> = packages.iter().filter(|p| p.dev.is_some()).collect();
    ordered.sort_by_key(|&package| {
        let group = group_of(&package.dir);
        let rank = groups.iter().position(|g| *g == group);
        let dir_name = package.dir.rsplit('/').next().unwrap_or_default();
        (rank, dir_name, package.dir.as_str())
    });

    let mut no_port = Vec::new();
    let mut candidates: Vec<Detected> = Vec::new();
    for package in ordered {
        let dir = package.dir.clone();
        let ports = dev_ports(package.dev.as_deref().unwrap_or_default());
        let port = match ports.as_slice() {
            [] => {
                no_port.push(dir);
                continue;
            }
            [port] => *port,
            _ => {
                skipped.push(Skipped::SeveralPorts { dir, ports });
                continue;
            }
        };
        let name = service_name(package.name.as_deref(), &dir);
        let group = group_of(&dir);
        if name.is_empty() {
            skipped.push(Skipped::NoName { dir });
            continue;
        }
        if has_control_characters(&name) || group.as_deref().is_some_and(has_control_characters) {
            skipped.push(Skipped::ControlCharacters { dir });
            continue;
        }
        if let Some(first) = candidates.iter().find(|c| c.port == port) {
            skipped.push(Skipped::DuplicatePort {
                dir,
                port,
                first: first.dir.clone(),
            });
            continue;
        }
        candidates.push(Detected {
            name,
            group,
            port,
            dir,
        });
    }

    // A name used twice gets its group; still twice, its directory.
    let count = |names: &[String], name: &str| names.iter().filter(|n| *n == name).count();
    let bases: Vec<String> = candidates.iter().map(|c| c.name.clone()).collect();
    let qualified: Vec<String> = candidates
        .iter()
        .map(|c| format!("{} ({})", c.name, c.group.as_deref().unwrap_or(&c.dir)))
        .collect();
    let mut services: Vec<Detected> = Vec::new();
    for (index, mut candidate) in candidates.into_iter().enumerate() {
        let name = if count(&bases, &bases[index]) == 1 {
            bases[index].clone()
        } else if count(&qualified, &qualified[index]) == 1 {
            qualified[index].clone()
        } else {
            format!("{} ({})", bases[index], candidate.dir)
        };
        if services.iter().any(|s| s.name == name) {
            skipped.push(Skipped::DuplicateName {
                dir: candidate.dir,
                name,
            });
            continue;
        }
        candidate.name = name;
        services.push(candidate);
    }

    Detection {
        packages: packages.len(),
        services,
        no_port,
        skipped,
    }
}

#[derive(Serialize)]
struct ConfigFile<'a> {
    services: Vec<ServiceEntry<'a>>,
}

#[derive(Serialize)]
struct ServiceEntry<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<&'a str>,
    url: String,
}

/// The config to write: the detected services, or one example service when
/// nothing was detected. Pretty-printed with 2 spaces and a trailing newline.
pub fn config_json(detection: &Detection) -> String {
    let services = if detection.services.is_empty() {
        vec![ServiceEntry {
            name: EXAMPLE_NAME,
            group: None,
            url: format!("http://localhost:{EXAMPLE_PORT}"),
        }]
    } else {
        detection
            .services
            .iter()
            .map(|service| ServiceEntry {
                name: &service.name,
                group: service.group.as_deref(),
                url: service.url(),
            })
            .collect()
    };
    let mut text = serde_json::to_string_pretty(&ConfigFile { services })
        .expect("plain structs always serialize to JSON");
    text.push('\n');
    text
}

/// How to run a locally installed devusher from the scanned directory:
/// `pnpm devusher` when it holds a pnpm workspace or lockfile, else `npx devusher`.
pub fn runner(tree: &impl Tree) -> &'static str {
    if tree.is_file(PNPM_WORKSPACE) || tree.is_file(PNPM_LOCK) {
        "pnpm devusher"
    } else {
        "npx devusher"
    }
}

/// What `devusher init` prints after writing `path` (shown as given), with
/// the hint using `runner` (see [`runner`]).
pub fn summary(path: &str, detection: &Detection, runner: &str) -> String {
    let shown = sanitize_path(path);
    let mut out = String::new();
    let count = detection.services.len();
    if count == 0 {
        out.push_str(&format!(
            "devusher: wrote {shown} (a starter template with 1 example service)\n"
        ));
        let found = if detection.packages == 0 {
            "No workspace packages found (pnpm-workspace.yaml, or \"workspaces\" in package.json)"
        } else {
            "No dev script with an explicit port found"
        };
        out.push_str(&format!(
            "{found}, so it has one example service, \"{EXAMPLE_NAME}\" on \
             http://localhost:{EXAMPLE_PORT}.\nReplace it with your services \
             (see docs/configuration.md).\n"
        ));
    } else {
        let plural = if count == 1 { "" } else { "s" };
        out.push_str(&format!(
            "devusher: wrote {shown} ({count} service{plural})\n"
        ));
        let rows: Vec<[String; 4]> = detection
            .services
            .iter()
            .map(|service| {
                [
                    sanitize(&service.name),
                    service.group.as_deref().map_or("-".to_string(), sanitize),
                    service.url(),
                    format!("from {} (scripts.dev)", sanitize_path(&service.dir)),
                ]
            })
            .collect();
        for line in table(&rows).lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if !detection.no_port.is_empty() {
        let dirs: Vec<String> = detection.no_port.iter().map(|d| sanitize_path(d)).collect();
        out.push_str(&format!(
            "No port found for: {}. Add them to {} by hand\n(see docs/configuration.md).\n",
            dirs.join(", "),
            file_name(path)
        ));
    }
    if !detection.skipped.is_empty() {
        let skipped: Vec<String> = detection.skipped.iter().map(Skipped::to_string).collect();
        out.push_str(&format!("Skipped entries: {}.\n", skipped.join("; ")));
    }
    let (check, open) = if path == DEFAULT_CONFIG_PATH {
        (format!("{runner} --check"), runner.to_string())
    } else {
        (
            format!("{runner} --check {shown}"),
            format!("{runner} {shown}"),
        )
    };
    out.push_str(&format!(
        "Next: run `{check}`, then `{open}`. To start it with your dev command, see \
         docs/launching.md.\n"
    ));
    out
}

/// The file name of `path`, escaped, for "Add them to devusher.json".
fn file_name(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    sanitize_path(&name)
}

/// The error printed (after `devusher: `) when the file exists.
pub fn exists_message(path: &str) -> String {
    format!(
        "{} already exists (use --force to overwrite)",
        sanitize_path(path)
    )
}

/// The error printed (after `devusher: `) when the file cannot be written.
pub fn write_error_message(path: &str, err: &io::Error) -> String {
    format!("cannot write {}: {err}", sanitize_path(path))
}

/// Writes the config. Without `force` the file must not exist (checked
/// atomically: an existing file fails with `AlreadyExists`).
pub fn write_config(path: &Path, text: &str, force: bool) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options.open(path)?.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests;
