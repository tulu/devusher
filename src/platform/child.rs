//! The plain wry child webview that every platform but macOS and Linux uses
//! for a `Pane`. The platform file (`generic.rs`, `windows.rs`) adds
//! `Pane::build`, which calls [`Pane::build_in`] with its own `WebContext`.

use tao::window::Window;
use wry::{WebContext, WebView, WebViewBuilder};

use crate::layout::Bounds;

/// A plain wry child webview of the main window.
pub struct Pane {
    webview: WebView,
}

impl Pane {
    /// Builds a webview occupying `bounds` of the window, in `context` when
    /// given (wry's default otherwise). `configure` adds everything except the
    /// parent, the context, the bounds and the visibility.
    pub fn build_in(
        window: &Window,
        context: Option<&mut WebContext>,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        let builder = WebViewBuilder::new_as_child(window);
        let builder = match context {
            Some(context) => builder.with_web_context(context),
            None => builder,
        };
        let webview = configure(builder)
            .with_bounds(super::rect(bounds))
            .with_visible(visible)
            .build()
            .map_err(|err| err.to_string())?;
        Ok(Pane { webview })
    }

    pub fn webview(&self) -> &WebView {
        &self.webview
    }

    pub fn set_bounds(&self, bounds: Bounds) {
        let _ = self.webview.set_bounds(super::rect(bounds));
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = self.webview.set_visible(visible);
    }
}
