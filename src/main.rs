//! devusher: a tiny native dev browser. One window, a sidebar and one child
//! webview per service, plus a health thread that polls each service.

mod app;
mod config;
mod health;
mod ipc;
mod layout;
mod platform;

use std::convert::Infallible;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize as WindowSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::window::WindowBuilder;

use crate::app::App;
use crate::config::{load_error_message, Config, DEFAULT_CONFIG_PATH};
use crate::health::{spawn_health_thread, Status, POLL_INTERVAL};
use crate::ipc::{tab_services, Source};

/// Exit code for a missing or invalid config. User mistakes never panic.
const EXIT_CONFIG: u8 = 1;
/// Exit code for window or webview creation failures.
const EXIT_WINDOW: u8 = 2;

const WINDOW_WIDTH: f64 = 1400.0;
const WINDOW_HEIGHT: f64 = 900.0;

/// How often the main thread asks the active tab for its address (navigations
/// inside a page, redirects and history changes do not notify us).
const URL_SYNC_INTERVAL: Duration = Duration::from_millis(300);

/// Events sent to the main thread. All webview work happens there.
pub enum UserEvent {
    Health(Vec<Status>),
    Ipc(Source, String),
    /// Address reported by the tab of this service index, already decoded.
    Url(usize, String),
}

fn main() -> ExitCode {
    let explicit_path = std::env::args_os().nth(1);
    let explicit = explicit_path.is_some();
    let path = explicit_path.map_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH), PathBuf::from);

    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("devusher: {}", load_error_message(&err, explicit));
            return ExitCode::from(EXIT_CONFIG);
        }
    };

    match run(config) {
        Ok(never) => match never {},
        Err(message) => {
            eprintln!("devusher: {message}");
            ExitCode::from(EXIT_WINDOW)
        }
    }
}

/// Creates the window and webviews, then runs the event loop forever.
fn run(config: Config) -> Result<Infallible, String> {
    let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let builder = WindowBuilder::new()
        .with_title("devusher")
        .with_inner_size(WindowSize::new(WINDOW_WIDTH, WINDOW_HEIGHT));
    let window = platform::configure_window(builder)
        .build(&event_loop)
        .map_err(|err| format!("cannot create the window: {err}"))?;

    // Installed after the window exists. Without a menu bar, copy/paste and
    // Cmd+Q do nothing in WKWebView.
    let tab_names: Vec<&str> = tab_services(&config.services)
        .into_iter()
        .map(|index| config.services[index].name.as_str())
        .collect();
    if let Err(err) = platform::install_menu(&tab_names, proxy.clone()) {
        eprintln!("devusher: cannot install the menu bar: {err}");
    }

    let mut app = App::new(window, proxy.clone(), config.services)?;
    if let Err(err) = platform::setup_after_first_webview() {
        eprintln!("devusher: {err}");
    }
    app.select_initial();

    let health_proxy = proxy;
    spawn_health_thread(app.health_targets(), POLL_INTERVAL, move |statuses| {
        health_proxy.send_event(UserEvent::Health(statuses)).is_ok()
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
            Event::UserEvent(UserEvent::Health(statuses)) => app.set_statuses(statuses),
            Event::UserEvent(UserEvent::Ipc(source, text)) => app.handle_ipc(source, &text),
            Event::UserEvent(UserEvent::Url(index, url)) => app.apply_url(index, url),
            _ => {}
        }
    })
}
