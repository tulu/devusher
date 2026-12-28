//! Fallback for every OS other than macOS, Windows and Linux.
//!
//! Compile-only and unverified: nobody has run devusher on these platforms
//! yet. It uses wry's plain child webviews and has no native menu, so there
//! are no keyboard shortcuts.

#[cfg(not(unix))]
use std::io;
use std::path::Path;
#[cfg(not(unix))]
use std::time::Duration;

use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

#[cfg(not(unix))]
use super::Stream;
use crate::layout::Bounds;
use crate::UserEvent;

pub use super::child::Pane;
#[cfg(unix)]
pub use super::socket::{connect_docker, connect_unix};
use crate::health::DockerEndpoint;

pub const MODIFIER_HINT: &str = "Ctrl+";
pub const MODIFIER_TEXT: &str = "Ctrl+";

impl Pane {
    pub fn build(
        window: &Window,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        Pane::build_in(window, None, bounds, visible, configure)
    }
}

pub fn configure_event_loop(_builder: &mut EventLoopBuilder<UserEvent>) {}

pub fn configure_window(builder: WindowBuilder) -> WindowBuilder {
    builder
}

/// The whole inner size: there is no menu bar.
pub fn content_size(window: &Window) -> LogicalSize<u32> {
    window.inner_size().to_logical(window.scale_factor())
}

pub fn set_app_icon() -> Result<(), String> {
    Ok(())
}

pub fn setup_after_first_webview() -> Result<(), String> {
    Ok(())
}

pub fn install_menu(
    _window: &Window,
    _tab_names: &[&str],
    _proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    eprintln!(
        "devusher: native menu and keyboard shortcuts are not available on this platform yet"
    );
    Ok(())
}

pub fn open_inspector(webview: &WebView) {
    webview.open_devtools();
}

/// Unix defaults on a unix fallback OS; no default Docker endpoint otherwise.
pub fn docker_default_endpoints(home: Option<&Path>) -> Vec<DockerEndpoint> {
    #[cfg(unix)]
    {
        super::docker::unix_defaults(home)
    }
    #[cfg(not(unix))]
    {
        let _ = home;
        Vec::new()
    }
}

#[cfg(not(unix))]
pub fn connect_unix(_path: &Path, _timeout: Duration) -> io::Result<Box<dyn Stream>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unix sockets are not supported on this platform",
    ))
}

#[cfg(not(unix))]
pub fn connect_docker(
    _endpoint: &DockerEndpoint,
    _timeout: Duration,
) -> io::Result<Box<dyn Stream>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Docker endpoints are not supported on this platform",
    ))
}
