//! Fallback for every OS other than macOS (Windows and Linux for now).
//!
//! Compile-only and unverified: nobody has run devusher on these platforms
//! yet. It uses wry's plain child webviews and has no native menu, so there
//! are no keyboard shortcuts.

use std::io;
use std::path::Path;
use std::time::Duration;

use tao::event_loop::EventLoopProxy;
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

use super::Stream;
use crate::layout::Bounds;
use crate::UserEvent;

/// A plain wry child webview of the main window.
pub struct Pane {
    webview: WebView,
}

impl Pane {
    pub fn build(
        window: &Window,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        let webview = configure(WebViewBuilder::new_as_child(window))
            .with_bounds(bounds.to_rect())
            .with_visible(visible)
            .build()
            .map_err(|err| err.to_string())?;
        Ok(Pane { webview })
    }

    pub fn webview(&self) -> &WebView {
        &self.webview
    }

    pub fn set_bounds(&self, bounds: Bounds) {
        let _ = self.webview.set_bounds(bounds.to_rect());
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = self.webview.set_visible(visible);
    }
}

pub fn configure_window(builder: WindowBuilder) -> WindowBuilder {
    builder
}

// Windows and Linux icons come with their own phase.
pub fn set_app_icon() -> Result<(), String> {
    Ok(())
}

pub fn setup_after_first_webview() -> Result<(), String> {
    Ok(())
}

pub fn install_menu(_tab_names: &[&str], _proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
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
