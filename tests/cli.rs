//! Runs the real binary in its headless modes. Nothing here opens a window or
//! uses the external network: every check targets 127.0.0.1 or localhost, a
//! fake HTTP server started by the test, or a fake Docker daemon on a unix
//! socket in a temporary directory (never the real Docker).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_devusher");
/// Far above any headless run; reaching it means the binary did not exit
/// (for example because it opened a window).
const RUN_TIMEOUT: Duration = Duration::from_secs(10);

const MISSING_DEFAULT: &str = "devusher: no config found at ./devusher.json\n  \
     Create one (see the README) or pass a path: devusher path/to/devusher.json\n";

const BAD_PORT: &str = "devusher: services.json: service #1 \"A\": \"tcp\" must be a port number \
                        between 1 and 65535 (the host is always localhost)\n";

/// A fresh directory per test, removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> TempDir {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-{test}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn write(&self, file: &str, contents: &str) -> &Path {
        fs::write(self.0.join(file), contents).unwrap();
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn devusher(dir: &Path, args: &[&str]) -> Run {
    devusher_with_env(dir, args, &[])
}

fn devusher_with_env(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut child = Command::new(BIN)
        .args(args)
        .envs(env.iter().copied())
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > RUN_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("devusher {args:?} did not exit within {RUN_TIMEOUT:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    let output = child.wait_with_output().unwrap();
    Run {
        code: output
            .status
            .code()
            .expect("devusher was killed by a signal"),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|err| panic!("{err}: {text}"))
}

/// A port nothing listens on (bound once, then released).
fn closed_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

const LIST_CONFIG: &str = r#"{
  "services": [
    { "name": "Web", "url": "http://127.0.0.1:3000" },
    { "name": "Postgres", "tcp": 5432 },
    { "name": "Docs \"v2\" ✓", "url": "https://docs.example.com", "check": "none" }
  ]
}"#;

#[test]
fn version_exits_0() {
    let dir = TempDir::new("version");
    for flag in ["--version", "-V"] {
        let run = devusher(&dir.0, &[flag]);
        assert_eq!(run.code, 0, "{flag}");
        assert_eq!(
            run.stdout,
            format!("devusher {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(run.stderr, "");
    }
}

#[test]
fn help_exits_0_and_lists_the_options() {
    let dir = TempDir::new("help");
    let run = devusher(&dir.0, &["--help"]);
    assert_eq!(run.code, 0);
    assert_eq!(run.stderr, "");
    for needle in [
        "config file (default ./devusher.json, or the nearest\n                       \
         one in a parent directory up to the repository root)",
        "--config <path>",
        "--config=<path>",
        "--list",
        "--check",
        "--json",
        "-v, --verbose",
        "--help",
        "--version",
        "Exit codes:",
        "3  --check: at least one service is down",
        "Example:",
        "devusher init [--force] [path]",
    ] {
        assert!(run.stdout.contains(needle), "missing {needle:?}");
    }
    assert_eq!(devusher(&dir.0, &["-h"]).stdout, run.stdout);
}

#[test]
fn list_prints_aligned_text() {
    let dir = TempDir::new("list");
    let dir = dir.write("services.json", LIST_CONFIG);
    let run = devusher(dir, &["--list", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "\
Web          -  http://127.0.0.1:3000     tcp   tab
Postgres     -  tcp 5432                  tcp   no tab
Docs \"v2\" ✓  -  https://docs.example.com  none  tab
"
    );
}

#[test]
fn list_json_prints_the_documented_shape() {
    let dir = TempDir::new("list-json");
    let dir = dir.write("services.json", LIST_CONFIG);
    let run = devusher(dir, &["--list", "--json", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        json(&run.stdout),
        json!([
            { "name": "Web", "group": null, "url": "http://127.0.0.1:3000", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Postgres", "group": null, "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Docs \"v2\" ✓", "group": null, "url": "https://docs.example.com",
              "tcp": null, "check": "none", "has_tab": true }
        ])
    );
}

/// Interleaved groups, an ungrouped service first, a blank group and a
/// padded one.
const GROUPED_CONFIG: &str = r#"{
  "services": [
    { "name": "Mail", "url": "http://127.0.0.1:8025" },
    { "name": "Web", "group": "Apps", "url": "http://127.0.0.1:3000" },
    { "name": "Postgres", "group": "Data", "tcp": 5432 },
    { "name": "Api", "group": " Apps ", "url": "http://127.0.0.1:3001" },
    { "name": "Redis", "group": "  ", "tcp": 6379 }
  ]
}"#;

#[test]
fn list_shows_groups_in_config_order() {
    let dir = TempDir::new("list-groups");
    let dir = dir.write("services.json", GROUPED_CONFIG);
    let run = devusher(dir, &["--list", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "\
Mail      -     http://127.0.0.1:8025  tcp  tab
Web       Apps  http://127.0.0.1:3000  tcp  tab
Postgres  Data  tcp 5432               tcp  no tab
Api       Apps  http://127.0.0.1:3001  tcp  tab
Redis     -     tcp 6379               tcp  no tab
"
    );
}

#[test]
fn list_json_has_the_group_after_the_name() {
    let dir = TempDir::new("list-groups-json");
    let dir = dir.write("services.json", GROUPED_CONFIG);
    let run = devusher(dir, &["--list", "--json", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        json(&run.stdout),
        json!([
            { "name": "Mail", "group": null, "url": "http://127.0.0.1:8025", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Web", "group": "Apps", "url": "http://127.0.0.1:3000", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Postgres", "group": "Data", "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Api", "group": "Apps", "url": "http://127.0.0.1:3001", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Redis", "group": null, "url": null, "tcp": 6379,
              "check": "tcp", "has_tab": false }
        ])
    );
    let first = run.stdout.lines().nth(2).unwrap_or_default();
    let second = run.stdout.lines().nth(3).unwrap_or_default();
    assert!(
        first.contains("\"name\"") && second.contains("\"group\""),
        "{}",
        run.stdout
    );
}

#[test]
fn check_output_ignores_groups() {
    let up = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = up.local_addr().unwrap().port();
    let dir = TempDir::new("check-groups");
    let config = format!(
        r#"{{"services":[
          {{"name":"Loose","url":"http://127.0.0.1:{port}"}},
          {{"name":"Web","group":"Apps","url":"http://127.0.0.1:{port}"}}
        ]}}"#
    );
    let dir = dir.write("services.json", &config);
    let run = devusher(dir, &["--check", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("up  Loose  127.0.0.1:{port}\nup  Web    127.0.0.1:{port}\n")
    );
    let run = devusher(dir, &["--check", "--json", "services.json"]);
    assert_eq!(
        json(&run.stdout),
        json!([
            { "name": "Loose", "status": "up", "target": format!("127.0.0.1:{port}") },
            { "name": "Web", "status": "up", "target": format!("127.0.0.1:{port}") }
        ])
    );
    drop(up);
}

#[test]
fn list_reads_the_default_config_in_the_working_directory() {
    let dir = TempDir::new("list-default");
    let dir = dir.write("devusher.json", LIST_CONFIG);
    let run = devusher(dir, &["--list"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("Web "));
}

/// A config with one service up, one down and one without a check.
fn mixed_config(up: u16, down: u16) -> String {
    format!(
        r#"{{"services":[
          {{"name":"Web","url":"http://127.0.0.1:{up}/app"}},
          {{"name":"Db","tcp":{down}}},
          {{"name":"Docs","url":"http://127.0.0.1:{up}","check":"none"}}
        ]}}"#
    )
}

#[test]
fn check_reports_up_down_unknown_and_exits_3() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up = listener.local_addr().unwrap().port();
    let down = closed_port();
    let dir = TempDir::new("check");
    let dir = dir.write("services.json", &mixed_config(up, down));

    let run = devusher(dir, &["--check", "services.json"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!(
            "up       Web   127.0.0.1:{up}\n\
             down     Db    localhost:{down}\n\
             unknown  Docs  -\n"
        )
    );

    let run = devusher(dir, &["--check", "--json", "services.json"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(
        json(&run.stdout),
        json!([
            { "name": "Web", "status": "up", "target": format!("127.0.0.1:{up}") },
            { "name": "Db", "status": "down", "target": format!("localhost:{down}") },
            { "name": "Docs", "status": "unknown", "target": null }
        ])
    );
    drop(listener);
}

#[test]
fn check_exits_0_when_nothing_is_down() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up = listener.local_addr().unwrap().port();
    let dir = TempDir::new("check-up");
    let config = format!(
        r#"{{"services":[
          {{"name":"Web","url":"http://127.0.0.1:{up}"}},
          {{"name":"Off","url":"http://127.0.0.1:{up}","check":"none"}}
        ]}}"#
    );
    let dir = dir.write("services.json", &config);

    let run = devusher(dir, &["--check", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("up       Web  127.0.0.1:{up}\nunknown  Off  -\n")
    );
    drop(listener);
}

#[test]
fn invalid_config_exits_1_with_one_line() {
    let dir = TempDir::new("invalid");
    let dir = dir.write("services.json", r#"{"services":[{"name":"A","tcp":0}]}"#);
    for args in [
        &["--list", "services.json"][..],
        &["--check", "services.json"],
        &["--check", "--json", "services.json"],
        // Window mode fails on the config before any window code runs.
        &["services.json"],
    ] {
        let run = devusher(dir, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, BAD_PORT, "{args:?}");
    }
}

#[test]
fn unreadable_explicit_config_exits_1() {
    let dir = TempDir::new("missing-explicit");
    let run = devusher(&dir.0, &["--list", "nope.json"]);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.starts_with("devusher: cannot read nope.json: "),
        "{}",
        run.stderr
    );
    assert_eq!(run.stderr.lines().count(), 1);
}

#[test]
fn missing_default_config_keeps_the_existing_message() {
    let dir = TempDir::new("missing-default");
    // The test directory is inside this repository: its own `.git` makes it
    // the root, so nothing above it is searched.
    fs::create_dir(dir.0.join(".git")).unwrap();
    for args in [&[][..], &["--list"], &["--check", "--json"]] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, MISSING_DEFAULT, "{args:?}");
    }
}

// --- finding devusher.json in parent directories ---

impl TempDir {
    /// Like `new`, but in the system temporary directory, outside this
    /// repository.
    fn outside_repo(test: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("devusher-cli-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// Creates the directory `path` (relative) and returns it.
    fn dir(&self, path: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// The directory as the binary sees it from inside (symlinks resolved).
    fn real(&self, path: &str) -> String {
        without_verbatim_prefix(
            &fs::canonicalize(self.0.join(path))
                .unwrap()
                .display()
                .to_string(),
        )
    }
}

/// `fs::canonicalize` returns verbatim paths on Windows (`\\?\C:\...`,
/// `\\?\UNC\server\share\...`); the current directory the binary prints never
/// has that prefix.
fn without_verbatim_prefix(path: &str) -> String {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

/// `path`, written with `/`, as the binary shows a relative path on this
/// platform.
fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// A config whose `https://` http check makes every mode print a warning
/// that names the config file.
fn warning_config(port: u16) -> String {
    format!(
        r#"{{"services":[{{"name":"Secure","url":"https://127.0.0.1:{port}","check":"http"}}]}}"#
    )
}

fn https_warning(path: &str) -> String {
    format!(
        "devusher: warning: {path}: service #1 \"Secure\": check \"http\" does not support \
         https:// yet; checking the port with tcp instead\n"
    )
}

fn missing_upward(start: &str, root: &str) -> String {
    format!(
        "devusher: no devusher.json found in {start} or its parent directories up to {root}\n  \
         Create one (see the README) or pass a path: devusher path/to/devusher.json\n"
    )
}

#[test]
fn list_and_check_find_the_config_at_the_repository_root() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let repo = TempDir::new("discover-root");
    repo.dir(".git");
    repo.write("devusher.json", &warning_config(port));
    repo.dir("apps/web");

    for (from, shown) in [
        ("", "./devusher.json".to_string()),
        ("apps", native("../devusher.json")),
        ("apps/web", native("../../devusher.json")),
    ] {
        let shown = shown.as_str();
        let dir = repo.0.join(from);
        let run = devusher(&dir, &["--list"]);
        assert_eq!(run.code, 0, "{from}: {}", run.stderr);
        assert_eq!(run.stderr, https_warning(shown), "{from}");
        assert_eq!(
            run.stdout,
            format!("Secure  -  https://127.0.0.1:{port}  tcp  tab\n"),
            "{from}"
        );

        let run = devusher(&dir, &["--check"]);
        assert_eq!(run.code, 0, "{from}: {}", run.stderr);
        assert_eq!(run.stderr, https_warning(shown), "{from}");
        assert_eq!(
            run.stdout,
            format!("up  Secure  127.0.0.1:{port}\n"),
            "{from}"
        );

        let run = devusher(&dir, &["--check", "--json"]);
        assert_eq!(run.code, 0, "{from}: {}", run.stderr);
        assert_eq!(
            json(&run.stdout),
            json!([{ "name": "Secure", "status": "up", "target": format!("127.0.0.1:{port}") }]),
            "{from}"
        );
    }
    drop(listener);
}

#[test]
fn a_git_file_marks_the_root_and_errors_show_the_found_path() {
    let repo = TempDir::new("discover-git-file");
    repo.write(".git", "gitdir: /elsewhere/acme/.git/worktrees/acme\n");
    repo.write("devusher.json", r#"{"services":[{"name":"A","tcp":0}]}"#);
    let tools = repo.dir("tools/devusher");
    for args in MODES {
        let run = devusher(&tools, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(
            run.stderr,
            format!(
                "devusher: {}: service #1 \"A\": \"tcp\" must be a port number \
                 between 1 and 65535 (the host is always localhost)\n",
                native("../../devusher.json")
            ),
            "{args:?}"
        );
    }
}

#[test]
fn a_config_above_the_repository_root_is_not_used() {
    let dir = TempDir::new("discover-above-root");
    dir.write("devusher.json", LIST_CONFIG);
    dir.dir("acme/.git");
    dir.dir("acme/apps/web");
    let expected = missing_upward(&dir.real("acme/apps/web"), &dir.real("acme"));
    for args in MODES {
        let run = devusher(&dir.0.join("acme/apps/web"), args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, expected, "{args:?}");
    }
}

#[test]
fn a_given_path_skips_the_search() {
    let repo = TempDir::new("discover-explicit");
    repo.dir(".git");
    repo.write("devusher.json", LIST_CONFIG);
    let apps = repo.dir("apps");
    fs::write(apps.join("grouped.json"), GROUPED_CONFIG).unwrap();

    let found = devusher(&apps, &["--list"]);
    assert_eq!(found.code, 0, "{}", found.stderr);
    assert!(found.stdout.starts_with("Web "), "{}", found.stdout);

    let given = devusher(&apps, &["--list", "grouped.json"]);
    assert_eq!(given.code, 0, "{}", given.stderr);
    assert!(given.stdout.starts_with("Mail "), "{}", given.stdout);
    for args in [
        &["-c", "grouped.json", "--list"][..],
        &["--list", "--config", "grouped.json"],
        &["--list", "--config=grouped.json"],
    ] {
        let run = devusher(&apps, args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
        assert_eq!(run.stdout, given.stdout, "{args:?}");
    }

    for args in [
        &["--list", "missing.json"][..],
        &["--list", "-c", "missing.json"],
        &["--check", "--config", "devusher.json"],
    ] {
        let run = devusher(&apps, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        let file = args.last().unwrap();
        assert!(
            run.stderr
                .starts_with(&format!("devusher: cannot read {file}: ")),
            "{args:?}: {}",
            run.stderr
        );
        assert_eq!(run.stderr.lines().count(), 1, "{args:?}");
    }
}

#[test]
fn outside_a_repository_only_the_current_directory_is_checked() {
    let dir = TempDir::outside_repo("outside");
    if let Some(repo) = dir.0.ancestors().find(|d| d.join(".git").exists()) {
        eprintln!(
            "skipped: the temporary directory is inside {}",
            repo.display()
        );
        return;
    }
    dir.write("devusher.json", LIST_CONFIG);
    let sub = dir.dir("apps/web");
    for args in MODES {
        let run = devusher(&sub, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, MISSING_DEFAULT, "{args:?}");
    }
    let run = devusher(&dir.0, &["--list"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("Web "), "{}", run.stdout);
}

#[cfg(unix)]
#[test]
fn a_directory_or_broken_symlink_named_devusher_json_is_skipped() {
    use std::os::unix::fs::symlink;

    let repo = TempDir::new("discover-skip");
    repo.dir(".git");
    repo.write("devusher.json", LIST_CONFIG);
    repo.dir("apps/devusher.json");
    let web = repo.dir("apps/web");
    symlink(web.join("missing.json"), web.join("devusher.json")).unwrap();
    let run = devusher(&web, &["--list", "-v"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(run.stdout.starts_with("Web "), "{}", run.stdout);

    let linked = repo.dir("tools/devusher");
    symlink(repo.0.join("devusher.json"), linked.join("devusher.json")).unwrap();
    fs::write(
        repo.0.join("devusher.json"),
        r#"{"services":[{"name":"A","tcp":0}]}"#,
    )
    .unwrap();
    let run = devusher(&linked, &["--list"]);
    assert_eq!(run.code, 1);
    assert!(
        run.stderr.starts_with("devusher: ./devusher.json: "),
        "a symlink to a regular file is used: {}",
        run.stderr
    );
}

#[test]
fn usage_errors_exit_1_with_a_hint() {
    let dir = TempDir::new("usage");
    for (args, message) in [
        (&["--x"][..], "unknown option '--x'"),
        (
            &["--list", "--check"],
            "--list and --check cannot be used together",
        ),
        (&["--json"], "--json needs --list or --check"),
        (&["--list", "--config"], "option '--config' needs a value"),
        (&["--list", "--config="], "option '--config' needs a value"),
        (&["--list=1"], "unknown option '--list=1'"),
        (
            &["--list", "a.json", "--config", "b.json"],
            "give the config path once, either as [path] or with --config",
        ),
    ] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(
            run.stderr,
            format!("devusher: {message}. Try: devusher --help\n"),
            "{args:?}"
        );
    }
}

#[test]
fn list_with_verbose_prints_exactly_the_same() {
    let dir = TempDir::new("list-verbose");
    let dir = dir.write("services.json", GROUPED_CONFIG);
    for mode in [&["--list"][..], &["--list", "--json"]] {
        let plain = devusher(dir, &[mode, &["services.json"]].concat());
        assert_eq!(plain.code, 0, "{}", plain.stderr);
        assert_eq!(plain.stderr, "");
        for args in [
            [mode, &["--verbose", "services.json"]].concat(),
            [&["-v"], mode, &["services.json"]].concat(),
            [mode, &["services.json", "-v"]].concat(),
        ] {
            let run = devusher(dir, &args);
            assert_eq!(run.code, 0, "{args:?}");
            assert_eq!(run.stdout, plain.stdout, "{args:?}");
            assert_eq!(run.stderr, "", "{args:?}");
        }
    }
}

#[test]
fn check_with_verbose_prints_exactly_the_same() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up = listener.local_addr().unwrap().port();
    let down = closed_port();
    let dir = TempDir::new("check-verbose");
    let dir = dir.write("services.json", &mixed_config(up, down));
    for mode in [&["--check"][..], &["--check", "--json"]] {
        let plain = devusher(dir, &[mode, &["services.json"]].concat());
        assert_eq!(plain.code, 3, "{}", plain.stderr);
        assert_eq!(plain.stderr, "");
        for args in [
            [mode, &["--verbose", "services.json"]].concat(),
            [&["-v"], mode, &["services.json"]].concat(),
        ] {
            let run = devusher(dir, &args);
            assert_eq!(run.code, 3, "{args:?}");
            assert_eq!(run.stdout, plain.stdout, "{args:?}");
            assert_eq!(run.stderr, "", "{args:?}");
        }
    }
    drop(listener);
}

#[test]
fn verbose_keeps_the_config_warnings_and_adds_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = TempDir::new("verbose-warning");
    let config = format!(
        r#"{{"services":[{{"name":"Secure","url":"https://127.0.0.1:{port}","check":"http"}}]}}"#
    );
    let dir = dir.write("services.json", &config);
    for mode in ["--list", "--check"] {
        let plain = devusher(dir, &[mode, "services.json"]);
        let run = devusher(dir, &[mode, "-v", "services.json"]);
        assert_eq!(run.code, plain.code, "{mode}");
        assert_eq!(run.stdout, plain.stdout, "{mode}");
        assert_eq!(run.stderr, plain.stderr, "{mode}");
        assert_eq!(run.stderr.lines().count(), 1, "{mode}: {}", run.stderr);
    }
    drop(listener);
}

#[test]
fn verbose_with_a_usage_error_exits_1() {
    let dir = TempDir::new("verbose-usage");
    for (args, message) in [
        (&["--verbose=x"][..], "unknown option '--verbose=x'"),
        (&["--list", "-v=1"], "unknown option '-v=1'"),
        (&["-v", "--nope"], "unknown option '--nope'"),
        (
            &["--verbose", "--list", "--check"],
            "--list and --check cannot be used together",
        ),
        (&["-v", "--json"], "--json needs --list or --check"),
        (
            &["--check", "-v", "--config"],
            "option '--config' needs a value",
        ),
    ] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(
            run.stderr,
            format!("devusher: {message}. Try: devusher --help\n"),
            "{args:?}"
        );
    }
}

#[test]
fn verbose_window_with_an_invalid_config_exits_1_before_logging() {
    let dir = TempDir::new("verbose-invalid");
    let dir = dir.write("services.json", r#"{"services":[{"name":"A","tcp":0}]}"#);
    let run = devusher(dir, &["--verbose", "services.json"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, BAD_PORT);
}

#[test]
fn config_option_and_positional_path_behave_the_same() {
    let dir = TempDir::new("config-option");
    let dir = dir.write("services.json", LIST_CONFIG);
    let positional = devusher(dir, &["--list", "services.json"]);
    assert_eq!(positional.code, 0, "{}", positional.stderr);
    for args in [
        &["--list", "--config", "services.json"][..],
        &["-c", "services.json", "--list"],
    ] {
        let run = devusher(dir, args);
        assert_eq!(run.code, 0, "{args:?}");
        assert_eq!(run.stdout, positional.stdout, "{args:?}");
    }

    let bad = dir.join("bad.json");
    fs::write(&bad, "{").unwrap();
    let positional = devusher(dir, &["--check", "bad.json"]);
    let option = devusher(dir, &["--check", "--config", "bad.json"]);
    assert_eq!(positional.code, 1);
    assert_eq!(option.code, 1);
    assert_eq!(positional.stderr, option.stderr);
}

#[test]
fn config_equals_form_behaves_like_config_option() {
    let dir = TempDir::new("config-equals");
    let dir = dir.write("services.json", LIST_CONFIG);
    for mode in [&["--list"][..], &["--list", "--json"]] {
        let separated = devusher(dir, &[mode, &["--config", "services.json"]].concat());
        let equals = devusher(dir, &[mode, &["--config=services.json"]].concat());
        assert_eq!(separated.code, 0, "{}", separated.stderr);
        assert_eq!(equals.code, 0, "{}", equals.stderr);
        assert_eq!(equals.stdout, separated.stdout);
        assert_eq!(equals.stderr, "");
    }

    let missing = devusher(dir, &["--check", "--config=nope.json"]);
    assert_eq!(missing.code, 1);
    assert_eq!(
        missing.stderr,
        devusher(dir, &["--check", "--config", "nope.json"]).stderr
    );
}

/// Request lines (`GET /path HTTP/1.1`) received by a fake server.
type RequestLog = Arc<Mutex<Vec<String>>>;

/// Reads a request head, returning its request line. Reading the whole head
/// keeps the close from resetting the connection.
fn read_request_line(stream: impl std::io::Read) -> String {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    let _ = reader.read_line(&mut first);
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
        line.clear();
    }
    first.trim_end().to_string()
}

/// A fake HTTP server on 127.0.0.1: `/ok` answers 200, `/missing` 404,
/// `/boom` 500, `/unavailable` 503 and `/hang` never answers. It records every request line.
fn fake_http_server() -> (u16, RequestLog) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = RequestLog::default();
    let seen = Arc::clone(&log);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let seen = Arc::clone(&seen);
            thread::spawn(move || {
                let mut stream = stream;
                let request = read_request_line(&stream);
                seen.lock().unwrap().push(request.clone());
                let status = match request.split(' ').nth(1) {
                    Some("/ok") => "200 OK",
                    Some("/missing") => "404 Not Found",
                    Some("/boom") => "500 Internal Server Error",
                    Some("/unavailable") => "503 Service Unavailable",
                    Some("/hang") => {
                        // Far longer than the check's timeout_ms.
                        thread::sleep(Duration::from_secs(5));
                        return;
                    }
                    _ => "418 I'm a teapot",
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi"
                );
            });
        }
    });
    (port, log)
}

#[test]
fn check_http_up_below_500_down_otherwise_and_honors_path() {
    let (port, log) = fake_http_server();
    let closed = closed_port();
    let dir = TempDir::new("check-http");
    let config = format!(
        r#"{{"services":[
          {{"name":"Ok","url":"http://127.0.0.1:{port}/app","check":"http","path":"/ok"}},
          {{"name":"Missing","url":"http://127.0.0.1:{port}/missing","check":"http"}},
          {{"name":"Boom","url":"http://127.0.0.1:{port}","check":"http","path":"/boom"}},
          {{"name":"Hang","url":"http://127.0.0.1:{port}","check":"http","path":"/hang","timeout_ms":300}},
          {{"name":"Refused","url":"http://127.0.0.1:{closed}/","check":"http"}}
        ]}}"#
    );
    let dir = dir.write("services.json", &config);

    let start = Instant::now();
    let run = devusher(dir, &["--check", "services.json"]);
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!(
            "up    Ok       http://127.0.0.1:{port}/ok\n\
             up    Missing  http://127.0.0.1:{port}/missing\n\
             down  Boom     http://127.0.0.1:{port}/boom\n\
             down  Hang     http://127.0.0.1:{port}/hang\n\
             down  Refused  http://127.0.0.1:{closed}/\n"
        )
    );

    let mut requests = log.lock().unwrap().clone();
    requests.sort();
    assert_eq!(
        requests,
        [
            "GET /boom HTTP/1.1",
            "GET /hang HTTP/1.1",
            "GET /missing HTTP/1.1",
            "GET /ok HTTP/1.1",
        ]
    );

    let run = devusher(dir, &["--check", "--json", "services.json"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(
        json(&run.stdout),
        json!([
            { "name": "Ok", "status": "up", "target": format!("http://127.0.0.1:{port}/ok") },
            { "name": "Missing", "status": "up", "target": format!("http://127.0.0.1:{port}/missing") },
            { "name": "Boom", "status": "down", "target": format!("http://127.0.0.1:{port}/boom") },
            { "name": "Hang", "status": "down", "target": format!("http://127.0.0.1:{port}/hang") },
            { "name": "Refused", "status": "down", "target": format!("http://127.0.0.1:{closed}/") }
        ])
    );

    let run = devusher(dir, &["--list", "--json", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let list = json(&run.stdout);
    for entry in list.as_array().unwrap() {
        assert_eq!(entry["check"], "http", "{entry}");
        assert_eq!(entry.as_object().unwrap().len(), 6, "no new field: {entry}");
    }
}

#[test]
fn check_http_503_is_down_and_exits_3() {
    let (port, log) = fake_http_server();
    let dir = TempDir::new("check-http-503");
    let config = format!(
        r#"{{"services":[{{"name":"Api","url":"http://127.0.0.1:{port}","check":"http","path":"/unavailable"}}]}}"#
    );
    let dir = dir.write("services.json", &config);

    let run = devusher(dir, &["--check", "services.json"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!("down  Api  http://127.0.0.1:{port}/unavailable\n")
    );

    let run = devusher(dir, &["--check", "--json", "services.json"]);
    assert_eq!(run.code, 3, "{}", run.stderr);
    assert_eq!(
        json(&run.stdout),
        json!([{ "name": "Api", "status": "down",
                 "target": format!("http://127.0.0.1:{port}/unavailable") }])
    );
    assert_eq!(
        *log.lock().unwrap(),
        ["GET /unavailable HTTP/1.1", "GET /unavailable HTTP/1.1"]
    );
}

#[test]
fn check_http_exits_0_when_every_check_answers_below_500() {
    let (port, _) = fake_http_server();
    let dir = TempDir::new("check-http-up");
    let config = format!(
        r#"{{"services":[{{"name":"Ok","url":"http://127.0.0.1:{port}","check":"http","path":"/ok"}}]}}"#
    );
    let dir = dir.write("services.json", &config);
    let run = devusher(dir, &["--check", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("up  Ok  http://127.0.0.1:{port}/ok\n"));
}

#[test]
fn check_http_on_https_warns_once_and_checks_tcp() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = TempDir::new("check-https");
    let config = format!(
        r#"{{"services":[{{"name":"Secure","url":"https://127.0.0.1:{port}","check":"http","path":"/health"}}]}}"#
    );
    let dir = dir.write("services.json", &config);
    let warning = "devusher: warning: services.json: service #1 \"Secure\": check \"http\" does \
                   not support https:// yet; checking the port with tcp instead\n";

    let run = devusher(dir, &["--list", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, warning);
    assert_eq!(
        run.stdout,
        format!("Secure  -  https://127.0.0.1:{port}  tcp  tab\n")
    );

    let run = devusher(dir, &["--check", "--json", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, warning);
    assert_eq!(
        json(&run.stdout),
        json!([{ "name": "Secure", "status": "up", "target": format!("127.0.0.1:{port}") }])
    );
    drop(listener);
}

#[test]
fn new_config_errors_exit_1_with_one_line() {
    let dir = TempDir::new("invalid-new");
    for (service, message) in [
        (
            r#"{"name":"X","url":"http://localhost:1","path":"/health"}"#,
            r#"service #1 "X": "path" only applies to check "http""#,
        ),
        (
            r#"{"name":"X","check":"docker"}"#,
            r#"service #1 "X": check "docker" needs a "container""#,
        ),
        (
            r#"{"name":"X","check":"docker","container":"../etc"}"#,
            r#"service #1 "X": "container" must be a container name (a letter or digit, then letters, digits, "_", "." or "-")"#,
        ),
    ] {
        dir.write("services.json", &format!(r#"{{"services":[{service}]}}"#));
        let run = devusher(&dir.0, &["--check", "services.json"]);
        assert_eq!(run.code, 1, "{service}");
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, format!("devusher: services.json: {message}\n"));
    }
}

/// Every way to run devusher on a config: the window (which fails on the
/// config before any window code runs), `--list` and `--check`.
const MODES: [&[&str]; 6] = [
    &[],
    &["--verbose"],
    &["--list"],
    &["--list", "--json"],
    &["--check"],
    &["--check", "--json"],
];

/// Runs every mode on `config` and returns the one stderr they all print,
/// after checking that each exits 1 and prints nothing on stdout.
fn same_error_in_every_mode(dir: &Path, config: &str) -> String {
    let mut stderr: Option<String> = None;
    for mode in MODES {
        let args = [mode, &["-c", config]].concat();
        let run = devusher(dir, &args);
        assert_eq!(run.code, 1, "{args:?}: {}", run.stderr);
        assert_eq!(run.stdout, "", "{args:?}");
        match &stderr {
            None => stderr = Some(run.stderr),
            Some(first) => assert_eq!(&run.stderr, first, "{args:?}"),
        }
    }
    stderr.unwrap()
}

#[test]
fn a_broken_config_prints_the_same_line_in_every_mode() {
    let dir = TempDir::new("same-error");
    let known = "known fields: name, group, url, tcp, check, path, timeout_ms, container";
    for (contents, problem) in [
        (
            r#"{"services":[{"name":"Web","url":"http://localhost:3000","chek":"http"}]}"#,
            format!(r#"service #1 "Web": unknown field "chek" ({known})"#),
        ),
        (
            r#"{"services":[{"name":"DB","tcp":"5432"}]}"#,
            r#"service #1 "DB": "tcp" must be a port number between 1 and 65535 (the host is always localhost)"#.to_string(),
        ),
        (
            r#"{"services":[{"name":"DB","tcp":99999999999999999999}]}"#,
            r#"service #1 "DB": "tcp" must be a port number between 1 and 65535 (the host is always localhost)"#.to_string(),
        ),
        (
            r#"{"services":[{"name":"Web","url":"http://localhost:3000","group":1}]}"#,
            r#"service #1 "Web": "group" must be a string"#.to_string(),
        ),
        (
            r#"[[["Web",null,"http://localhost:3000",null,null,null,null,null]]]"#,
            r#"the config must be a JSON object like {"services": [...]}, found an array"#
                .to_string(),
        ),
        (
            r#"{"services":["Web"]}"#,
            r#"service #1 must be an object like {"name": "...", "url": "..."}"#.to_string(),
        ),
        (
            r#"{"services":[{"name":"Web","url":"http://localhost:3000"},]}"#,
            "invalid JSON at line 1 column 59: trailing comma".to_string(),
        ),
    ] {
        dir.write("services.json", contents);
        let stderr = same_error_in_every_mode(&dir.0, "services.json");
        assert_eq!(stderr, format!("devusher: services.json: {problem}\n"), "{contents}");
    }

    dir.write("services.json", " \n ");
    assert_eq!(
        same_error_in_every_mode(&dir.0, "services.json"),
        "devusher: services.json is empty; expected {\"services\": [...]}\n"
    );
    fs::write(
        dir.0.join("services.json"),
        b"{\"services\":[{\"name\":\"W\xffb\",\"tcp\":1}]}",
    )
    .unwrap();
    assert_eq!(
        same_error_in_every_mode(&dir.0, "services.json"),
        "devusher: services.json is not valid UTF-8\n"
    );
}

#[test]
fn a_utf8_bom_is_accepted() {
    let dir = TempDir::new("bom");
    let mut contents = b"\xef\xbb\xbf".to_vec();
    contents.extend_from_slice(LIST_CONFIG.as_bytes());
    fs::write(dir.0.join("services.json"), contents).unwrap();
    let run = devusher(&dir.0, &["--list", "services.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(run.stdout.starts_with("Web "), "{}", run.stdout);
}

/// Text that would clear the screen and forge a line of its own if it
/// reached the terminal raw.
const HOSTILE_JSON: &str = r"x\n\u001b[2J\u202edevusher: ok";
const HOSTILE: &str = "x\n\u{1b}[2J\u{202e}devusher: ok";
/// The part of `HOSTILE` that every platform allows in a file name: Windows
/// forbids control characters and `:`, but not bidi overrides.
const HOSTILE_NAME: &str = "x[2J\u{202e}devusher ok\u{2066}";

#[test]
fn config_text_never_reaches_stderr_raw() {
    let dir = TempDir::new("injection");
    let bidi_file = format!("{HOSTILE_NAME}.json");
    let invalid = r#"{"services":[{"name":"A","tcp":0}]}"#.to_string();
    let mut cases = vec![
        (
            "name.json",
            format!(r#"{{"services":[{{"name":"{HOSTILE_JSON}","tcp":1}}]}}"#),
        ),
        (
            "check.json",
            format!(r#"{{"services":[{{"name":"Web","tcp":1,"check":"{HOSTILE_JSON}"}}]}}"#),
        ),
        (
            "field.json",
            format!(r#"{{"services":[{{"name":"Web","tcp":1,"{HOSTILE_JSON}":1}}]}}"#),
        ),
        (
            "group.json",
            format!(r#"{{"services":[{{"name":"Web","tcp":1,"group":"{HOSTILE_JSON}"}}]}}"#),
        ),
        (bidi_file.as_str(), invalid.clone()),
    ];
    // Windows cannot create a file whose name has control characters or `:`.
    let hostile_file = cfg!(unix).then(|| format!("{HOSTILE}.json"));
    cases.extend(hostile_file.as_deref().map(|file| (file, invalid.clone())));
    for (file, contents) in cases {
        dir.write(file, &contents);
        let stderr = same_error_in_every_mode(&dir.0, file);
        let line = stderr
            .strip_suffix('\n')
            .unwrap_or_else(|| panic!("{stderr:?}"));
        assert!(
            !line.chars().any(|c| c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
            "{file:?}: {stderr:?}"
        );
        assert_eq!(stderr.lines().count(), 1, "{file:?}: {stderr:?}");
        assert!(stderr.starts_with("devusher: "), "{stderr:?}");
    }

    // A missing file named with the hostile text: the read error is one line too.
    let missing = format!("missing-{HOSTILE}.json");
    let run = devusher(&dir.0, &["--list", "-c", &missing]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stderr.lines().count(), 1, "{:?}", run.stderr);
    assert!(
        run.stderr
            .starts_with(r"devusher: cannot read missing-x\n\u{1b}[2J\u{202e}devusher: ok.json: "),
        "{:?}",
        run.stderr
    );
}

#[cfg(unix)]
mod docker {
    use super::*;
    use std::os::unix::net::UnixListener;

    const RUNNING: &str = r#"{"Id":"abc","State":{"Status":"running","Running":true}}"#;

    fn container_json(health: &str) -> String {
        format!(
            r#"{{"State":{{"Status":"running","Running":true,"Health":{{"Status":"{health}"}}}}}}"#
        )
    }

    /// A directory for a unix socket. Socket paths are short (about 100
    /// bytes), so this is not under `CARGO_TARGET_TMPDIR`.
    struct SocketDir(PathBuf);

    impl SocketDir {
        fn new(test: &str) -> SocketDir {
            let path = std::env::temp_dir().join(format!("du-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            SocketDir(path)
        }
    }

    impl Drop for SocketDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A fake Docker daemon answering `GET /containers/<name>/json` at
    /// `socket`. Unknown containers get a 404; `chunky` is sent chunked.
    fn fake_docker(socket: &Path) -> RequestLog {
        let listener = UnixListener::bind(socket).unwrap();
        let log = RequestLog::default();
        let seen = Arc::clone(&log);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let request = read_request_line(&stream);
                seen.lock().unwrap().push(request.clone());
                let name = request
                    .strip_prefix("GET /containers/")
                    .and_then(|rest| rest.strip_suffix("/json HTTP/1.1"))
                    .unwrap_or_default();
                let body = match name {
                    "web" => RUNNING.to_string(),
                    "healthy" => container_json("healthy"),
                    "sick" => container_json("unhealthy"),
                    "booting" => container_json("starting"),
                    "stopped" => {
                        r#"{"State":{"Status":"exited","Running":false,"ExitCode":0}}"#.to_string()
                    }
                    "chunky" => {
                        let body = container_json("healthy");
                        let (a, b) = body.split_at(10);
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                             Transfer-Encoding: chunked\r\n\r\n\
                             {:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
                            a.len(),
                            b.len()
                        );
                        continue;
                    }
                    _ => {
                        let body = format!(r#"{{"message":"No such container: {name}"}}"#);
                        let _ = write!(
                            stream,
                            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        continue;
                    }
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        log
    }

    const DOCKER_CONFIG: &str = r#"{"services":[
      {"name":"Web","check":"docker","container":"web"},
      {"name":"Healthy","check":"docker","container":"healthy"},
      {"name":"Sick","check":"docker","container":"sick"},
      {"name":"Booting","check":"docker","container":"booting"},
      {"name":"Stopped","check":"docker","container":"stopped"},
      {"name":"Chunky","url":"http://127.0.0.1:1","check":"docker","container":"chunky"},
      {"name":"Gone","check":"docker","container":"gone"}
    ]}"#;

    #[test]
    fn check_docker_maps_the_container_state() {
        let sockets = SocketDir::new("state");
        let socket = sockets.0.join("d.sock");
        let log = fake_docker(&socket);
        let docker_host = format!("unix://{}", socket.display());
        let dir = TempDir::new("check-docker");
        let dir = dir.write("services.json", DOCKER_CONFIG);
        let env = [("DOCKER_HOST", docker_host.as_str())];

        let run = devusher_with_env(dir, &["--check", "services.json"], &env);
        assert_eq!(run.code, 3, "{}", run.stderr);
        assert_eq!(run.stderr, "");
        assert_eq!(
            run.stdout,
            "\
up    Web      docker:web
up    Healthy  docker:healthy
down  Sick     docker:sick
down  Booting  docker:booting
down  Stopped  docker:stopped
up    Chunky   docker:chunky
down  Gone     docker:gone
"
        );
        let mut requests = log.lock().unwrap().clone();
        requests.sort();
        assert_eq!(
            requests,
            [
                "GET /containers/booting/json HTTP/1.1",
                "GET /containers/chunky/json HTTP/1.1",
                "GET /containers/gone/json HTTP/1.1",
                "GET /containers/healthy/json HTTP/1.1",
                "GET /containers/sick/json HTTP/1.1",
                "GET /containers/stopped/json HTTP/1.1",
                "GET /containers/web/json HTTP/1.1",
            ]
        );

        let run = devusher_with_env(dir, &["--check", "--json", "services.json"], &env);
        assert_eq!(run.code, 3, "{}", run.stderr);
        let value = json(&run.stdout);
        assert_eq!(
            value[0],
            json!({ "name": "Web", "status": "up", "target": "docker:web" })
        );
        assert_eq!(
            value[6],
            json!({ "name": "Gone", "status": "down", "target": "docker:gone" })
        );

        let run = devusher(dir, &["--list", "services.json"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(
            run.stdout
                .starts_with("Web      -  -                   docker  no tab\n"),
            "{}",
            run.stdout
        );
        assert!(
            run.stdout
                .contains("Chunky   -  http://127.0.0.1:1  docker  tab\n"),
            "{}",
            run.stdout
        );
    }

    #[test]
    fn check_docker_is_down_when_the_daemon_is_unreachable() {
        let sockets = SocketDir::new("gone");
        let missing = format!("unix://{}", sockets.0.join("missing.sock").display());
        let dir = TempDir::new("check-docker-gone");
        let dir = dir.write(
            "services.json",
            r#"{"services":[{"name":"Web","check":"docker","container":"web"}]}"#,
        );
        for docker_host in [missing.as_str(), "tcp://127.0.0.1:1", "unix://"] {
            let run = devusher_with_env(
                dir,
                &["--check", "services.json"],
                &[("DOCKER_HOST", docker_host)],
            );
            assert_eq!(run.code, 3, "{docker_host}: {}", run.stderr);
            assert_eq!(run.stdout, "down  Web  docker:web\n", "{docker_host}");
        }
    }

    #[test]
    fn check_docker_exits_0_when_the_container_runs() {
        let sockets = SocketDir::new("up");
        let socket = sockets.0.join("d.sock");
        fake_docker(&socket);
        let docker_host = format!("unix://{}", socket.display());
        let dir = TempDir::new("check-docker-up");
        let dir = dir.write(
            "services.json",
            r#"{"services":[{"name":"Web","check":"docker","container":"web"}]}"#,
        );
        let run = devusher_with_env(
            dir,
            &["--check", "services.json"],
            &[("DOCKER_HOST", docker_host.as_str())],
        );
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(run.stdout, "up  Web  docker:web\n");
    }
}

#[test]
fn a_long_config_path_is_shown_in_full_in_every_mode() {
    let dir = TempDir::new("long-path");
    let file = format!("{}.json", "l".repeat(150));
    dir.write(&file, r#"{"services":[{"name":"A","tcp":0}]}"#);
    let stderr = same_error_in_every_mode(&dir.0, &file);
    assert_eq!(
        stderr,
        format!(
            "devusher: {file}: service #1 \"A\": \"tcp\" must be a port number between 1 and \
             65535 (the host is always localhost)\n"
        )
    );
}

// --- devusher init ---

impl TempDir {
    /// Writes `contents` at `path` (relative, `/`-separated), creating its
    /// directories.
    fn file(&self, path: &str, contents: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }
}

fn package_json(name: &str, dev: &str) -> String {
    format!(r#"{{"name":"{name}","private":true,"scripts":{{"dev":"{dev}","build":"tsc"}}}}"#)
}

const TEMPLATE: &str = r#"{
  "services": [
    {
      "name": "Web",
      "url": "http://localhost:3000"
    }
  ]
}
"#;

/// The acme pnpm monorepo: three apps with a port, one without, a UI
/// package without one, a package without a dev script and patterns that
/// are skipped or match nothing.
fn acme_pnpm(dir: &TempDir) {
    dir.file(
        "pnpm-workspace.yaml",
        "packages:\n  - 'apps/*'\n  - \"packages/*\"\n  - '!**/test/**'\n  - missing/*\n",
    );
    dir.file(
        "package.json",
        r#"{"name":"acme","private":true,"scripts":{"dev":"pnpm -r --parallel dev"}}"#,
    );
    dir.file(
        "apps/os/package.json",
        &package_json("@acme/os", "next dev -p 3000"),
    );
    dir.file(
        "apps/backoffice/package.json",
        &package_json("@acme/backoffice", "next dev --port=3001"),
    );
    dir.file(
        "apps/api/package.json",
        &package_json("@acme/api", "PORT=4000 tsx watch src/index.ts"),
    );
    dir.file(
        "apps/mcp/package.json",
        &package_json("@acme/mcp", "tsx watch src/index.ts"),
    );
    dir.file(
        "packages/ui/package.json",
        &package_json("@acme/ui", "tsup --watch"),
    );
    dir.file("packages/config/package.json", r#"{"name":"@acme/config"}"#);
}

#[test]
fn init_in_an_empty_directory_writes_the_template() {
    let dir = TempDir::new("init-empty");
    let run = devusher(&dir.0, &["init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "\
devusher: wrote ./devusher.json (a starter template with 1 example service)
No workspace packages found (pnpm-workspace.yaml, or \"workspaces\" in package.json), so it has \
one example service, \"Web\" on http://localhost:3000.
Replace it with your services (see docs/configuration.md).
Next: run `npx devusher --check`, then `npx devusher`. To start it with your dev command, see docs/launching.md.
"
    );
    assert_eq!(dir.read("devusher.json"), TEMPLATE);
    assert_eq!(
        fs::read_dir(&dir.0).unwrap().count(),
        1,
        "only the config is written"
    );
    let list = devusher(&dir.0, &["--list"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert_eq!(list.stderr, "");
    assert_eq!(list.stdout, "Web  -  http://localhost:3000  tcp  tab\n");
}

#[test]
fn init_in_a_pnpm_monorepo() {
    let dir = TempDir::new("init-pnpm");
    acme_pnpm(&dir);
    let run = devusher(&dir.0, &["init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "\
devusher: wrote ./devusher.json (3 services)
  api         apps  http://localhost:4000  from apps/api (scripts.dev)
  backoffice  apps  http://localhost:3001  from apps/backoffice (scripts.dev)
  os          apps  http://localhost:3000  from apps/os (scripts.dev)
No port found for: apps/mcp, packages/ui. Add them to devusher.json by hand
(see docs/configuration.md).
Skipped entries: pnpm-workspace.yaml: \"!**/test/**\" (exclusions are not supported).
Next: run `pnpm devusher --check`, then `pnpm devusher`. To start it with your dev command, see docs/launching.md.
"
    );
    let list = devusher(&dir.0, &["--list"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert_eq!(list.stderr, "");
    assert_eq!(
        list.stdout,
        "\
api         apps  http://localhost:4000  tcp  tab
backoffice  apps  http://localhost:3001  tcp  tab
os          apps  http://localhost:3000  tcp  tab
"
    );
}

#[test]
fn init_in_an_npm_workspaces_monorepo() {
    let dir = TempDir::new("init-npm");
    dir.file(
        "package.json",
        r#"{"name":"acme","private":true,"workspaces":["apps/*","tools/devusher"]}"#,
    );
    dir.file(
        "apps/web/package.json",
        &package_json("@acme/web", "vite --port 5173"),
    );
    dir.file(
        "apps/docs/package.json",
        &package_json("@acme/docs", "astro dev --host 127.0.0.1 --port 4321"),
    );
    dir.file(
        "tools/devusher/package.json",
        &package_json("@acme/devusher", "devusher ../../devusher.json"),
    );
    let run = devusher(&dir.0, &["init", "devusher.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "\
devusher: wrote devusher.json (2 services)
  docs  apps  http://localhost:4321  from apps/docs (scripts.dev)
  web   apps  http://localhost:5173  from apps/web (scripts.dev)
No port found for: tools/devusher. Add them to devusher.json by hand
(see docs/configuration.md).
Next: run `npx devusher --check devusher.json`, then `npx devusher devusher.json`. To start it with your dev command, see docs/launching.md.
"
    );
    let list = devusher(&dir.0, &["--list", "--json"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert_eq!(
        json(&list.stdout),
        json!([
            { "name": "docs", "group": "apps", "url": "http://localhost:4321", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "web", "group": "apps", "url": "http://localhost:5173", "tcp": null,
              "check": "tcp", "has_tab": true }
        ])
    );
}

#[test]
fn init_never_overwrites_without_force() {
    let dir = TempDir::new("init-exists");
    acme_pnpm(&dir);
    dir.file("devusher.json", "keep me\n");
    for args in [&["init"][..], &["init", "./devusher.json"]] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        let shown = args.get(1).copied().unwrap_or("./devusher.json");
        assert_eq!(
            run.stderr,
            format!("devusher: {shown} already exists (use --force to overwrite)\n")
        );
        assert_eq!(dir.read("devusher.json"), "keep me\n");
    }

    let run = devusher(&dir.0, &["init", "--force"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout
            .starts_with("devusher: wrote ./devusher.json (3 services)\n"),
        "{}",
        run.stdout
    );
    assert!(dir
        .read("devusher.json")
        .contains("\"name\": \"backoffice\""));
    assert_eq!(devusher(&dir.0, &["--check", "--json"]).stderr, "");
}

#[test]
fn init_writes_to_the_given_path_and_a_config_named_init_still_loads() {
    let dir = TempDir::new("init-path");
    acme_pnpm(&dir);
    fs::create_dir_all(dir.0.join("config")).unwrap();
    let run = devusher(&dir.0, &["init", "config/dev.json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run
        .stdout
        .contains("Next: run `pnpm devusher --check config/dev.json`"));
    assert!(!dir.0.join("devusher.json").exists());
    assert_eq!(devusher(&dir.0, &["--list", "config/dev.json"]).code, 0);

    dir.write("init", LIST_CONFIG);
    for args in [
        &["./init", "--list"][..],
        &["--list", "init"],
        &["-c", "init", "--list"],
    ] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
        assert!(run.stdout.starts_with("Web "), "{args:?}");
    }
}

#[test]
fn init_cannot_write_into_a_missing_directory() {
    let dir = TempDir::new("init-unwritable");
    let run = devusher(&dir.0, &["init", "nope/devusher.json"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout, "");
    assert!(
        run.stderr
            .starts_with("devusher: cannot write nope/devusher.json: "),
        "{}",
        run.stderr
    );
    assert_eq!(run.stderr.lines().count(), 1);
}

#[test]
fn init_help_and_usage_errors() {
    let dir = TempDir::new("init-usage");
    for flag in ["--help", "-h"] {
        let run = devusher(&dir.0, &["init", flag]);
        assert_eq!(run.code, 0);
        assert_eq!(run.stderr, "");
        assert!(run.stdout.starts_with("devusher init\n"), "{}", run.stdout);
        assert!(run.stdout.contains("--force"));
    }
    let run = devusher(&dir.0, &["init", "-V"]);
    assert_eq!(run.code, 0);
    assert_eq!(
        run.stdout,
        format!("devusher {}\n", env!("CARGO_PKG_VERSION"))
    );
    for (args, message) in [
        (&["init", "--x"][..], "unknown option '--x'"),
        (&["init", "--list"], "unknown option '--list'"),
        (&["init", "--force=1"], "unknown option '--force=1'"),
        (&["init", "a.json", "b.json"], "give the path to write once"),
    ] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(
            run.stderr,
            format!("devusher: {message}. Try: devusher init --help\n"),
            "{args:?}"
        );
    }
    assert_eq!(
        fs::read_dir(&dir.0).unwrap().count(),
        0,
        "nothing was written"
    );
}

#[cfg(unix)]
#[test]
fn init_never_prints_repo_text_raw() {
    let dir = TempDir::new("init-injection");
    dir.file(
        "pnpm-workspace.yaml",
        &format!("packages:\n  - apps/*\n  - '!{HOSTILE}'\n"),
    );
    dir.file(
        &format!("apps/{HOSTILE}/package.json"),
        &package_json("x", "vite --port 3000"),
    );
    dir.file(
        "apps/web/package.json",
        r#"{"name":"w\u001b[2J","scripts":{"dev":"vite --port 3001"}}"#,
    );
    dir.file(
        &format!("apps/z{HOSTILE}/package.json"),
        &package_json("z", "vite"),
    );
    dir.file(
        "apps/ok/package.json",
        &package_json("@acme/ok", "vite --port 3002"),
    );
    let run = devusher(&dir.0, &["init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for line in run.stdout.lines() {
        assert!(
            !line.chars().any(|c| c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
            "{line:?}"
        );
    }
    assert!(
        run.stdout
            .contains(r"No port found for: apps/zx\n\u{1b}[2J"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("(its name or group has control characters)"),
        "{}",
        run.stdout
    );
    let list = devusher(&dir.0, &["--list"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert_eq!(
        list.stdout,
        "ok  apps  http://localhost:3002  tcp  tab\nx   apps  http://localhost:3000  tcp  tab\n"
    );
}

#[test]
fn init_reads_variable_defaults_and_nested_patterns() {
    let dir = TempDir::new("init-nested");
    dir.file(
        "pnpm-workspace.yaml",
        "packages:\n  - 'apps/*'\n  - 'plugins/*/*'\n  - 'plugins/pkg-*'\n",
    );
    dir.file(
        "apps/web/package.json",
        &package_json("@acme/web", "next dev --port ${WEB_PORT:-3000}"),
    );
    dir.file(
        "apps/api/package.json",
        &package_json("@acme/api", "tsx watch src/index.ts"),
    );
    dir.file(
        "plugins/acme/docs/package.json",
        &package_json("@acme/docs", "astro dev --port=${DOCS_PORT-4321}"),
    );
    dir.file(
        "plugins/.cache/hidden/package.json",
        &package_json("hidden", "vite --port 5000"),
    );
    dir.file(
        "plugins/node_modules/dep/package.json",
        &package_json("dep", "vite --port 5001"),
    );
    let run = devusher(&dir.0, &["init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        "\
devusher: wrote ./devusher.json (2 services)
  web   apps  http://localhost:3000  from apps/web (scripts.dev)
  docs  acme  http://localhost:4321  from plugins/acme/docs (scripts.dev)
No port found for: apps/api. Add them to devusher.json by hand
(see docs/configuration.md).
Skipped entries: pnpm-workspace.yaml: \"plugins/pkg-*\" (only directories and whole-segment * \
are supported).
Next: run `pnpm devusher --check`, then `pnpm devusher`. To start it with your dev command, see docs/launching.md.
"
    );
    assert_eq!(
        dir.read("devusher.json"),
        r#"{
  "services": [
    {
      "name": "web",
      "group": "apps",
      "url": "http://localhost:3000"
    },
    {
      "name": "docs",
      "group": "acme",
      "url": "http://localhost:4321"
    }
  ]
}
"#
    );
    let list = devusher(&dir.0, &["--list"]);
    assert_eq!(list.code, 0, "{}", list.stderr);
    assert_eq!(list.stderr, "");
    assert_eq!(
        list.stdout,
        "\
web   apps  http://localhost:3000  tcp  tab
docs  acme  http://localhost:4321  tcp  tab
"
    );
}
