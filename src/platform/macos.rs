//! macOS: WKWebView child webviews, each inside its own `NSView` container,
//! the native menu (muda), the docked Web Inspector preference and the guard
//! around wry 0.45's new-window crash.

// objc 0.2's `sel!`/`msg_send!` expand to `cfg(feature = "cargo-clippy")`.
#![allow(unexpected_cfgs)]

use std::path::Path;
use std::ptr::NonNull;
use std::sync::OnceLock;

use objc::runtime::{Object, Sel};
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::{WebView, WebViewBuilder};

pub use super::socket::{connect_docker, connect_unix};
use crate::health::DockerEndpoint;
use crate::ipc::Source;
use crate::layout::{cocoa_frame, Bounds, Frame};
use crate::UserEvent;

/// `⌘1` in the sidebar, as the menu shows it.
pub const MODIFIER_HINT: &str = "\u{2318}";
/// `Cmd+R` in sentences and tooltips.
pub const MODIFIER_TEXT: &str = "Cmd+";

/// Docker Desktop's socket under `home` if it exists, else `/var/run/docker.sock`.
pub fn docker_default_endpoints(home: Option<&Path>) -> Vec<DockerEndpoint> {
    super::docker::unix_defaults(home)
}

/// A child webview and the `NSView` container it lives in.
///
/// Every webview gets its own container so that WebKit, which docks the Web
/// Inspector into the inspected webview's superview, only ever splits that
/// container: the sidebar, the toolbar and the other tabs never move.
pub struct Pane {
    // Field order matters: the webview leaves its container before the
    // container is removed and released.
    webview: WebView,
    host: ChildHost,
}

impl Pane {
    /// Builds a webview occupying `bounds` of the window. `configure` adds
    /// everything except the parent, the bounds and the visibility.
    pub fn build(
        window: &Window,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        let host = ChildHost::new(window, bounds, visible)?;
        let fill = Bounds {
            x: 0,
            y: 0,
            width: bounds.width,
            height: bounds.height,
        };
        let webview = configure(WebViewBuilder::new_as_child(&host))
            .with_bounds(super::rect(fill))
            .build()
            .map_err(|err| err.to_string())?;
        follow_container(&webview);
        Ok(Pane { webview, host })
    }

    pub fn webview(&self) -> &WebView {
        &self.webview
    }

    /// Moves the pane. Only the container frame is set: the webview follows
    /// through its autoresizing mask, and a docked inspector keeps the split
    /// WebKit chose inside the container.
    pub fn set_bounds(&self, bounds: Bounds) {
        self.host.set_bounds(bounds);
    }

    /// Shows or hides the pane. The container is hidden, which also hides an
    /// inspector docked in it.
    pub fn set_visible(&self, visible: bool) {
        self.host.set_visible(visible);
    }
}

/// The menu owns every shortcut (see `install_menu`).
pub fn configure_event_loop(_builder: &mut EventLoopBuilder<UserEvent>) {}

/// Native window tabbing makes AppKit add "Show Tab Bar" / "Show All Tabs" to
/// the View menu, and that tab bar covers the toolbar.
pub fn configure_window(builder: WindowBuilder) -> WindowBuilder {
    use tao::platform::macos::WindowBuilderExtMacOS;
    builder.with_automatic_window_tabbing(false)
}

/// The whole inner size: the menu bar is the global one.
pub fn content_size(window: &Window) -> LogicalSize<u32> {
    window.inner_size().to_logical(window.scale_factor())
}

/// The application icon, embedded so the binary needs no files at runtime.
const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// Sets the Dock / Cmd+Tab icon. Must run on the main thread, after the app
/// finished launching (an icon set earlier is not shown).
pub fn set_app_icon() -> Result<(), String> {
    use objc::rc::autoreleasepool;
    use objc::{class, msg_send, sel, sel_impl};

    // SAFETY: standard AppKit/Foundation calls on the main thread. `data` is
    // autoreleased (released by the pool); `image` is a +1 object we own and
    // release; `setApplicationIconImage:` takes its own retain.
    autoreleasepool(|| unsafe {
        let data: *mut Object = msg_send![
            class!(NSData),
            dataWithBytes: APP_ICON_PNG.as_ptr()
            length: APP_ICON_PNG.len()
        ];
        if data.is_null() {
            return Err("cannot create the icon data".to_string());
        }
        let image: *mut Object = msg_send![class!(NSImage), alloc];
        if image.is_null() {
            return Err("cannot allocate the icon image".to_string());
        }
        let image: *mut Object = msg_send![image, initWithData: data];
        if image.is_null() {
            return Err("the icon PNG could not be decoded".to_string());
        }
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            let _: () = msg_send![image, release];
            return Err("there is no NSApplication".to_string());
        }
        let _: () = msg_send![app, setApplicationIconImage: image];
        let _: () = msg_send![image, release];
        Ok(())
    })
}

/// Installs the new-window navigation guard (wry registers its delegate class
/// with the first webview) and the docked-inspector preference.
pub fn setup_after_first_webview() -> Result<(), String> {
    prefer_docked_inspector();
    guard_new_window_navigations()
}

/// Opens the Web Inspector of one of our tab webviews, docked at the bottom of
/// that tab. Only ever call this with webviews the host created.
pub fn open_inspector(webview: &WebView) {
    prefer_docked_inspector();
    webview.open_devtools();
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NsPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NsSize {
    width: f64,
    height: f64,
}

/// `NSRect` / `CGRect` on 64-bit macOS (`CGFloat` is `f64`).
#[repr(C)]
#[derive(Clone, Copy)]
struct NsRect {
    origin: NsPoint,
    size: NsSize,
}

impl From<Frame> for NsRect {
    fn from(frame: Frame) -> NsRect {
        NsRect {
            origin: NsPoint {
                x: frame.x,
                y: frame.y,
            },
            size: NsSize {
                width: frame.width,
                height: frame.height,
            },
        }
    }
}

/// A plain `NSView` added to the window's content view, used as the parent
/// of exactly one wry child webview. Owns one retain on the view.
struct ChildHost {
    view: NonNull<Object>,
}

impl ChildHost {
    /// Creates the container at `bounds` inside the window's content view. It
    /// must be in the window before wry builds the webview: wry reads
    /// `[parent window]` for the scale factor.
    fn new(window: &Window, bounds: Bounds, visible: bool) -> Result<ChildHost, String> {
        use objc::runtime::{BOOL, NO};
        use objc::{class, msg_send, sel, sel_impl};
        use tao::platform::macos::WindowExtMacOS;

        let ns_window = window.ns_window().cast::<Object>();
        // SAFETY: `ns_window` is tao's live NSWindow, used on the main thread.
        // `alloc`/`initWithFrame:` return a +1 view that `ChildHost` owns;
        // `addSubview:` adds the superview's own retain.
        unsafe {
            let content: *mut Object = msg_send![ns_window, contentView];
            if content.is_null() {
                return Err("the window has no content view".to_string());
            }
            let parent: NsRect = msg_send![content, bounds];
            let flipped: BOOL = msg_send![content, isFlipped];
            let frame = NsRect::from(cocoa_frame(bounds, parent.size.height, flipped != NO));
            let view: *mut Object = msg_send![class!(NSView), alloc];
            let view: *mut Object = msg_send![view, initWithFrame: frame];
            let view =
                NonNull::new(view).ok_or_else(|| "cannot create a container view".to_string())?;
            let host = ChildHost { view };
            host.set_visible(visible);
            let _: () = msg_send![content, addSubview: view.as_ptr()];
            Ok(host)
        }
    }

    /// Positions the container from top-left based `bounds`, against its
    /// superview's current height.
    fn set_bounds(&self, bounds: Bounds) {
        use objc::runtime::{BOOL, NO};
        use objc::{msg_send, sel, sel_impl};

        let view = self.view.as_ptr();
        // SAFETY: `view` is retained by `self`; plain NSView geometry calls.
        unsafe {
            let parent: *mut Object = msg_send![view, superview];
            if parent.is_null() {
                return;
            }
            let parent_bounds: NsRect = msg_send![parent, bounds];
            let flipped: BOOL = msg_send![parent, isFlipped];
            let frame = NsRect::from(cocoa_frame(
                bounds,
                parent_bounds.size.height,
                flipped != NO,
            ));
            let _: () = msg_send![view, setFrame: frame];
        }
    }

    fn set_visible(&self, visible: bool) {
        use objc::runtime::{BOOL, NO, YES};
        use objc::{msg_send, sel, sel_impl};

        let hidden: BOOL = if visible { NO } else { YES };
        // SAFETY: `view` is retained by `self`.
        unsafe {
            let _: () = msg_send![self.view.as_ptr(), setHidden: hidden];
        }
    }
}

impl raw_window_handle::HasWindowHandle for ChildHost {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{AppKitWindowHandle, RawWindowHandle, WindowHandle};

        let handle = AppKitWindowHandle::new(self.view.cast());
        // SAFETY: the view stays retained by `self` for as long as the
        // returned handle borrows it.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(handle)) })
    }
}

impl Drop for ChildHost {
    fn drop(&mut self) {
        use objc::{msg_send, sel, sel_impl};

        // SAFETY: drops the superview's retain, then the one `new` took.
        unsafe {
            let _: () = msg_send![self.view.as_ptr(), removeFromSuperview];
            let _: () = msg_send![self.view.as_ptr(), release];
        }
    }
}

/// Makes the WKWebView track its container's size. wry gives child webviews a
/// fixed size (`NSViewMinYMargin`); width + height sizable lets the container
/// alone drive the layout, so `relayout()` never fights a docked inspector.
fn follow_container(webview: &WebView) {
    use objc::{msg_send, sel, sel_impl};
    use wry::WebViewExtMacOS;

    const NS_VIEW_WIDTH_SIZABLE: usize = 2;
    const NS_VIEW_HEIGHT_SIZABLE: usize = 16;

    let wk: *mut Object = webview.webview();
    // SAFETY: `wk` is the live WKWebView owned by `webview`.
    unsafe {
        let _: () = msg_send![
            wk,
            setAutoresizingMask: NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE
        ];
    }
}

/// `-[WryNavigationDelegate webView:decidePolicyForNavigationAction:decisionHandler:]`.
type NavigationPolicyFn = extern "C" fn(&Object, Sel, *mut Object, *mut Object, *mut Object);

/// wry's own implementation, called for every navigation we do not cancel.
static WRY_NAVIGATION_POLICY: OnceLock<NavigationPolicyFn> = OnceLock::new();

/// Makes every webview cancel navigations that ask for a new window
/// (`target=_blank` links, `window.open`, forms with a `target`).
///
/// This works around wry 0.45 aborting on new-window navigations; re-test and
/// remove it when wry is upgraded.
///
/// wry 0.45 evaluates `[[action targetFrame] isMainFrame]` without a nil
/// check, and `targetFrame` is nil exactly for new-window requests: the
/// process aborts ("null reference produced") before any wry handler runs.
/// wry implements no `createWebViewWithConfiguration:` either, so such a
/// request could never open anything. The method is swapped once on wry's
/// shared delegate class, which exists after the first webview is built.
fn guard_new_window_navigations() -> Result<(), String> {
    use objc::runtime::{class_getInstanceMethod, method_setImplementation, Class, Imp, Method};
    use objc::{sel, sel_impl};

    if WRY_NAVIGATION_POLICY.get().is_some() {
        return Ok(());
    }
    let class = Class::get("WryNavigationDelegate")
        .ok_or("cannot guard new-window links: wry's navigation delegate class is missing")?;
    let selector = sel!(webView:decidePolicyForNavigationAction:decisionHandler:);
    // SAFETY: the method exists with this exact signature in wry 0.45 (checked
    // for null), and the swap happens on the main thread before any tab page
    // can navigate. The original implementation is stored before the swap.
    unsafe {
        let method = class_getInstanceMethod(class, selector) as *mut Method;
        if method.is_null() {
            return Err("cannot guard new-window links: wry's navigation policy is missing".into());
        }
        let original = std::mem::transmute::<Imp, NavigationPolicyFn>((*method).implementation());
        let _ = WRY_NAVIGATION_POLICY.set(original);
        let replacement: NavigationPolicyFn = decide_navigation_policy;
        method_setImplementation(
            method,
            std::mem::transmute::<NavigationPolicyFn, Imp>(replacement),
        );
    }
    Ok(())
}

extern "C" fn decide_navigation_policy(
    this: &Object,
    selector: Sel,
    webview: *mut Object,
    action: *mut Object,
    handler: *mut Object,
) {
    use objc::{msg_send, sel, sel_impl};

    const WK_NAVIGATION_ACTION_POLICY_CANCEL: isize = 0;

    // SAFETY: WebKit passes a live WKNavigationAction and a non-null
    // `void (^)(WKNavigationActionPolicy)` decision block.
    unsafe {
        if !action.is_null() && !handler.is_null() {
            let target: *mut Object = msg_send![action, targetFrame];
            if target.is_null() {
                let decide = &*(handler as *const block::Block<(isize,), ()>);
                decide.call((WK_NAVIGATION_ACTION_POLICY_CANCEL,));
                return;
            }
        }
    }
    if let Some(original) = WRY_NAVIGATION_POLICY.get() {
        original(this, selector, webview, action, handler);
    }
}

/// Tells WebKit, in devusher's own `NSUserDefaults` domain, to open
/// `_WKInspector` docked at the bottom of the inspected webview. WebKit docks
/// it inside the webview's superview, which is that tab's own container, so
/// the sidebar, the toolbar and the other tabs never move. WebKit saves the
/// user's dock choices to the same keys; setting them again makes every new
/// inspector start docked at the bottom.
fn prefer_docked_inspector() {
    use objc::runtime::YES;
    use objc::{class, msg_send, sel, sel_impl};

    const STARTS_ATTACHED: &[u8] =
        b"__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached";
    const ATTACHMENT_SIDE: &[u8] =
        b"__WebInspectorPageGroupLevel1__.WebKit2InspectorAttachmentSide";
    const SIDE_BOTTOM: isize = 0;
    const UTF8_ENCODING: usize = 4;

    // SAFETY: Standard Foundation calls; every key string is owned locally and
    // released.
    unsafe {
        let defaults: *mut Object = msg_send![class!(NSUserDefaults), standardUserDefaults];
        if defaults.is_null() {
            return;
        }
        let ns_string = |bytes: &[u8]| -> *mut Object {
            let string: *mut Object = msg_send![class!(NSString), alloc];
            if string.is_null() {
                return string;
            }
            msg_send![
                string,
                initWithBytes: bytes.as_ptr()
                length: bytes.len()
                encoding: UTF8_ENCODING
            ]
        };
        let key = ns_string(STARTS_ATTACHED);
        if !key.is_null() {
            let _: () = msg_send![defaults, setBool: YES forKey: key];
            let _: () = msg_send![key, release];
        }
        let key = ns_string(ATTACHMENT_SIDE);
        if !key.is_null() {
            let _: () = msg_send![defaults, setInteger: SIDE_BOTTOM forKey: key];
            let _: () = msg_send![key, release];
        }
    }
}

/// Menu bar: app and Edit items, plus View (reload, history, inspector) and
/// Tabs (the first nine services with a tab in sidebar order, labelled
/// `tab_names`). Installed after the window exists. Without a menu bar,
/// copy/paste and Cmd+Q do nothing in WKWebView.
///
/// Every shortcut belongs to this menu, including Cmd+1..9, Cmd+R, Cmd+[,
/// Cmd+] and Cmd+Alt+I. wry's child webviews return NO from
/// `performKeyEquivalent:`, so these reach the menu even while a page has
/// focus or a tab has nothing loaded (where no injected script would run), and
/// the page never sees the key. The ids of the custom items are IPC messages
/// (`tab:<k>`, `reload`, ...) that go through `ipc::decide` as `Source::Menu`.
pub fn install_menu(
    _window: &Window,
    tab_names: &[&str],
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let built = build_menu(tab_names);
    muda::MenuEvent::set_event_handler(Some(move |event: muda::MenuEvent| {
        let _ = proxy.send_event(UserEvent::Ipc(Source::Menu, event.id.0));
    }));
    built.map_err(|err| err.to_string())
}

fn build_menu(tab_names: &[&str]) -> muda::Result<()> {
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    const DIGITS: [Code; 9] = [
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    let cmd = |code| Some(Accelerator::new(Some(Modifiers::SUPER), code));

    let app_menu = Submenu::with_items(
        "devusher",
        true,
        &[
            &PredefinedMenuItem::close_window(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(None),
        ],
    )?;
    let edit_menu = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    )?;
    let view_menu = Submenu::with_items(
        "View",
        true,
        &[
            &MenuItem::with_id("reload", "Reload", true, cmd(Code::KeyR)),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("back", "Back", true, cmd(Code::BracketLeft)),
            &MenuItem::with_id("forward", "Forward", true, cmd(Code::BracketRight)),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                "devtools",
                "Open Web Inspector",
                true,
                Some(Accelerator::new(
                    Some(Modifiers::SUPER | Modifiers::ALT),
                    Code::KeyI,
                )),
            ),
        ],
    )?;
    let tabs_menu = Submenu::new("Tabs", true);
    for (k, (name, code)) in tab_names.iter().zip(DIGITS).enumerate() {
        // A single `&` would be read as a mnemonic marker.
        let label = name.replace('&', "&&");
        tabs_menu.append(&MenuItem::with_id(
            format!("tab:{}", k + 1),
            label,
            true,
            cmd(code),
        ))?;
    }
    let menu = Menu::new();
    menu.append_items(&[&app_menu, &edit_menu, &view_menu])?;
    if !tab_names.is_empty() {
        menu.append(&tabs_menu)?;
    }
    menu.init_for_nsapp();
    // The menu must outlive `main`'s locals: dropping it removes the menu bar.
    std::mem::forget(menu);
    Ok(())
}
