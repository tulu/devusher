//! Runs the real binary in its headless modes. Nothing here opens a window or
//! uses the external network: every check targets 127.0.0.1 or localhost.

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_devusher");
/// Far above any headless run; reaching it means the binary did not exit
/// (for example because it opened a window).
const RUN_TIMEOUT: Duration = Duration::from_secs(10);

const MISSING_DEFAULT: &str = "devusher: no config found at ./devusher.json\n\
     Create one (see the README) or pass a path: devusher path/to/devusher.json\n";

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
    let mut child = Command::new(BIN)
        .args(args)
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
        "--config <path>",
        "--config=<path>",
        "--list",
        "--check",
        "--json",
        "--help",
        "--version",
        "Exit codes:",
        "3  --check: at least one service is down",
        "Example:",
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
Web          http://127.0.0.1:3000     tcp   tab
Postgres     tcp 5432                  tcp   no tab
Docs \"v2\" ✓  https://docs.example.com  none  tab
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
            { "name": "Web", "url": "http://127.0.0.1:3000", "tcp": null,
              "check": "tcp", "has_tab": true },
            { "name": "Postgres", "url": null, "tcp": 5432,
              "check": "tcp", "has_tab": false },
            { "name": "Docs \"v2\" ✓", "url": "https://docs.example.com", "tcp": null,
              "check": "none", "has_tab": true }
        ])
    );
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
        assert_eq!(
            run.stderr,
            "devusher: invalid config: service \"A\": \"tcp\" must be a port between 1 and 65535\n",
            "{args:?}"
        );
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
    for args in [&[][..], &["--list"], &["--check", "--json"]] {
        let run = devusher(&dir.0, args);
        assert_eq!(run.code, 1, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, MISSING_DEFAULT, "{args:?}");
    }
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
