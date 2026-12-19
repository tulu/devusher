//! Command line parsing.
//!
//! Pure (no GUI, no I/O) so it is unit tested, and it runs before any window
//! code so `--help`, `--version`, `--list` and `--check` work without a display.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;

/// What `devusher` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Run(Options),
}

/// Options for a run that loads a config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The config path from `[path]` or `--config`; `None` means the default.
    pub config: Option<PathBuf>,
    pub mode: Mode,
    /// Print JSON instead of text. Only set together with `List` or `Check`.
    pub json: bool,
    /// `-v` / `--verbose`: diagnostics on stderr. Only the window logs; `List`
    /// and `Check` accept it and ignore it.
    pub verbose: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The normal app: open the window.
    Window,
    /// Print the configured services and exit.
    List,
    /// Check every service once, print the results and exit.
    Check,
}

/// A usage mistake. Each variant renders as a single line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    UnknownOption(String),
    MissingValue(String),
    ConfigGivenTwice,
    ListAndCheck,
    JsonWithoutMode,
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::UnknownOption(option) => write!(f, "unknown option '{option}'"),
            CliError::MissingValue(option) => write!(f, "option '{option}' needs a value"),
            CliError::ConfigGivenTwice => {
                write!(
                    f,
                    "give the config path once, either as [path] or with --config"
                )
            }
            CliError::ListAndCheck => write!(f, "--list and --check cannot be used together"),
            CliError::JsonWithoutMode => write!(f, "--json needs --list or --check"),
        }
    }
}

impl std::error::Error for CliError {}

/// The text printed (after the `devusher: ` prefix) for a usage mistake.
pub fn error_message(err: &CliError) -> String {
    format!("{err}. Try: devusher --help")
}

/// The `--version` output.
pub fn version_text() -> String {
    format!("devusher {}\n", env!("CARGO_PKG_VERSION"))
}

/// The `--help` output.
pub fn help_text() -> String {
    format!(
        "devusher {version}
One window for all your local dev services.

Usage:
  devusher [options] [path]

  path                 config file (default ./devusher.json)

Options:
  -c, --config <path>  config file, instead of [path] (--config=<path> also works)
      --list           print the configured services and exit (no network)
      --check          check every service once, print the results and exit
      --json           with --list or --check: print JSON instead of text
  -v, --verbose        window: log health changes and ignored messages to stderr
  -h, --help           print this help and exit
  -V, --version        print the version and exit

Without --list or --check, devusher opens its window.

Exit codes:
  0  ok
  1  config or usage error
  2  the window could not be created
  3  --check: at least one service is down

Example:
  devusher --check --json path/to/devusher.json
",
        version = env!("CARGO_PKG_VERSION")
    )
}

/// Parses the arguments, without the program name.
///
/// `--help` and `--version` win over everything after them.
pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Command, CliError> {
    let mut args = args;
    let mut config: Option<PathBuf> = None;
    let mut list = false;
    let mut check = false;
    let mut json = false;
    let mut verbose = false;

    while let Some(arg) = args.next() {
        if !arg.as_encoded_bytes().starts_with(b"-") {
            set_config(&mut config, arg)?;
            continue;
        }
        // Unlike `--config <path>`, the value after `=` may start with `-`:
        // it cannot be mistaken for the next option.
        if let Some(value) = arg.to_str().and_then(|text| text.strip_prefix("--config=")) {
            if value.is_empty() {
                return Err(CliError::MissingValue("--config".to_string()));
            }
            set_config(&mut config, OsString::from(value))?;
            continue;
        }
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some("--list") => list = true,
            Some("--check") => check = true,
            Some("--json") => json = true,
            Some("-v" | "--verbose") => verbose = true,
            Some(option @ ("-c" | "--config")) => match args.next() {
                Some(value) if !value.as_encoded_bytes().starts_with(b"-") => {
                    set_config(&mut config, value)?;
                }
                _ => return Err(CliError::MissingValue(option.to_string())),
            },
            _ => return Err(CliError::UnknownOption(lossy(&arg))),
        }
    }

    let mode = match (list, check) {
        (true, true) => return Err(CliError::ListAndCheck),
        (true, false) => Mode::List,
        (false, true) => Mode::Check,
        (false, false) if json => return Err(CliError::JsonWithoutMode),
        (false, false) => Mode::Window,
    };
    Ok(Command::Run(Options {
        config,
        mode,
        json,
        verbose,
    }))
}

fn set_config(config: &mut Option<PathBuf>, value: OsString) -> Result<(), CliError> {
    if config.is_some() {
        return Err(CliError::ConfigGivenTwice);
    }
    *config = Some(PathBuf::from(value));
    Ok(())
}

fn lossy(arg: &OsStr) -> String {
    arg.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests;
