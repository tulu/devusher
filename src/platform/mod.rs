//! Everything that depends on the operating system. This is the only place in
//! `src/` allowed to contain `#[cfg(target_os = ...)]`.
//!
//! Contract: `macos.rs` and `generic.rs` (every other OS) export the same
//! items with the same signatures, re-exported from here:
//!
//! - `Pane`: one child webview occupying a rectangle of the window.
//!   - `Pane::build(window, bounds, visible, configure) -> Result<Pane, String>`
//!     builds it; `configure` adds everything except the parent, the bounds
//!     and the visibility.
//!   - `Pane::webview(&self) -> &WebView`.
//!   - `Pane::set_bounds(&self, Bounds)` moves it (top-left based logical
//!     pixels, as returned by `layout::layout`).
//!   - `Pane::set_visible(&self, bool)` shows or hides it.
//! - `configure_window(WindowBuilder) -> WindowBuilder`: platform options for
//!   the main window, applied before it is built.
//! - `set_app_icon() -> Result<(), String>`: sets the application icon from the
//!   PNG embedded in the binary; main thread only.
//! - `setup_after_first_webview() -> Result<(), String>`: one-time setup that
//!   needs wry's classes to exist; called after the sidebar and the toolbar
//!   are built and before the first tab is created.
//! - `install_menu(tab_names: &[&str], proxy: EventLoopProxy<UserEvent>)
//!   -> Result<(), String>`: the native menu, which owns every keyboard
//!   shortcut. Custom items reach the app as `UserEvent::Ipc(Source::Menu, id)`.
//! - `open_inspector(&WebView)`: opens the Web Inspector of a tab webview the
//!   host created.
//! - `connect_unix(path: &Path, timeout: Duration) -> io::Result<Box<dyn Stream>>`:
//!   connects to the unix socket at `path`, with `timeout` as its read and
//!   write timeouts. On platforms without unix sockets it returns an
//!   `ErrorKind::Unsupported` error. Needs no display, so the headless modes
//!   may call it.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{
    configure_window, connect_unix, install_menu, open_inspector, set_app_icon,
    setup_after_first_webview, Pane,
};

#[cfg(not(target_os = "macos"))]
mod generic;
#[cfg(not(target_os = "macos"))]
pub use generic::{
    configure_window, connect_unix, install_menu, open_inspector, set_app_icon,
    setup_after_first_webview, Pane,
};

/// A connected byte stream, as returned by `connect_unix`.
pub trait Stream: std::io::Read + std::io::Write {}

impl<T: std::io::Read + std::io::Write> Stream for T {}
