//! The IPC contract between webviews and the host.
//!
//! Webviews send short UTF-8 strings (at most 64 bytes). The native menu
//! (keyboard shortcuts) sends `tab:<k>`, `reload`, `back`, `forward` and
//! `devtools` through the same path, as `Source::Menu`:
//! - `ready` (sidebar): the sidebar loaded; the host re-sends status and active tab.
//! - `select:<i>` (sidebar): select the service at index `<i>` of the config.
//! - `tab:<k>` (sidebar, toolbar, menu; k = 1..9): select the k-th service
//!   that has a tab, in sidebar order (see `tab_services`).
//! - `reload` (sidebar, toolbar, menu): reload the active tab.
//! - `devtools` (sidebar, toolbar, menu): open the Web Inspector of the active tab.
//! - `back` / `forward` (sidebar, toolbar, menu): move the active tab through
//!   its history.
//! - `nav` (any tab, hidden ones included): a document loaded or its history
//!   entry changed; the host marks that tab as loaded and, if it is the active
//!   tab, reads its `location.href`.
//! - `ready` is also accepted from the toolbar.
//!
//! Tab pages are untrusted web content that happen to get `window.ipc`, so
//! every message is validated strictly and anything unexpected is **ignored**.
//! `nav` is the only message a tab page may send, and its only effect is
//! asking the host to re-read `location.href` (no page data is carried):
//! every other message from a tab is ignored, active or not. Never add
//! commands that read files, run commands, change config or open arbitrary
//! URLs. The toolbar only ever *displays* the address of the active tab: there
//! is no way to type or send a URL.
//! This module is pure so the whole contract is unit tested without a GUI.

use serde::Serialize;

use crate::config::Service;
use crate::groups::{display_order, sections, Section};
use crate::health::{Check, Status};

/// Longest accepted message, in bytes. Anything longer is ignored.
pub const MAX_MESSAGE_BYTES: usize = 64;

/// Placeholder in `sidebar.html` that is replaced by the sidebar data.
pub const SIDEBAR_PLACEHOLDER: &str = "__SIDEBAR__";

/// Number of `tab:<k>` shortcuts (Cmd+1..9 on macOS, Ctrl+1..9 on Windows).
const SHORTCUTS: usize = 9;

/// Which webview sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Sidebar,
    Toolbar,
    /// A tab webview, identified by its service index.
    Tab(usize),
    /// The host's native menu, which owns every keyboard shortcut. Its item
    /// ids are messages and go through the same rules as everything else.
    Menu,
}

/// A syntactically valid message, before it is checked against the app state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Ready,
    Select(usize),
    /// `tab:<k>` with k in 1..=9.
    Tab(u8),
    Reload,
    DevTools,
    Back,
    Forward,
    Nav,
}

/// What the host should do with a message that passed every check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Re-send status and active tab to the sidebar, and the URL to the toolbar.
    SendState,
    /// Select the service at this index (it is guaranteed to have a tab).
    SelectService(usize),
    ReloadActive,
    DevToolsActive,
    BackActive,
    ForwardActive,
    /// Tab `<i>` committed a document or changed its history entry: mark it
    /// loaded, and read `location.href` now if it is the active tab.
    PageLoaded(usize),
}

/// Why a message was ignored. Only used for `--verbose`: every variant has
/// the same effect (nothing happens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ignored {
    /// Longer than `MAX_MESSAGE_BYTES`.
    TooLong,
    /// Not in the grammar.
    Malformed,
    /// A tab sent something other than `nav`.
    TabNotNav,
    /// A valid message from a sender that may not send it: `ready` from the
    /// menu, `select:<i>` from the toolbar or the menu, `nav` from anything
    /// but a tab.
    WrongSender,
    /// `select:<i>` past the last service of the config.
    SelectOutOfRange,
    /// `select:<i>` of a service without a `url`.
    SelectWithoutTab,
    /// `tab:<k>` with fewer than `k` services that have a tab.
    TabOutOfRange,
    /// `reload`, `devtools`, `back` or `forward` with no active tab.
    NoActiveTab,
}

impl Ignored {
    /// The reason, as logged by `--verbose`.
    pub fn reason(self) -> &'static str {
        match self {
            Ignored::TooLong => "malformed: longer than 64 bytes",
            Ignored::Malformed => "malformed: not a known message",
            Ignored::TabNotNav => "a tab may only send nav",
            Ignored::WrongSender => "not accepted from this sender",
            Ignored::SelectOutOfRange => "select: no service at that index",
            Ignored::SelectWithoutTab => "select: that service has no tab",
            Ignored::TabOutOfRange => "tab: no tab at that position",
            Ignored::NoActiveTab => "no active tab",
        }
    }
}

/// Parses the message grammar. Returns `None` for anything not listed in the module docs.
pub fn parse_message(text: &str) -> Option<Message> {
    if text.len() > MAX_MESSAGE_BYTES {
        return None;
    }
    match text {
        "ready" => return Some(Message::Ready),
        "reload" => return Some(Message::Reload),
        "devtools" => return Some(Message::DevTools),
        "back" => return Some(Message::Back),
        "forward" => return Some(Message::Forward),
        "nav" => return Some(Message::Nav),
        _ => {}
    }
    if let Some(digits) = text.strip_prefix("select:") {
        return parse_index(digits).map(Message::Select);
    }
    if let Some(digits) = text.strip_prefix("tab:") {
        return match digits.as_bytes() {
            [digit @ b'1'..=b'9'] => Some(Message::Tab(digit - b'0')),
            _ => None,
        };
    }
    None
}

/// Plain ASCII decimal digits only: no sign, no whitespace, no leading zeros.
fn parse_index(digits: &str) -> Option<usize> {
    let bytes = digits.as_bytes();
    if bytes.is_empty() || bytes.len() > 6 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    digits.parse().ok()
}

/// Config indices of the services that have a tab, in the order the sidebar
/// shows them (groups in order, services in order inside each). `tab:<k>`,
/// the shortcut hints, the Tabs menu and the startup tab follow this order.
pub fn tab_services(services: &[Service]) -> Vec<usize> {
    display_order(&sections(services))
        .into_iter()
        .filter(|&index| services[index].has_tab())
        .collect()
}

/// Labels of the Tabs menu: the item for `tab:<k>` is the k-th name.
pub fn tab_names(services: &[Service]) -> Vec<&str> {
    tab_services(services)
        .into_iter()
        .take(SHORTCUTS)
        .map(|index| services[index].name.as_str())
        .collect()
}

/// Validates a raw message against the current app state.
///
/// Rules, on top of the grammar:
/// - A tab may only send `nav`, hidden ones included: it carries no data and
///   only marks that tab as loaded (and probes it if it is active). Every
///   other message from a tab is ignored, so a page cannot steer the UI.
/// - `nav` is only accepted from a tab.
/// - `ready` is only accepted from the sidebar and the toolbar.
/// - `select:<i>` is only accepted from the sidebar.
/// - `select:<i>` needs `<i>` to be a service that has a tab.
/// - `tab:<k>` needs a k-th tab to exist.
/// - `reload`, `devtools`, `back` and `forward` need an active tab.
///
/// `service_count` (the number of services in the config) only tells the two
/// `select:<i>` reasons apart; it never changes whether a message is accepted.
pub fn decide(
    text: &str,
    source: Source,
    active: Option<usize>,
    tab_services: &[usize],
    service_count: usize,
) -> Result<Action, Ignored> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err(Ignored::TooLong);
    }
    let message = parse_message(text).ok_or(Ignored::Malformed)?;

    if let Source::Tab(index) = source {
        return match message {
            Message::Nav => Ok(Action::PageLoaded(index)),
            _ => Err(Ignored::TabNotNav),
        };
    }

    let on_active = |action| active.map(|_| action).ok_or(Ignored::NoActiveTab);
    match message {
        Message::Ready if matches!(source, Source::Sidebar | Source::Toolbar) => {
            Ok(Action::SendState)
        }
        Message::Select(index) if source == Source::Sidebar => {
            if tab_services.contains(&index) {
                Ok(Action::SelectService(index))
            } else if index >= service_count {
                Err(Ignored::SelectOutOfRange)
            } else {
                Err(Ignored::SelectWithoutTab)
            }
        }
        Message::Tab(k) => tab_services
            .get(usize::from(k) - 1)
            .map(|&index| Action::SelectService(index))
            .ok_or(Ignored::TabOutOfRange),
        Message::Reload => on_active(Action::ReloadActive),
        Message::DevTools => on_active(Action::DevToolsActive),
        Message::Back => on_active(Action::BackActive),
        Message::Forward => on_active(Action::ForwardActive),
        Message::Ready | Message::Select(_) | Message::Nav => Err(Ignored::WrongSender),
    }
}

#[derive(Serialize)]
struct SidebarEntry<'a> {
    name: &'a str,
    #[serde(rename = "hasTab")]
    has_tab: bool,
    /// False for a service without a check: a collapsed group's summary dot
    /// ignores it.
    checked: bool,
    shortcut: Option<usize>,
}

#[derive(Serialize)]
struct SidebarData<'a> {
    /// One entry per service, in config order.
    services: Vec<SidebarEntry<'a>>,
    /// The display order. A single unnamed section means no headers.
    sections: Vec<Section>,
    /// What precedes the digit of a shortcut hint (`platform::MODIFIER_HINT`).
    modifier: &'a str,
}

/// The data of the sidebar: services in config order, the sections that lay
/// them out and the shortcut `modifier` label. It never contains URLs.
pub fn sidebar_json(services: &[Service], modifier: &str) -> String {
    let mut shortcuts = vec![None; services.len()];
    for (k, &index) in tab_services(services).iter().take(SHORTCUTS).enumerate() {
        shortcuts[index] = Some(k + 1);
    }
    let entries = services
        .iter()
        .zip(shortcuts)
        .map(|(service, shortcut)| SidebarEntry {
            name: &service.name,
            has_tab: service.has_tab(),
            checked: service.health.is_some(),
            shortcut,
        })
        .collect();
    script_safe_json(&SidebarData {
        services: entries,
        sections: sections(services),
        modifier,
    })
}

/// JSON for a `<script>` element: no string in it can close the element or
/// open an HTML comment.
fn script_safe_json(value: &impl Serialize) -> String {
    let json = serde_json::to_string(value).expect("plain data always serializes");
    json.replace("</", "<\\/").replace("<!--", "<\\!--")
}

/// Fills the `__SIDEBAR__` placeholder of the sidebar template.
pub fn render_sidebar_html(template: &str, services: &[Service], modifier: &str) -> String {
    template.replacen(SIDEBAR_PLACEHOLDER, &sidebar_json(services, modifier), 1)
}

/// Placeholder in `toolbar.html` that is replaced by the toolbar data.
pub const TOOLBAR_PLACEHOLDER: &str = "__TOOLBAR__";

#[derive(Serialize)]
struct ToolbarData<'a> {
    /// What precedes a key in the tooltips (`platform::MODIFIER_TEXT`).
    modifier: &'a str,
}

/// Fills the `__TOOLBAR__` placeholder of the toolbar template.
pub fn render_toolbar_html(template: &str, modifier: &str) -> String {
    let data = script_safe_json(&ToolbarData { modifier });
    template.replacen(TOOLBAR_PLACEHOLDER, &data, 1)
}

/// Placeholder in `placeholder.html` that is replaced by the page data.
pub const DATA_PLACEHOLDER: &str = "__DATA__";

#[derive(Serialize)]
struct PlaceholderData<'a> {
    name: &'a str,
    url: &'a str,
    reason: &'a str,
    /// What precedes the reload key in the hint (`platform::MODIFIER_TEXT`).
    modifier: &'a str,
}

/// Why a tab has nothing to show, for the placeholder page.
pub fn placeholder_reason(health: Option<&Check>) -> String {
    match health {
        Some(Check::Tcp(target)) => format!("Nothing is listening on {target}"),
        Some(Check::Http { target, .. }) => format!("Nothing is answering on {target}"),
        Some(Check::Docker { container }) => {
            format!("Docker container {container} is not running")
        }
        None => "The service is not answering".to_string(),
    }
}

/// Fills the `__DATA__` placeholder of the empty-state page shown in a tab
/// whose service is down.
pub fn render_placeholder_html(template: &str, service: &Service, modifier: &str) -> String {
    let data = PlaceholderData {
        name: &service.name,
        url: service.url.as_deref().unwrap_or_default(),
        reason: &placeholder_reason(service.health.as_ref()),
        modifier,
    };
    template.replacen(DATA_PLACEHOLDER, &script_safe_json(&data), 1)
}

/// Script for `window.setStatus`, one entry per service in config order.
pub fn set_status_script(statuses: &[Status]) -> String {
    let names: Vec<String> = statuses
        .iter()
        .map(|status| format!("\"{}\"", status.as_str()))
        .collect();
    format!("window.setStatus([{}])", names.join(","))
}

/// Longest address accepted from a tab, in bytes. Longer ones are dropped.
pub const MAX_URL_BYTES: usize = 2048;

/// Whether `url` is an http:// or https:// address. Only those count as a
/// loaded page: the placeholder and a failed first load are `about:blank`.
pub fn is_http_url(url: &str) -> bool {
    let has_scheme = |scheme: &str| {
        url.get(..scheme.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
    };
    has_scheme("http://") || has_scheme("https://")
}

/// Decodes the answer to the `location.href` probe.
///
/// wry hands the script result over JSON-encoded, so a real answer is a JSON
/// string. Anything else (an empty payload when the page has nothing loaded,
/// non-string JSON, garbage), an address that is not http(s) or one over
/// `MAX_URL_BYTES` gives `None`.
pub fn decode_url_payload(payload: &str) -> Option<String> {
    // A JSON string needs at most 6 bytes per content byte (`\u00XX`) plus
    // quotes: anything bigger cannot decode to an acceptable address.
    if payload.len() > MAX_URL_BYTES * 6 + 2 {
        return None;
    }
    let url: String = serde_json::from_str(payload).ok()?;
    (url.len() <= MAX_URL_BYTES && is_http_url(&url)).then_some(url)
}

/// Script for the toolbar's `window.setUrl`. The URL comes from the page, so it
/// is passed as a JSON string literal and can never break out of the call.
/// `loaded` is false while the tab shows nothing yet and `url` is the
/// configured address (shown muted).
pub fn set_url_script(url: &str, loaded: bool) -> String {
    let literal = serde_json::to_string(url).expect("a string always serializes");
    format!("window.setUrl({literal}, {loaded})")
}

/// Script for `window.setActive`, `-1` when there is no active service.
pub fn set_active_script(active: Option<usize>) -> String {
    match active {
        Some(index) => format!("window.setActive({index})"),
        None => "window.setActive(-1)".to_string(),
    }
}

#[cfg(test)]
mod tests;
