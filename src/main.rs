//! devusher: a tiny native dev browser. One window, a sidebar and one child
//! webview per service, plus a health thread that polls each service.

mod app;
mod cli;
mod config;
mod groups;
mod health;
mod http;
mod init;
mod ipc;
mod layout;
mod log;
mod platform;
mod report;
mod text;

use std::convert::Infallible;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize as WindowSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::window::WindowBuilder;

use crate::app::App;
use crate::cli::{Command, InitOptions, Mode, Options};
use crate::config::{
    discover_on_disk, load_error_message, missing_config_message, warning_message, Config,
    Discovery, DEFAULT_CONFIG_PATH,
};
use crate::health::{
    check_all, spawn_health_thread, Report, Status, CHECK_ONCE_TIMEOUT, POLL_INTERVAL,
};
use crate::ipc::{tab_names, Source};
use crate::log::{config_loaded, Logger};
use crate::report::CheckResult;

/// Exit code for a missing or invalid config, or a usage mistake. User
/// mistakes never panic.
const EXIT_CONFIG: u8 = 1;
/// Exit code for window or webview creation failures.
const EXIT_WINDOW: u8 = 2;
/// Exit code of `--check` when at least one service is down.
const EXIT_DOWN: u8 = 3;

const WINDOW_WIDTH: f64 = 1400.0;
const WINDOW_HEIGHT: f64 = 900.0;

/// How often the main thread asks the active tab for its address (navigations
/// inside a page, redirects and history changes do not notify us).
const URL_SYNC_INTERVAL: Duration = Duration::from_millis(300);

/// Events sent to the main thread. All webview work happens there.
pub enum UserEvent {
    /// Sidebar dots and tab reachability, one entry per service each.
    Health(Report),
    Ipc(Source, String),
    /// Address reported by the tab of this service index, already decoded.
    Url(usize, String),
}

fn main() -> ExitCode {
    // Everything up to `run` must work without a display: no tao, wry or
    // `platform::*` calls, except the Docker connect helpers (Docker checks).
    let options = match cli::parse(std::env::args_os().skip(1)) {
        Ok(Command::Help) => print_and_exit(&cli::help_text(), 0),
        Ok(Command::Version) => print_and_exit(&cli::version_text(), 0),
        Ok(Command::Run(options)) => options,
        Ok(Command::InitHelp) => print_and_exit(&cli::init_help_text(), 0),
        Ok(Command::Init(options)) => return run_init(&options),
        Err(err) => {
            eprintln!("devusher: {}", cli::error_message(&err));
            return ExitCode::from(EXIT_CONFIG);
        }
    };

    let (path, config) = match load_config(&options) {
        Ok(loaded) => loaded,
        Err(code) => return ExitCode::from(code),
    };

    match options.mode {
        Mode::List => {
            let text = if options.json {
                report::list_json(&config.services)
            } else {
                report::list_text(&config.services)
            };
            print_and_exit(&text, 0)
        }
        Mode::Check => check_once(&config, options.json),
        Mode::Window => {
            let log = Logger::new(options.verbose);
            log.log(config_loaded(&path, &config.services));
            run_window(config, log)
        }
    }
}

/// The config file named by the options or, without one, the `devusher.json`
/// found from the current directory up to the repository root. Prints the
/// error when none is found.
fn config_path(options: &Options) -> Result<PathBuf, u8> {
    if let Some(path) = &options.config {
        return Ok(path.clone());
    }
    let Ok(cwd) = std::env::current_dir() else {
        return Ok(PathBuf::from(DEFAULT_CONFIG_PATH));
    };
    match discover_on_disk(&cwd) {
        Discovery::Found(path) => Ok(path),
        Discovery::NotFound { root } => {
            let searched = root.as_deref().map(|root| (cwd.as_path(), root));
            eprintln!("devusher: {}", missing_config_message(searched));
            Err(EXIT_CONFIG)
        }
    }
}

/// Loads the config named by the options (or found), printing the error on
/// failure and the warnings on success. Returns the path as shown.
fn load_config(options: &Options) -> Result<(PathBuf, Config), u8> {
    let explicit = options.config.is_some();
    let path = config_path(options)?;
    let config = Config::load(&path).map_err(|err| {
        eprintln!("devusher: {}", load_error_message(&err, explicit));
        EXIT_CONFIG
    })?;
    for warning in &config.warnings {
        eprintln!("devusher: warning: {}", warning_message(&path, warning));
    }
    Ok((path, config))
}

/// `devusher init`: scans the current directory and writes the config file,
/// the only thing it writes.
fn run_init(options: &InitOptions) -> ExitCode {
    let path = options
        .path
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let shown = path.display().to_string();
    let exists = || {
        eprintln!("devusher: {}", init::exists_message(&shown));
        ExitCode::from(EXIT_CONFIG)
    };
    if !options.force && path.symlink_metadata().is_ok() {
        return exists();
    }
    let tree = init::Disk::new(".");
    let detection = init::detect(&tree);
    match init::write_config(&path, &init::config_json(&detection), options.force) {
        Ok(()) => print_and_exit(&init::summary(&shown, &detection, init::runner(&tree)), 0),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => exists(),
        Err(err) => {
            eprintln!("devusher: {}", init::write_error_message(&shown, &err));
            ExitCode::from(EXIT_CONFIG)
        }
    }
}

/// `--check`: every service once, in parallel, then exit with 3 if any is down.
fn check_once(config: &Config, json: bool) -> ExitCode {
    let checks: Vec<_> = config.services.iter().map(|s| s.health.clone()).collect();
    let statuses = check_all(&checks, CHECK_ONCE_TIMEOUT);
    let results: Vec<CheckResult> = config
        .services
        .iter()
        .zip(&statuses)
        .map(|(service, status)| CheckResult {
            name: &service.name,
            status: *status,
            target: service.health.as_ref(),
        })
        .collect();
    let text = if json {
        report::check_json(&results)
    } else {
        report::check_text(&results)
    };
    let code = if statuses.contains(&Status::Down) {
        EXIT_DOWN
    } else {
        0
    };
    print_and_exit(&text, code)
}

/// Writes `text` to stdout and exits with `code`. A closed stdout (for example
/// `devusher --list | head -1`) is not an error.
fn print_and_exit(text: &str, code: u8) -> ! {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
    std::process::exit(code.into())
}

/// The window app, unchanged by the headless modes.
fn run_window(config: Config, log: Logger) -> ExitCode {
    match run(config, log) {
        Ok(never) => match never {},
        Err(message) => {
            eprintln!("devusher: {message}");
            ExitCode::from(EXIT_WINDOW)
        }
    }
}

/// Creates the window and webviews, then runs the event loop forever.
fn run(config: Config, log: Logger) -> Result<Infallible, String> {
    let mut event_loop_builder = EventLoopBuilder::with_user_event();
    platform::configure_event_loop(&mut event_loop_builder);
    let event_loop: EventLoop<UserEvent> = event_loop_builder.build();
    let proxy = event_loop.create_proxy();

    let builder = WindowBuilder::new()
        .with_title("devusher")
        .with_inner_size(WindowSize::new(WINDOW_WIDTH, WINDOW_HEIGHT));
    let window = platform::configure_window(builder)
        .build(&event_loop)
        .map_err(|err| format!("cannot create the window: {err}"))?;

    // Installed after the window exists. Without a menu bar, copy/paste and
    // Cmd+Q do nothing in WKWebView.
    if let Err(err) = platform::install_menu(&window, &tab_names(&config.services), proxy.clone()) {
        eprintln!("devusher: cannot install the menu bar: {err}");
    }

    let mut app = App::new(window, proxy.clone(), config.services, log)?;
    if let Err(err) = platform::setup_after_first_webview() {
        eprintln!("devusher: {err}");
    }
    app.select_initial();

    let health_proxy = proxy;
    spawn_health_thread(app.health_checks(), POLL_INTERVAL, move |report| {
        health_proxy.send_event(UserEvent::Health(report)).is_ok()
    });

    let mut next_url_sync = Instant::now() + URL_SYNC_INTERVAL;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(next_url_sync);
        match event {
            Event::NewEvents(cause) => {
                // Init comes once, right after the app finished launching and
                // got its Dock / Cmd+Tab entry; an icon set earlier is not shown.
                if cause == StartCause::Init {
                    if let Err(err) = platform::set_app_icon() {
                        eprintln!("devusher: cannot set the application icon: {err}");
                    }
                }
                if Instant::now() >= next_url_sync {
                    app.probe_active_url();
                    next_url_sync = Instant::now() + URL_SYNC_INTERVAL;
                    *control_flow = ControlFlow::WaitUntil(next_url_sync);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => app.relayout(),
            Event::UserEvent(UserEvent::Health(report)) => app.set_statuses(report),
            Event::UserEvent(UserEvent::Ipc(source, text)) => app.handle_ipc(source, &text),
            Event::UserEvent(UserEvent::Url(index, url)) => app.apply_url(index, url),
            _ => {}
        }
    })
}
