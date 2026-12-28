//! Everything that depends on the operating system. This is the only place in
//! `src/` allowed to contain `#[cfg(target_os = ...)]`.
//!
//! Contract: `macos.rs`, `windows.rs`, `linux.rs` and `generic.rs` (every
//! other OS) export the same items with the same signatures, re-exported from
//! here:
//!
//! - `Pane`: one child webview occupying a rectangle of the window.
//!   - `Pane::build(window, bounds, visible, configure) -> Result<Pane, String>`
//!     builds it; `configure` adds everything except the parent, the bounds
//!     and the visibility.
//!   - `Pane::webview(&self) -> &WebView`.
//!   - `Pane::set_bounds(&self, Bounds)` moves it (top-left based logical
//!     pixels, as returned by `layout::layout`).
//!   - `Pane::set_visible(&self, bool)` shows or hides it.
//! - `MODIFIER_HINT: &str`: what precedes a tab's digit in the sidebar's
//!   shortcut hint (`⌘` on macOS, `Ctrl+` elsewhere).
//! - `MODIFIER_TEXT: &str`: what precedes a key in a sentence or a tooltip
//!   (`Cmd+` on macOS, `Ctrl+` elsewhere), as in "Reload (Cmd+R)".
//! - `configure_event_loop(&mut EventLoopBuilder<UserEvent>)`: platform
//!   options for the event loop, applied before it is built.
//! - `configure_window(WindowBuilder) -> WindowBuilder`: platform options for
//!   the main window, applied before it is built.
//! - `content_size(&Window) -> LogicalSize<u32>`: the size of the area the
//!   panes share, in logical pixels: the window's inner size, less a menu bar
//!   that is inside it (Linux).
//! - `set_app_icon() -> Result<(), String>`: sets the application icon from the
//!   PNG embedded in the binary, where `configure_window` does not; main
//!   thread only.
//! - `setup_after_first_webview() -> Result<(), String>`: one-time setup that
//!   needs wry's classes to exist; called after the sidebar and the toolbar
//!   are built and before the first tab is created.
//! - `install_menu(window: &Window, tab_names: &[&str],
//!   proxy: EventLoopProxy<UserEvent>) -> Result<(), String>`: the native menu
//!   of the main window and every keyboard shortcut. Custom items and
//!   shortcuts reach the app as `UserEvent::Ipc(Source::Menu, id)`.
//! - `open_inspector(&WebView)`: opens the Web Inspector of a tab webview the
//!   host created.
//! - `connect_unix(path: &Path, timeout: Duration) -> io::Result<Box<dyn Stream>>`:
//!   connects to the unix socket at `path`, with `timeout` as its read and
//!   write timeouts. On platforms without unix sockets it returns an
//!   `ErrorKind::Unsupported` error. Needs no display, so the headless modes
//!   may call it.
//! - `docker_default_endpoints(home: Option<&Path>) -> Vec<DockerEndpoint>`:
//!   the Docker daemon addresses to try when `DOCKER_HOST` is unset: the unix
//!   socket on macOS and Linux, the named pipes on Windows.
//! - `connect_docker(endpoint: &DockerEndpoint, timeout: Duration) ->
//!   io::Result<Box<dyn Stream>>`: connects to `endpoint`. A pipe on unix, or
//!   a unix socket on Windows, returns `ErrorKind::Unsupported`. Needs no
//!   display.
//!
//! The other modules have no `cfg(target_os)` inside, except `allow(dead_code)`
//! on items only one platform uses: `child` is the plain wry webview behind
//! `Pane` on Windows and the other OSes; `socket` is `connect_unix` wherever
//! unix sockets exist; `pipe` is the Windows named-pipe client; `docker` holds
//! the default endpoint lists; `app_icon` decodes the embedded icon for
//! Windows and Linux; `shortcuts`, `icon` and `profile` are pure parts of
//! `windows.rs` and `linux.rs`, and `desktop_entry` of `linux.rs`, also built
//! for the unit tests on every OS.

use wry::dpi::{LogicalPosition, LogicalSize};

use crate::layout::Bounds;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub use macos::connect_unix;
#[cfg(target_os = "macos")]
pub use macos::{
    configure_event_loop, configure_window, connect_docker, content_size, docker_default_endpoints,
    install_menu, open_inspector, set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT,
    MODIFIER_TEXT,
};

#[cfg(target_os = "windows")]
mod windows;
// `self::`: the `windows` crate has the same name.
#[cfg(target_os = "windows")]
#[allow(unused_imports)]
pub use self::windows::connect_unix;
#[cfg(target_os = "windows")]
pub use self::windows::{
    configure_event_loop, configure_window, connect_docker, content_size, docker_default_endpoints,
    install_menu, open_inspector, set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT,
    MODIFIER_TEXT,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
#[allow(unused_imports)]
pub use linux::connect_unix;
#[cfg(target_os = "linux")]
pub use linux::{
    configure_event_loop, configure_window, connect_docker, content_size, docker_default_endpoints,
    install_menu, open_inspector, set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT,
    MODIFIER_TEXT,
};

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod generic;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[allow(unused_imports)]
pub use generic::connect_unix;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub use generic::{
    configure_event_loop, configure_window, connect_docker, content_size, docker_default_endpoints,
    install_menu, open_inspector, set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT,
    MODIFIER_TEXT,
};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod child;

#[cfg(unix)]
mod socket;

#[cfg(target_os = "windows")]
mod pipe;

pub(crate) mod docker;

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod app_icon;

#[cfg(any(target_os = "linux", test))]
mod desktop_entry;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
mod icon;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
mod profile;
#[cfg(any(target_os = "windows", target_os = "linux", test))]
mod shortcuts;

/// `bounds` as wry's rectangle, in logical pixels. Linux positions its
/// webviews itself.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn rect(bounds: Bounds) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(bounds.x, bounds.y).into(),
        size: LogicalSize::new(bounds.width, bounds.height).into(),
    }
}

/// A connected byte stream, as returned by `connect_unix` and `connect_docker`.
pub trait Stream: std::io::Read + std::io::Write {}

impl<T: std::io::Read + std::io::Write> Stream for T {}
