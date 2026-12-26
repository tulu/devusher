//! App state: the window, the sidebar, the toolbar and one lazily created tab
//! per service with a `url`. Handles IPC actions and health updates. Only
//! touched from the main thread.

use std::time::{Duration, Instant};

use tao::event_loop::EventLoopProxy;
use tao::window::Window;

use crate::config::Service;
use crate::health::{Check, Report, Status};
use crate::ipc::{
    decide, decode_url_payload, is_http_url, render_placeholder_html, render_sidebar_html,
    render_toolbar_html, set_active_script, set_status_script, set_url_script, tab_services,
    Action, Ignored, Source, MAX_MESSAGE_BYTES,
};
use crate::layout::{layout, Layout};
use crate::log::{health_transition, ignored_message, reach_transition, sender, Logger};
use crate::platform::{open_inspector, Pane, MODIFIER_HINT, MODIFIER_TEXT};
use crate::UserEvent;

/// Shortest gap between two `location.href` probes on the same tab, so a page
/// spamming `nav` messages cannot flood the webview with evaluations.
const MIN_PROBE_GAP: Duration = Duration::from_millis(50);
const SIDEBAR_HTML: &str = include_str!("sidebar.html");
const TOOLBAR_HTML: &str = include_str!("toolbar.html");
const PLACEHOLDER_HTML: &str = include_str!("placeholder.html");
const KEYS_JS: &str = include_str!("keys.js");

/// A tab webview and what the host knows about it.
struct Tab {
    pane: Pane,
    /// True once the tab committed an http(s) document: its `keys.js` sent
    /// `nav` (also while hidden). The placeholder page never counts, and
    /// showing it resets this to false. Until a tab commits its first
    /// navigation, wry queues every script and drops its callback, and
    /// `keys.js` never runs.
    loaded: bool,
    /// Last http(s) address the page reported, empty until a probe answers
    /// for a loaded tab.
    url: String,
    /// Last time a `location.href` probe was sent, for rate-limiting.
    last_probe: Option<Instant>,
}

/// Window plus every webview. Only touched from the main thread.
pub struct App {
    // Field order matters: webviews are dropped before the window they live in.
    sidebar: Pane,
    toolbar: Pane,
    /// One slot per service, indexed like the config. `None` until first selected
    /// (or forever, for services without a `url`).
    tabs: Vec<Option<Tab>>,
    window: Window,
    proxy: EventLoopProxy<UserEvent>,
    services: Vec<Service>,
    /// Service indices that have a tab, in sidebar order (`ipc::tab_services`).
    tab_services: Vec<usize>,
    active: Option<usize>,
    /// Health of each service: the sidebar dots.
    statuses: Vec<Status>,
    /// Reachability of each service: drives the tabs (placeholder, loading
    /// when the service comes back, reload).
    reach: Vec<Status>,
    /// True once the toolbar sent `ready` (`window.setUrl` is defined).
    toolbar_ready: bool,
    /// Address currently shown (or waiting to be shown) in the toolbar.
    shown_url: String,
    /// Whether `shown_url` is the page's real address (normal style) or the
    /// configured one of a tab that has not loaded (muted).
    shown_loaded: bool,
    log: Logger,
}

impl App {
    pub fn new(
        window: Window,
        proxy: EventLoopProxy<UserEvent>,
        services: Vec<Service>,
        log: Logger,
    ) -> Result<App, String> {
        let layout = window_layout(&window);
        let ipc_proxy = proxy.clone();
        let from = sender(Source::Sidebar, &services);
        let sidebar_html = render_sidebar_html(SIDEBAR_HTML, &services, MODIFIER_HINT);
        let sidebar = Pane::build(&window, layout.sidebar, true, |builder| {
            builder
                .with_html(sidebar_html)
                .with_devtools(cfg!(debug_assertions))
                .with_initialization_script(KEYS_JS)
                .with_ipc_handler(move |request| {
                    forward_ipc(&ipc_proxy, Source::Sidebar, request.body(), log, &from);
                })
        })
        .map_err(|err| format!("cannot create the sidebar webview: {err}"))?;

        let ipc_proxy = proxy.clone();
        let from = sender(Source::Toolbar, &services);
        let toolbar = Pane::build(&window, layout.toolbar, true, |builder| {
            builder
                .with_html(render_toolbar_html(TOOLBAR_HTML, MODIFIER_TEXT))
                .with_devtools(cfg!(debug_assertions))
                .with_initialization_script(KEYS_JS)
                .with_ipc_handler(move |request| {
                    forward_ipc(&ipc_proxy, Source::Toolbar, request.body(), log, &from);
                })
        })
        .map_err(|err| format!("cannot create the toolbar webview: {err}"))?;

        let tab_services = tab_services(&services);
        let tabs = services.iter().map(|_| None).collect();
        let statuses = vec![Status::Unknown; services.len()];
        let reach = statuses.clone();
        Ok(App {
            sidebar,
            toolbar,
            tabs,
            window,
            proxy,
            services,
            tab_services,
            active: None,
            statuses,
            reach,
            toolbar_ready: false,
            shown_url: String::new(),
            shown_loaded: false,
            log,
        })
    }

    /// What the health thread checks, one entry per service in config order.
    pub fn health_checks(&self) -> Vec<Option<Check>> {
        self.services.iter().map(|s| s.health.clone()).collect()
    }

    /// Startup selection: the first service in the sidebar that has a `url`.
    /// If none has one, only the sidebar is shown.
    pub fn select_initial(&mut self) {
        if let Some(&first) = self.tab_services.first() {
            self.select(first);
        }
    }

    /// Recomputes bounds for the sidebar, the toolbar and **every** tab,
    /// hidden ones too.
    pub fn relayout(&self) {
        let layout = window_layout(&self.window);
        self.sidebar.set_bounds(layout.sidebar);
        self.toolbar.set_bounds(layout.toolbar);
        for tab in self.tabs.iter().flatten() {
            tab.pane.set_bounds(layout.content);
        }
    }

    /// Shows the active tab's address in the toolbar: the real address once a
    /// probe reported one, otherwise the configured URL, muted. Nothing is
    /// sent before the toolbar sends `ready`, because wry flushes queued
    /// scripts at navigation commit before `toolbar.html` defines `setUrl`.
    fn refresh_url(&mut self) {
        let (url, loaded) = match self.active_tab() {
            Some(tab) if !tab.url.is_empty() => (tab.url.clone(), true),
            Some(_) => {
                let configured = self
                    .active
                    .and_then(|index| self.services[index].url.clone());
                (configured.unwrap_or_default(), false)
            }
            None => (String::new(), false),
        };
        if url != self.shown_url || loaded != self.shown_loaded {
            self.shown_url = url;
            self.shown_loaded = loaded;
            if self.toolbar_ready {
                let _ = self
                    .toolbar
                    .webview()
                    .evaluate_script(&set_url_script(&self.shown_url, loaded));
            }
        }
    }

    /// The empty-state page for the tab of service `index`.
    fn placeholder_html(&self, index: usize) -> String {
        render_placeholder_html(PLACEHOLDER_HTML, &self.services[index], MODIFIER_TEXT)
    }

    /// Asks the active tab for its address if it is loaded; the answer
    /// arrives later as `UserEvent::Url`. Called after `nav`, when switching
    /// to a tab and from the periodic refresh.
    ///
    /// Never call `WebView::url()` in this crate: in wry 0.45 on macOS it
    /// dereferences `WKWebView.URL` without a nil check and aborts the process
    /// while a tab has not committed a navigation yet. wry's `on_page_load`
    /// handler goes through the same function, so page-load notifications come
    /// from `keys.js` (`nav` over IPC) instead.
    pub fn probe_active_url(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let Some(Some(tab)) = self.tabs.get_mut(index) else {
            return;
        };
        let now = Instant::now();
        if !should_probe(true, tab.loaded, tab.last_probe, now) {
            return;
        }
        tab.last_probe = Some(now);
        let proxy = self.proxy.clone();
        let _ = tab
            .pane
            .webview()
            .evaluate_script_with_callback("location.href", move |payload| {
                if let Some(url) = decode_url_payload(&payload) {
                    let _ = proxy.send_event(UserEvent::Url(index, url));
                }
            });
    }

    /// Applies an address reported by tab `index`. Ignored: late answers from
    /// a tab that is no longer active, anything that is not http(s) (the
    /// placeholder and a failed first load are `about:blank`) and answers for
    /// a tab that is not loaded, such as a probe sent to a page that the
    /// placeholder replaced before the answer arrived.
    pub fn apply_url(&mut self, index: usize, url: String) {
        if self.active != Some(index) || !is_http_url(&url) {
            return;
        }
        let Some(Some(tab)) = self.tabs.get_mut(index) else {
            return;
        };
        if !tab.loaded {
            return;
        }
        tab.url = url;
        self.refresh_url();
    }

    /// Applies a health report: `dots` go to the sidebar, `reach` drives the
    /// tabs. When a service becomes unreachable its tab shows the placeholder,
    /// even if it had a real page (that page's state is lost), and from then
    /// on behaves like a tab that never loaded: it loads its URL once the
    /// service is reachable again. This also covers a first tab created before
    /// the first result, whose failed load WKWebView shows as blank. An
    /// unhealthy but reachable service (HTTP 503) keeps showing its page.
    pub fn set_statuses(&mut self, report: Report) {
        let Report { dots, reach } = report;
        if dots.len() != self.services.len() || reach.len() != self.services.len() {
            return;
        }
        self.log_transitions(&dots, &reach);
        for (index, (&previous, &new)) in self.reach.iter().zip(&reach).enumerate() {
            let Some(Some(tab)) = self.tabs.get_mut(index) else {
                continue;
            };
            let service = &self.services[index];
            if should_show_placeholder_on_status_change(previous, new) {
                let html = render_placeholder_html(PLACEHOLDER_HTML, service, MODIFIER_TEXT);
                let _ = tab.pane.webview().load_html(&html);
                tab.loaded = false;
                tab.url.clear();
            } else if should_load_on_status_change(previous, new, tab.loaded) {
                if let Some(url) = &service.url {
                    let _ = tab.pane.webview().load_url(url);
                }
            }
        }
        self.statuses = dots;
        self.reach = reach;
        self.send_status();
        self.refresh_url();
    }

    /// `--verbose`: one line per changed dot, and one per changed
    /// reachability of a service that has a tab (nothing else uses it).
    fn log_transitions(&self, dots: &[Status], reach: &[Status]) {
        for (index, service) in self.services.iter().enumerate() {
            if let Some(line) = health_transition(&service.name, self.statuses[index], dots[index])
            {
                self.log.log(line);
            }
            if !service.has_tab() {
                continue;
            }
            if let Some(line) = reach_transition(&service.name, self.reach[index], reach[index]) {
                self.log.log(line);
            }
        }
    }

    fn send_status(&self) {
        let _ = self
            .sidebar
            .webview()
            .evaluate_script(&set_status_script(&self.statuses));
    }

    fn send_active(&self) {
        let _ = self
            .sidebar
            .webview()
            .evaluate_script(&set_active_script(self.active));
    }

    pub fn handle_ipc(&mut self, source: Source, text: &str) {
        let decision = decide(
            text,
            source,
            self.active,
            &self.tab_services,
            self.services.len(),
        );
        let action = match decision {
            Ok(action) => action,
            Err(ignored) => {
                let from = sender(source, &self.services);
                self.log.log(ignored_message(text, &from, ignored));
                return;
            }
        };
        match action {
            Action::SendState => match source {
                Source::Sidebar => {
                    self.send_status();
                    self.send_active();
                }
                Source::Toolbar => {
                    self.toolbar_ready = true;
                    let _ = self
                        .toolbar
                        .webview()
                        .evaluate_script(&set_url_script(&self.shown_url, self.shown_loaded));
                }
                Source::Tab(_) | Source::Menu => {}
            },
            Action::SelectService(index) => self.select(index),
            Action::ReloadActive => self.reload_active(),
            Action::BackActive => self.navigate_history("history.back()"),
            Action::ForwardActive => self.navigate_history("history.forward()"),
            Action::PageLoaded(index) => {
                // The only place a tab becomes loaded: `keys.js` sends `nav`,
                // and only from an http(s) page.
                if let Some(Some(tab)) = self.tabs.get_mut(index) {
                    tab.loaded = true;
                }
                if self.active == Some(index) {
                    self.probe_active_url();
                }
            }
            Action::DevToolsActive => {
                if let Some(tab) = self.active_tab() {
                    open_inspector(tab.pane.webview());
                }
            }
        }
    }

    /// Reloads the active tab. A tab that never loaded (its service was
    /// unreachable) has no page to reload: while the service is still
    /// unreachable the placeholder
    /// is rendered again (no point navigating to a dead URL), otherwise the
    /// configured URL is loaded again.
    fn reload_active(&mut self) {
        let Some(index) = self.active else {
            return;
        };
        let placeholder =
            (self.reach.get(index) == Some(&Status::Down)).then(|| self.placeholder_html(index));
        let Some(Some(tab)) = self.tabs.get_mut(index) else {
            return;
        };
        let loaded = tab.loaded;
        if loaded {
            let _ = tab.pane.webview().evaluate_script("location.reload()");
        } else if let Some(html) = placeholder {
            let _ = tab.pane.webview().load_html(&html);
        } else if let Some(url) = &self.services[index].url {
            let _ = tab.pane.webview().load_url(url);
        }
        let _ = tab.pane.webview().focus();
        self.probe_active_url();
    }

    /// Runs `history.back()` or `history.forward()` in the active tab. Skipped
    /// for a tab that never loaded: wry would queue the script and run it right
    /// after the next successful load.
    fn navigate_history(&mut self, script: &str) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let loaded = tab.loaded;
        if loaded {
            let _ = tab.pane.webview().evaluate_script(script);
        }
        // A click on a toolbar button moved keyboard focus to the toolbar.
        let _ = tab.pane.webview().focus();
        self.probe_active_url();
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.active
            .and_then(|index| self.tabs.get(index))
            .and_then(Option::as_ref)
    }

    /// Makes the tab of service `index` the visible one, creating it lazily.
    /// If the tab cannot be created the previous tab stays active.
    fn select(&mut self, index: usize) {
        if !self.ensure_tab(index) {
            return;
        }
        if self.active != Some(index) {
            if let Some(previous) = self.active_tab() {
                previous.pane.set_visible(false);
            }
            self.active = Some(index);
            if let Some(tab) = self.active_tab() {
                tab.pane.set_visible(true);
            }
            self.refresh_url();
            // Only probes a tab that already loaded: a brand-new tab gets its
            // first probe after `keys.js` sends `nav`.
            self.probe_active_url();
        }
        // Also when it was already active: the sidebar expands the group of
        // the active service, which the user may have collapsed since.
        self.send_active();
        if let Some(tab) = self.active_tab() {
            let _ = tab.pane.webview().focus();
        }
    }

    /// Creates the tab webview for service `index` if it does not exist yet.
    fn ensure_tab(&mut self, index: usize) -> bool {
        match self.tabs.get(index) {
            Some(Some(_)) => return true,
            Some(None) => {}
            None => return false,
        }
        let Some(url) = self.services[index].url.clone() else {
            return false;
        };

        // A service that is known to be unreachable gets the placeholder
        // instead of a dead URL (WKWebView would stay blank). Unknown or
        // reachable loads the URL.
        let placeholder = (self.reach[index] == Status::Down).then(|| self.placeholder_html(index));
        let content = window_layout(&self.window).content;
        let ipc_proxy = self.proxy.clone();
        let log = self.log;
        let from = sender(Source::Tab(index), &self.services);
        let built = Pane::build(&self.window, content, false, |builder| {
            let builder = match placeholder {
                Some(html) => builder.with_html(html),
                None => builder.with_url(url),
            };
            builder
                .with_devtools(true)
                .with_initialization_script(KEYS_JS)
                .with_ipc_handler(move |request| {
                    forward_ipc(&ipc_proxy, Source::Tab(index), request.body(), log, &from);
                })
        });
        match built {
            Ok(pane) => {
                self.tabs[index] = Some(Tab {
                    pane,
                    loaded: false,
                    url: String::new(),
                    last_probe: None,
                });
                true
            }
            Err(err) => {
                eprintln!(
                    "devusher: cannot open the tab \"{}\": {err}",
                    self.services[index].name
                );
                false
            }
        }
    }
}

/// Hands a raw message to the main thread. Oversized messages are dropped here
/// (and logged with `--verbose`) so a page cannot flood the event loop with
/// big strings.
fn forward_ipc(
    proxy: &EventLoopProxy<UserEvent>,
    source: Source,
    body: &str,
    log: Logger,
    from: &str,
) {
    if body.len() <= MAX_MESSAGE_BYTES {
        let _ = proxy.send_event(UserEvent::Ipc(source, body.to_string()));
    } else {
        log.log(ignored_message(body, from, Ignored::TooLong));
    }
}

/// Whether a tab must load its URL because of a reachability change: its
/// service went from Down to Up and the tab never loaded a document. Unknown
/// -> Up is only the first result for a service that was already up, whose
/// tab is loading normally, so it does not count.
fn should_load_on_status_change(previous: Status, new: Status, loaded: bool) -> bool {
    previous == Status::Down && new == Status::Up && !loaded
}

/// Whether a `location.href` probe may be sent to a tab. Only the active tab
/// is probed, only once it loaded an http(s) page (before that wry would queue
/// the script and drop its callback, or it would read the placeholder's
/// `about:blank`), and at most once per `MIN_PROBE_GAP`, so a page spamming
/// `nav` cannot flood the webview with evaluations.
fn should_probe(active: bool, loaded: bool, last_probe: Option<Instant>, now: Instant) -> bool {
    active && loaded && last_probe.is_none_or(|last| now.duration_since(last) >= MIN_PROBE_GAP)
}

/// Whether a tab must show the placeholder because of a reachability change:
/// its service just went down (from Unknown or Up), whether or not the tab had a
/// real page. Down -> Down is not a change, so a placeholder already showing
/// is kept.
fn should_show_placeholder_on_status_change(previous: Status, new: Status) -> bool {
    previous != Status::Down && new == Status::Down
}

fn window_layout(window: &Window) -> Layout {
    let size = window.inner_size().to_logical::<u32>(window.scale_factor());
    layout(size.width, size.height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::{Outcome, ServiceDebounce};

    #[test]
    fn a_blank_tab_loads_when_its_service_comes_up() {
        assert!(should_load_on_status_change(
            Status::Down,
            Status::Up,
            false
        ));
    }

    #[test]
    fn a_tab_that_already_loaded_is_never_reloaded() {
        assert!(!should_load_on_status_change(
            Status::Down,
            Status::Up,
            true
        ));
    }

    #[test]
    fn only_a_down_to_up_change_loads() {
        let all = [Status::Up, Status::Down, Status::Unknown];
        for previous in all {
            for new in all {
                let expected = previous == Status::Down && new == Status::Up;
                assert_eq!(
                    should_load_on_status_change(previous, new, false),
                    expected,
                    "{previous:?} -> {new:?}"
                );
            }
        }
    }

    #[test]
    fn staying_up_does_not_load_again() {
        assert!(!should_load_on_status_change(Status::Up, Status::Up, false));
    }

    #[test]
    fn only_the_active_loaded_tab_is_probed() {
        let now = Instant::now();
        assert!(should_probe(true, true, None, now));
        assert!(!should_probe(true, false, None, now));
        assert!(!should_probe(false, true, None, now));
        assert!(!should_probe(false, false, None, now));
    }

    #[test]
    fn probes_are_throttled_by_min_probe_gap() {
        let start = Instant::now();
        let soon = start + MIN_PROBE_GAP / 2;
        let later = start + MIN_PROBE_GAP;
        assert!(!should_probe(true, true, Some(start), soon));
        assert!(should_probe(true, true, Some(start), later));
        // The gap never makes an unloaded or hidden tab probe-able.
        assert!(!should_probe(true, false, Some(start), later));
        assert!(!should_probe(false, true, Some(start), later));
    }

    #[test]
    fn the_first_result_down_shows_the_placeholder() {
        assert!(should_show_placeholder_on_status_change(
            Status::Unknown,
            Status::Down
        ));
    }

    #[test]
    fn going_down_from_up_shows_the_placeholder_even_over_a_real_page() {
        assert!(should_show_placeholder_on_status_change(
            Status::Up,
            Status::Down
        ));
    }

    #[test]
    fn coming_up_does_not_show_the_placeholder() {
        assert!(!should_show_placeholder_on_status_change(
            Status::Down,
            Status::Up
        ));
    }

    #[test]
    fn a_placeholder_already_showing_is_not_rendered_again() {
        assert!(!should_show_placeholder_on_status_change(
            Status::Down,
            Status::Down
        ));
    }

    #[test]
    fn only_a_change_to_down_shows_the_placeholder() {
        let all = [Status::Up, Status::Down, Status::Unknown];
        for previous in all {
            for new in all {
                let expected = previous != Status::Down && new == Status::Down;
                assert_eq!(
                    should_show_placeholder_on_status_change(previous, new),
                    expected,
                    "{previous:?} -> {new:?}"
                );
            }
        }
    }

    #[test]
    fn placeholder_and_load_never_both_apply() {
        let all = [Status::Up, Status::Down, Status::Unknown];
        for previous in all {
            for new in all {
                for loaded in [false, true] {
                    assert!(
                        !(should_show_placeholder_on_status_change(previous, new)
                            && should_load_on_status_change(previous, new, loaded)),
                        "{previous:?} -> {new:?}, loaded {loaded}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_health_flap_with_reach_up_never_shows_the_placeholder_or_reloads() {
        let mut service = ServiceDebounce::default();
        let mut previous = Status::Unknown;
        for health in [
            Status::Up,
            Status::Down,
            Status::Down,
            Status::Up,
            Status::Down,
            Status::Down,
        ] {
            service.update(Outcome {
                health,
                reachable: Status::Up,
            });
            let reach = service.reachable.status();
            assert!(!should_show_placeholder_on_status_change(previous, reach));
            assert!(!should_load_on_status_change(previous, reach, true));
            previous = reach;
        }
        // The dot did go red.
        assert_eq!(service.health.status(), Status::Down);
        assert_eq!(service.reachable.status(), Status::Up);
    }

    #[test]
    fn the_first_health_result_of_a_running_service_does_not_load() {
        assert!(!should_load_on_status_change(
            Status::Unknown,
            Status::Up,
            false
        ));
    }
}
