//! Everything that depends on the operating system. This is the only place in
//! `src/` allowed to contain `#[cfg(target_os = ...)]`.
//!
//! Contract: `macos.rs`, `windows.rs` and `generic.rs` (every other OS, Linux
//! for now) export the same items with the same signatures, re-exported from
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
//!
//! The other modules have no `cfg` inside: `child` is the plain wry webview
//! behind `Pane` on Windows and Linux; `shortcuts`, `icon` and `profile` are
//! pure parts of `windows.rs`, also built for the unit tests on every OS.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{
    configure_event_loop, configure_window, connect_unix, install_menu, open_inspector,
    set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT, MODIFIER_TEXT,
};

#[cfg(target_os = "windows")]
mod windows;
// `self::`: the `windows` crate has the same name.
#[cfg(target_os = "windows")]
pub use self::windows::{
    configure_event_loop, configure_window, connect_unix, install_menu, open_inspector,
    set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT, MODIFIER_TEXT,
};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod generic;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use generic::{
    configure_event_loop, configure_window, connect_unix, install_menu, open_inspector,
    set_app_icon, setup_after_first_webview, Pane, MODIFIER_HINT, MODIFIER_TEXT,
};

#[cfg(not(target_os = "macos"))]
mod child;

#[cfg(any(target_os = "windows", test))]
mod icon;
#[cfg(any(target_os = "windows", test))]
mod profile;
#[cfg(any(target_os = "windows", test))]
mod shortcuts;

/// A connected byte stream, as returned by `connect_unix`.
pub trait Stream: std::io::Read + std::io::Write {}

impl<T: std::io::Read + std::io::Write> Stream for T {}
