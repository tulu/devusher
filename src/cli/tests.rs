use super::*;

fn args(list: &[&str]) -> Result<Command, CliError> {
    parse(list.iter().map(OsString::from))
}

fn run(config: Option<&str>, mode: Mode, json: bool) -> Result<Command, CliError> {
    Ok(Command::Run(Options {
        config: config.map(PathBuf::from),
        mode,
        json,
        verbose: false,
    }))
}

fn verbose_run(config: Option<&str>, mode: Mode, json: bool) -> Result<Command, CliError> {
    Ok(Command::Run(Options {
        config: config.map(PathBuf::from),
        mode,
        json,
        verbose: true,
    }))
}

#[test]
fn no_arguments_opens_the_window_with_the_default_config() {
    assert_eq!(args(&[]), run(None, Mode::Window, false));
}

#[test]
fn positional_path_and_config_option_are_the_same() {
    let expected = run(Some("a.json"), Mode::Window, false);
    assert_eq!(args(&["a.json"]), expected);
    assert_eq!(args(&["--config", "a.json"]), expected);
    assert_eq!(args(&["-c", "a.json"]), expected);
}

#[test]
fn list_and_check_modes() {
    assert_eq!(args(&["--list"]), run(None, Mode::List, false));
    assert_eq!(args(&["--check"]), run(None, Mode::Check, false));
    assert_eq!(
        args(&["--list", "--json", "a.json"]),
        run(Some("a.json"), Mode::List, true)
    );
    assert_eq!(
        args(&["--json", "-c", "a.json", "--check"]),
        run(Some("a.json"), Mode::Check, true)
    );
    assert_eq!(
        args(&["a.json", "--check"]),
        run(Some("a.json"), Mode::Check, false)
    );
}

#[test]
fn help_and_version() {
    assert_eq!(args(&["--help"]), Ok(Command::Help));
    assert_eq!(args(&["-h"]), Ok(Command::Help));
    assert_eq!(args(&["--version"]), Ok(Command::Version));
    assert_eq!(args(&["-V"]), Ok(Command::Version));
    // They win over options and conflicts that come later.
    assert_eq!(args(&["--list", "--help", "--check"]), Ok(Command::Help));
    assert_eq!(args(&["a.json", "-V", "b.json"]), Ok(Command::Version));
}

#[test]
fn unknown_options_are_rejected() {
    for option in [
        "--x",
        "-x",
        "--LIST",
        "-",
        "--list=1",
        "--json=true",
        "--check=",
        "--help=1",
        "-c=a.json",
        "--configs=a.json",
        "--CONFIG=a.json",
    ] {
        assert_eq!(
            args(&[option]),
            Err(CliError::UnknownOption(option.to_string())),
            "{option}"
        );
    }
    // An unknown option is reported even after a valid one.
    assert_eq!(
        args(&["--list", "--nope"]),
        Err(CliError::UnknownOption("--nope".to_string()))
    );
}

#[test]
fn config_option_needs_a_value() {
    assert_eq!(
        args(&["--config"]),
        Err(CliError::MissingValue("--config".to_string()))
    );
    assert_eq!(args(&["-c"]), Err(CliError::MissingValue("-c".to_string())));
    // An option is not taken as the value.
    assert_eq!(
        args(&["--config", "--list"]),
        Err(CliError::MissingValue("--config".to_string()))
    );
}

#[test]
fn config_equals_form_sets_the_path() {
    let expected = run(Some("a.json"), Mode::List, false);
    assert_eq!(args(&["--config=a.json", "--list"]), expected);
    assert_eq!(args(&["--list", "--config", "a.json"]), expected);
    // Only the first `=` separates the option from the value.
    assert_eq!(
        args(&["--config=a=b.json"]),
        run(Some("a=b.json"), Mode::Window, false)
    );
}

#[test]
fn config_equals_form_needs_a_value() {
    assert_eq!(
        args(&["--config="]),
        Err(CliError::MissingValue("--config".to_string()))
    );
    assert_eq!(
        args(&["--list", "--config="]),
        Err(CliError::MissingValue("--config".to_string()))
    );
}

#[test]
fn config_equals_form_accepts_a_value_starting_with_a_dash() {
    assert_eq!(
        args(&["--config=-odd.json", "--check"]),
        run(Some("-odd.json"), Mode::Check, false)
    );
    assert_eq!(
        args(&["--config=--list"]),
        run(Some("--list"), Mode::Window, false)
    );
}

#[test]
fn config_path_can_be_given_only_once() {
    for list in [
        &["a.json", "--config", "b.json"][..],
        &["--config", "b.json", "a.json"],
        &["-c", "a.json", "-c", "b.json"],
        &["a.json", "b.json"],
        &["--config=a.json", "b.json"],
        &["b.json", "--config=a.json"],
        &["--config=a.json", "-c", "b.json"],
        &["-c", "b.json", "--config=a.json"],
        &["--config=a.json", "--config", "b.json"],
        &["--config=a.json", "--config=b.json"],
    ] {
        assert_eq!(args(list), Err(CliError::ConfigGivenTwice), "{list:?}");
    }
}

#[test]
fn list_and_check_together_is_an_error() {
    assert_eq!(args(&["--list", "--check"]), Err(CliError::ListAndCheck));
    assert_eq!(
        args(&["--check", "--json", "--list"]),
        Err(CliError::ListAndCheck)
    );
}

#[test]
fn json_needs_list_or_check() {
    assert_eq!(args(&["--json"]), Err(CliError::JsonWithoutMode));
    assert_eq!(args(&["a.json", "--json"]), Err(CliError::JsonWithoutMode));
}

#[test]
fn repeated_flags_are_accepted() {
    assert_eq!(
        args(&["--list", "--list", "--json", "--json"]),
        run(None, Mode::List, true)
    );
}

#[test]
fn verbose_alone_opens_the_window() {
    assert_eq!(args(&["-v"]), verbose_run(None, Mode::Window, false));
    assert_eq!(args(&["--verbose"]), verbose_run(None, Mode::Window, false));
}

#[test]
fn verbose_with_a_path_before_or_after_it() {
    let expected = verbose_run(Some("a.json"), Mode::Window, false);
    assert_eq!(args(&["--verbose", "a.json"]), expected);
    assert_eq!(args(&["a.json", "--verbose"]), expected);
    assert_eq!(args(&["a.json", "-v"]), expected);
    assert_eq!(args(&["-v", "--config", "a.json"]), expected);
    assert_eq!(args(&["--config=a.json", "-v"]), expected);
}

#[test]
fn verbose_is_accepted_with_list_and_check() {
    assert_eq!(
        args(&["--list", "--verbose"]),
        verbose_run(None, Mode::List, false)
    );
    assert_eq!(
        args(&["-v", "--list", "--json", "a.json"]),
        verbose_run(Some("a.json"), Mode::List, true)
    );
    assert_eq!(
        args(&["--check", "-v"]),
        verbose_run(None, Mode::Check, false)
    );
    assert_eq!(
        args(&["a.json", "--json", "--check", "--verbose"]),
        verbose_run(Some("a.json"), Mode::Check, true)
    );
    assert_eq!(
        args(&["--verbose", "--verbose", "-v", "--list"]),
        verbose_run(None, Mode::List, false)
    );
}

#[test]
fn verbose_takes_no_value() {
    for option in ["--verbose=x", "--verbose=", "--verbose=true", "-v=1", "-vv"] {
        assert_eq!(
            args(&[option]),
            Err(CliError::UnknownOption(option.to_string())),
            "{option}"
        );
    }
    // The next argument is a path, not a value.
    assert_eq!(
        args(&["--verbose", "x"]),
        verbose_run(Some("x"), Mode::Window, false)
    );
}

#[test]
fn verbose_does_not_hide_usage_errors() {
    assert_eq!(
        args(&["-v", "--list", "--check"]),
        Err(CliError::ListAndCheck)
    );
    assert_eq!(
        args(&["--verbose", "--json"]),
        Err(CliError::JsonWithoutMode)
    );
    assert_eq!(
        args(&["-v", "--nope"]),
        Err(CliError::UnknownOption("--nope".to_string()))
    );
    assert_eq!(args(&["-v", "--help"]), Ok(Command::Help));
}

#[cfg(unix)]
#[test]
fn non_utf8_paths_are_kept_as_is() {
    use std::os::unix::ffi::OsStringExt;
    let path = OsString::from_vec(b"conf\xff.json".to_vec());
    assert_eq!(
        parse([path.clone()].into_iter()),
        Ok(Command::Run(Options {
            config: Some(PathBuf::from(path)),
            mode: Mode::Window,
            json: false,
            verbose: false,
        }))
    );
    let option = OsString::from_vec(b"--\xff".to_vec());
    assert_eq!(
        parse([option].into_iter()),
        Err(CliError::UnknownOption("--\u{fffd}".to_string()))
    );
}

#[test]
fn error_messages_are_one_line_and_point_to_help() {
    assert_eq!(
        error_message(&CliError::UnknownOption("--x".to_string())),
        "unknown option '--x'. Try: devusher --help"
    );
    for err in [
        CliError::UnknownOption("--x".to_string()),
        CliError::MissingValue("--config".to_string()),
        CliError::ConfigGivenTwice,
        CliError::ListAndCheck,
        CliError::JsonWithoutMode,
    ] {
        let message = error_message(&err);
        assert!(!message.contains('\n'), "{message}");
        assert!(message.ends_with(". Try: devusher --help"), "{message}");
    }
}

fn init(path: Option<&str>, force: bool) -> Result<Command, CliError> {
    Ok(Command::Init(InitOptions {
        path: path.map(PathBuf::from),
        force,
    }))
}

#[test]
fn init_is_a_subcommand_only_as_the_first_argument() {
    assert_eq!(args(&["init"]), init(None, false));
    assert_eq!(
        args(&["--list", "init"]),
        run(Some("init"), Mode::List, false)
    );
    assert_eq!(args(&["./init"]), run(Some("./init"), Mode::Window, false));
    assert_eq!(
        args(&["-c", "init"]),
        run(Some("init"), Mode::Window, false)
    );
    assert_eq!(args(&["INIT"]), run(Some("INIT"), Mode::Window, false));
}

#[test]
fn init_takes_a_path_and_force_in_any_order() {
    assert_eq!(args(&["init", "a.json"]), init(Some("a.json"), false));
    assert_eq!(args(&["init", "--force"]), init(None, true));
    assert_eq!(
        args(&["init", "--force", "a.json"]),
        init(Some("a.json"), true)
    );
    assert_eq!(
        args(&["init", "a.json", "--force"]),
        init(Some("a.json"), true)
    );
    assert_eq!(args(&["init", "--force", "--force"]), init(None, true));
    assert_eq!(args(&["init", "init"]), init(Some("init"), false));
}

#[test]
fn init_help_and_version() {
    assert_eq!(args(&["init", "--help"]), Ok(Command::InitHelp));
    assert_eq!(args(&["init", "-h"]), Ok(Command::InitHelp));
    assert_eq!(
        args(&["init", "--force", "-h", "--nope"]),
        Ok(Command::InitHelp)
    );
    assert_eq!(args(&["init", "-V"]), Ok(Command::Version));
    assert_eq!(args(&["--help", "init"]), Ok(Command::Help));
}

#[test]
fn init_rejects_unknown_options_and_two_paths() {
    for option in [
        "--x",
        "--list",
        "--check",
        "--json",
        "-c",
        "--config=a.json",
        "--force=1",
        "-f",
        "-",
    ] {
        assert_eq!(
            args(&["init", option]),
            Err(CliError::InitUnknownOption(option.to_string())),
            "{option}"
        );
    }
    assert_eq!(
        args(&["init", "a.json", "b.json"]),
        Err(CliError::InitPathGivenTwice)
    );
}

#[test]
fn init_errors_point_to_the_init_help() {
    assert_eq!(
        error_message(&CliError::InitUnknownOption("--x".to_string())),
        "unknown option '--x'. Try: devusher init --help"
    );
    assert_eq!(
        error_message(&CliError::InitPathGivenTwice),
        "give the path to write once. Try: devusher init --help"
    );
}

#[test]
fn init_help_lists_its_options_and_exit_codes() {
    let help = init_help_text();
    for needle in [
        "devusher init [options] [path]",
        "default ./devusher.json",
        "--force",
        "-h, --help",
        "pnpm-workspace.yaml",
        "\"workspaces\" in package.json",
        "scripts.dev",
        "0  ok",
        "1  the file already exists",
        "devusher init && devusher --check",
    ] {
        assert!(help.contains(needle), "init help is missing {needle:?}");
    }
}

#[test]
fn version_text_names_the_package_version() {
    assert_eq!(
        version_text(),
        format!("devusher {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_lists_every_option_and_exit_code() {
    let help = help_text();
    for needle in [
        "[path]",
        "config file (default ./devusher.json, or the nearest\n                       \
         one in a parent directory up to the repository root)",
        "--config <path>",
        "--config=<path>",
        "-c,",
        "--list",
        "--check",
        "--json",
        "-v, --verbose",
        "-h, --help",
        "-V, --version",
        "0  ok",
        "1  config or usage error",
        "2  the window could not be created",
        "3  --check: at least one service is down",
        "devusher --check --json",
        "devusher init [--force] [path]",
        "devusher init --help",
    ] {
        assert!(help.contains(needle), "help is missing {needle:?}");
    }
}
