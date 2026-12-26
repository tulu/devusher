//! Fallback for every OS other than macOS and Windows (Linux for now).
//!
//! Compile-only and unverified: nobody has run devusher on these platforms
//! yet. It uses wry's plain child webviews and has no native menu, so there
//! are no keyboard shortcuts.

use std::io;
use std::path::Path;
use std::time::Duration;

use tao::event_loop::{EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

use super::Stream;
use crate::layout::Bounds;
use crate::UserEvent;

pub use super::child::Pane;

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

// Linux icons come with their own phase.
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

#[cfg(unix)]
pub fn connect_unix(path: &Path, timeout: Duration) -> io::Result<Box<dyn Stream>> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(Box::new(stream))
}

#[cfg(not(unix))]
pub fn connect_unix(_path: &Path, _timeout: Duration) -> io::Result<Box<dyn Stream>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unix sockets are not supported on this platform",
    ))
}
