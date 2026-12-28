//! Linux: WebKitGTK webviews (wry) in one `gtk::Layout` below a GTK menu bar,
//! sharing one website data folder under the XDG data directory, keyboard
//! shortcuts that work wherever the keyboard focus is, and the window icon,
//! with the desktop entry the desktop needs to show it.
//!
//! Not verified on a Linux desktop yet: CI builds, lints and tests it.
//!
//! Webviews: wry's `new_as_child` only works on X11, so every webview is
//! built with `new_gtk` inside a `gtk::Layout` that fills the window below
//! the menu bar, which works on X11 and Wayland. Unlike a `gtk::Fixed` (the
//! container wry positions itself), a `gtk::Layout` does not ask for the size
//! of its children, so the window can still shrink below the panes' current
//! size; `Pane` positions and sizes its webview itself.
//!
//! Keyboard shortcuts: GTK gives every key press to the main window first,
//! and the window's default handler passes it on to the focused widget. A
//! `key-press-event` handler on the window matches the key against
//! `shortcuts` and stops it there, so neither the page nor WebKitGTK's own
//! keys see it, in a tab that never loaded too. The menu only labels the
//! items with their shortcut: it has no `gtk::AccelGroup`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopBuilder, EventLoopProxy};
use tao::platform::unix::WindowExtUnix;
use tao::window::{Window, WindowBuilder};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

use super::app_icon::{AppIcon, APP_ICON_PNG};
use super::desktop_entry::{desktop_entry, needs_writing};
use super::profile::{desktop_files, webkitgtk_data_directory};
use super::shortcuts::{self, gtk_mnemonic, Modifiers, Shortcut, COMMANDS, TAB_SHORTCUTS};
use crate::ipc::Source;
use crate::layout::Bounds;
use crate::UserEvent;

pub use super::socket::{connect_docker, connect_unix};
use crate::health::DockerEndpoint;

/// `Ctrl+1` in the sidebar.
pub const MODIFIER_HINT: &str = "Ctrl+";
/// `Ctrl+R` in sentences and tooltips.
pub const MODIFIER_TEXT: &str = "Ctrl+";

/// Docker Desktop's socket under `home` if it exists, else `/var/run/docker.sock`.
pub fn docker_default_endpoints(home: Option<&Path>) -> Vec<DockerEndpoint> {
    super::docker::unix_defaults(home)
}

thread_local! {
    /// The one web context of every webview: two contexts on the same data
    /// folder would each open it. Main thread only.
    static WEB_CONTEXT: RefCell<WebContext> =
        RefCell::new(WebContext::new(Some(data_directory())));
}

/// The website data folder of every webview (see
/// `profile::webkitgtk_data_directory`).
fn data_directory() -> PathBuf {
    let directory = webkitgtk_data_directory(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
        &std::env::temp_dir(),
    );
    let _ = std::fs::create_dir_all(&directory);
    directory
}

/// A WebKitGTK webview in the window's content layout.
pub struct Pane {
    webview: WebView,
    /// The GTK widget of `webview`, a child of `layout`.
    widget: gtk::Widget,
    layout: gtk::Layout,
}

impl Pane {
    /// Builds a webview occupying `bounds` of the content area, in the shared
    /// web context. `configure` adds everything except the parent, the bounds
    /// and the visibility.
    pub fn build(
        window: &Window,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        let layout = content_layout(window)?;
        let webview = WEB_CONTEXT
            .with_borrow_mut(|context| {
                let mut builder =
                    configure(WebViewBuilder::new_gtk(&layout).with_web_context(context))
                        .with_visible(visible);
                // wry starts the first load of the webviews of one context one
                // after the other, each once the previous one finished: a slow
                // service would hold back every new tab.
                let url = builder.attrs.url.take();
                let webview = builder.build()?;
                if let Some(url) = url {
                    webview.load_url(&url)?;
                }
                Ok::<_, wry::Error>(webview)
            })
            .map_err(|err| err.to_string())?;
        let widget = webview.webview().upcast::<gtk::Widget>();
        let pane = Pane {
            webview,
            widget,
            layout,
        };
        pane.set_bounds(bounds);
        Ok(pane)
    }

    pub fn webview(&self) -> &WebView {
        &self.webview
    }

    /// Moves the pane: its size request is its size, as the layout gives
    /// every child its requested size.
    pub fn set_bounds(&self, bounds: Bounds) {
        let int = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
        self.layout
            .move_(&self.widget, int(bounds.x), int(bounds.y));
        self.widget
            .set_size_request(int(bounds.width), int(bounds.height));
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = self.webview.set_visible(visible);
    }
}

/// The first child of `vbox` that is a `T`.
fn child_of<T: IsA<gtk::Widget>>(vbox: &gtk::Box) -> Option<T> {
    vbox.children()
        .into_iter()
        .find_map(|child| child.downcast::<T>().ok())
}

/// The `gtk::Layout` that holds every pane, below the menu bar in tao's box;
/// the first call adds it.
fn content_layout(window: &Window) -> Result<gtk::Layout, String> {
    let vbox = window.default_vbox().ok_or("the window has no GTK box")?;
    if let Some(layout) = child_of::<gtk::Layout>(vbox) {
        return Ok(layout);
    }
    let layout = gtk::Layout::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    vbox.pack_start(&layout, true, true, 0);
    layout.show();
    Ok(layout)
}

/// GTK's size of the window, which leaves out the decorations GTK draws
/// itself on Wayland (tao's inner size comes from the raw configure event),
/// less the menu bar, which is inside the window.
pub fn content_size(window: &Window) -> LogicalSize<u32> {
    let int = |value: i32| u32::try_from(value).unwrap_or(0);
    let (width, height) = window.gtk_window().size();
    // Its natural height, which the box gives it: its allocation is not
    // updated yet when tao reports a resize.
    let menu_height = window
        .default_vbox()
        .and_then(child_of::<gtk::MenuBar>)
        .map_or(0, |menu_bar| int(menu_bar.preferred_height().1));
    LogicalSize::new(int(width), int(height).saturating_sub(menu_height))
}

/// Shortcuts are matched on the main window (see `install_menu`).
pub fn configure_event_loop(_builder: &mut EventLoopBuilder<UserEvent>) {}

/// Window icon size, in pixels: the desktop shrinks it where it shows it.
const WINDOW_ICON_SIZE: u32 = 128;

/// The application icon of the window, and the desktop entry that lets the
/// desktop show it (see `install_desktop_entry`). Either one failing is said
/// on stderr and does not stop devusher.
pub fn configure_window(builder: WindowBuilder) -> WindowBuilder {
    if let Err(err) = install_desktop_entry() {
        eprintln!("devusher: cannot install the desktop entry: {err}");
    }
    match AppIcon::decode().and_then(|icon| icon.icon(WINDOW_ICON_SIZE)) {
        Ok(icon) => builder.with_window_icon(Some(icon)),
        Err(err) => {
            eprintln!("devusher: cannot set the application icon: {err}");
            builder
        }
    }
}

/// Writes the embedded icon and `devusher.desktop` naming it (see
/// `desktop_entry` and `profile::desktop_files`): the dock and the window
/// switcher only show the window's icon through a desktop entry that matches
/// the window. The desktop reads the entry when the window appears, so this
/// runs before the window is built. An entry without devusher's marker was
/// installed by the user or by a package and is left alone.
fn install_desktop_entry() -> Result<(), String> {
    let files = desktop_files(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
        .ok_or("neither XDG_DATA_HOME nor HOME is an absolute path")?;
    let exe =
        std::env::current_exe().map_err(|err| format!("cannot find the executable: {err}"))?;
    let entry = desktop_entry(&exe, &files.icon)?;
    if std::fs::read(&files.icon).ok().as_deref() != Some(APP_ICON_PNG) {
        write_file(&files.icon, APP_ICON_PNG)?;
    }
    let existing = match std::fs::read(&files.entry) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(format!("cannot read {}: {err}", files.entry.display())),
    };
    if needs_writing(existing.as_deref(), &entry) {
        write_file(&files.entry, entry.as_bytes())?;
    }
    Ok(())
}

/// Writes `contents` to `path`, creating its folder.
fn write_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let write = || {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, contents)
    };
    write().map_err(|err| format!("cannot write {}: {err}", path.display()))
}

/// The icon is set by `configure_window`, on the window itself.
pub fn set_app_icon() -> Result<(), String> {
    Ok(())
}

pub fn setup_after_first_webview() -> Result<(), String> {
    Ok(())
}

/// Menu bar: File (Quit), View (reload, history, developer tools) and Tabs
/// (the first nine services with a tab in sidebar order, labelled
/// `tab_names`), as on Windows. No Edit menu: WebKitGTK handles Ctrl+C,
/// Ctrl+V, Ctrl+X, Ctrl+A and Ctrl+Z itself. The ids of the custom items are
/// IPC messages (`tab:<k>`, `reload`, ...) that go through `ipc::decide` as
/// `Source::Menu`, from a click or from a shortcut (see the module docs).
/// Quit closes the window like its close button.
pub fn install_menu(
    window: &Window,
    tab_names: &[&str],
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let gtk_window = window.gtk_window();
    let tabs = tab_names.len().min(usize::from(TAB_SHORTCUTS));
    watch_shortcuts(gtk_window, tabs, proxy.clone());
    let vbox = window.default_vbox().ok_or("the window has no GTK box")?;
    let menu_bar = build_menu(gtk_window, tab_names, &proxy);
    vbox.pack_start(&menu_bar, false, false, 0);
    vbox.reorder_child(&menu_bar, 0);
    menu_bar.show_all();
    Ok(())
}

fn build_menu(
    window: &gtk::ApplicationWindow,
    tab_names: &[&str],
    proxy: &EventLoopProxy<UserEvent>,
) -> gtk::MenuBar {
    let command = |item: gtk::MenuItem, id: String, shortcut: Option<Shortcut>| {
        if let Some(shortcut) = shortcut {
            show_shortcut(&item, shortcut);
        }
        let proxy = proxy.clone();
        item.connect_activate(move |_| {
            let _ = proxy.send_event(UserEvent::Ipc(Source::Menu, id.clone()));
        });
        item
    };
    let separator = || gtk::SeparatorMenuItem::new().upcast::<gtk::MenuItem>();
    let submenu = |label: &str, items: &[gtk::MenuItem]| {
        let menu = gtk::Menu::new();
        for item in items {
            menu.append(item);
        }
        let top = gtk::MenuItem::with_mnemonic(label);
        top.set_submenu(Some(&menu));
        top
    };

    let quit = gtk::MenuItem::with_mnemonic("_Quit");
    let main_window = window.downgrade();
    quit.connect_activate(move |_| {
        if let Some(window) = main_window.upgrade() {
            window.close();
        }
    });
    let [reload, back, forward, devtools] = COMMANDS.map(|(id, label, shortcuts)| {
        command(
            gtk::MenuItem::with_mnemonic(&gtk_mnemonic(label)),
            id.to_string(),
            shortcuts.first().copied(),
        )
    });
    let tab_items: Vec<gtk::MenuItem> = (1..=TAB_SHORTCUTS)
        .zip(tab_names)
        .map(|(k, name)| {
            // A plain label: a service name has no mnemonic.
            command(
                gtk::MenuItem::with_label(name),
                format!("tab:{k}"),
                Some(shortcuts::tab_shortcut(k)),
            )
        })
        .collect();

    let menu_bar = gtk::MenuBar::new();
    menu_bar.append(&submenu("_File", &[quit]));
    menu_bar.append(&submenu(
        "_View",
        &[reload, separator(), back, forward, separator(), devtools],
    ));
    if !tab_items.is_empty() {
        menu_bar.append(&submenu("_Tabs", &tab_items));
    }
    menu_bar
}

/// Shows `shortcut` next to the label of `item`.
fn show_shortcut(item: &gtk::MenuItem, shortcut: Shortcut) {
    let Some(label) = item
        .child()
        .and_then(|child| child.downcast::<gtk::AccelLabel>().ok())
    else {
        return;
    };
    let mut held = gdk::ModifierType::empty();
    if shortcut.modifiers.ctrl {
        held.insert(gdk::ModifierType::CONTROL_MASK);
    }
    if shortcut.modifiers.alt {
        held.insert(gdk::ModifierType::MOD1_MASK);
    }
    if shortcut.modifiers.shift {
        held.insert(gdk::ModifierType::SHIFT_MASK);
    }
    label.set_accel(shortcut.key.gdk_keyval(), held);
}

/// Sends the menu item id of every shortcut pressed while the main window has
/// focus, and stops the key press there (see the module docs).
fn watch_shortcuts(window: &gtk::ApplicationWindow, tabs: usize, proxy: EventLoopProxy<UserEvent>) {
    // The hardware key of the last shortcut, until it is released: GTK
    // repeats a held key as more presses, which send nothing.
    let held: Rc<Cell<Option<u16>>> = Rc::default();
    let pressed = held.clone();
    window.connect_key_press_event(move |window, event| {
        let Some(id) = shortcut_id(window, event, tabs) else {
            return glib::Propagation::Proceed;
        };
        let key = Some(event.hardware_keycode());
        if pressed.replace(key) != key {
            let _ = proxy.send_event(UserEvent::Ipc(Source::Menu, id));
        }
        glib::Propagation::Stop
    });
    let released = held.clone();
    window.connect_key_release_event(move |_, event| {
        if released.get() == Some(event.hardware_keycode()) {
            released.set(None);
        }
        glib::Propagation::Proceed
    });
    // The release of a key held while the focus leaves never comes here.
    window.connect_focus_out_event(move |_, _| {
        held.set(None);
        glib::Propagation::Proceed
    });
}

/// The menu item id that a key press on the main window stands for, if any.
fn shortcut_id(
    window: &gtk::ApplicationWindow,
    event: &gdk::EventKey,
    tabs: usize,
) -> Option<String> {
    use gdk::ModifierType;

    let state = event.state();
    // The Super (logo) key is never part of a shortcut.
    if state
        .intersects(ModifierType::SUPER_MASK | ModifierType::HYPER_MASK | ModifierType::MOD4_MASK)
    {
        return None;
    }
    let modifiers = Modifiers {
        ctrl: state.contains(ModifierType::CONTROL_MASK),
        alt: state.contains(ModifierType::MOD1_MASK),
        shift: state.contains(ModifierType::SHIFT_MASK),
    };
    let id = shortcuts::gtk_menu_id([*event.keyval()], modifiers, tabs);
    // Without Ctrl or Alt only F5 and F12 are shortcuts, the same key on
    // every layout.
    if id.is_some() || !(modifiers.ctrl || modifiers.alt) {
        return id;
    }
    let keymap = gdk::Keymap::for_display(&window.display())?;
    let keyvals = keymap
        .entries_for_keycode(u32::from(event.hardware_keycode()))
        .into_iter()
        .map(|(_, keyval)| keyval);
    shortcuts::gtk_menu_id(keyvals, modifiers, tabs)
}

pub fn open_inspector(webview: &WebView) {
    webview.open_devtools();
}
