//! Windows: WebView2 child webviews (wry) sharing one profile folder under
//! `%LOCALAPPDATA%`, the native menu (muda) with keyboard shortcuts that work
//! wherever the keyboard focus is, and the window and taskbar icon.
//!
//! Keyboard shortcuts: while a webview has focus its key presses go to the
//! WebView2 browser process, so neither the menu nor tao's message loop sees
//! them. WebView2 reports them to the host as `AcceleratorKeyPressed` (every
//! key with Ctrl or Alt held, and keys that type nothing such as F5), whatever
//! the page shows, a never-loaded tab included. Key presses on devusher's own
//! windows (the main window, wry's container windows) go through tao's message
//! loop, where a message hook sees them. Both match the key against
//! `shortcuts` and send the menu item id, like a click on the menu.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use tao::event_loop::{EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{
    EventLoopBuilderExtWindows, WindowBuilderExtWindows, WindowExtWindows,
};
use tao::window::{Icon, Window, WindowBuilder};
use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::EventRegistrationToken;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{IsChild, MSG, WM_KEYDOWN, WM_SYSKEYDOWN};
use wry::{WebContext, WebView, WebViewBuilder, WebViewExtWindows};

use super::icon::downscale;
use super::profile::webview_data_directory;
use super::shortcuts::{self, Key, Modifiers, Shortcut, COMMANDS, TAB_SHORTCUTS};
use super::Stream;
use crate::ipc::Source;
use crate::layout::Bounds;
use crate::UserEvent;

pub use super::child::Pane;

/// `Ctrl+1` in the sidebar.
pub const MODIFIER_HINT: &str = "Ctrl+";
/// `Ctrl+R` in sentences and tooltips.
pub const MODIFIER_TEXT: &str = "Ctrl+";

impl Pane {
    /// Builds a webview occupying `bounds` of the window, with the shared
    /// profile folder and the keyboard shortcuts. `configure` adds everything
    /// except the parent, the bounds and the visibility.
    pub fn build(
        window: &Window,
        bounds: Bounds,
        visible: bool,
        configure: impl for<'p> FnOnce(WebViewBuilder<'p>) -> WebViewBuilder<'p>,
    ) -> Result<Pane, String> {
        // wry only reads the folder, when it creates the WebView2 environment.
        let mut context = WebContext::new(Some(data_directory().to_path_buf()));
        let pane = Pane::build_in(window, Some(&mut context), bounds, visible, configure)?;
        if let Err(err) = watch_shortcuts(pane.webview()) {
            eprintln!("devusher: keyboard shortcuts may not work in a webview: {err}");
        }
        Ok(pane)
    }
}

/// The WebView2 profile folder of every webview. They all use the same folder
/// with the same environment options, so they share one browser process.
fn data_directory() -> &'static Path {
    static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
    DIRECTORY.get_or_init(|| {
        let directory = webview_data_directory(
            std::env::var_os("LOCALAPPDATA"),
            std::env::var_os("USERPROFILE"),
            &std::env::temp_dir(),
        );
        // A folder that cannot be created makes WebView2 fail with its own error.
        let _ = std::fs::create_dir_all(&directory);
        directory
    })
}

/// What the key hooks need, set by `install_menu`. Main thread only.
struct ShortcutTarget {
    /// The main window, which owns the menu.
    window: isize,
    /// Items in the Tabs menu.
    tabs: usize,
    proxy: EventLoopProxy<UserEvent>,
}

thread_local! {
    static SHORTCUT_TARGET: RefCell<Option<ShortcutTarget>> = const { RefCell::new(None) };
}

/// Sends the menu item id the key press stands for, if any, and returns
/// whether it is a shortcut. A repeat (the key held down) sends nothing.
fn press(virtual_key: u32, modifiers: Modifiers, repeat: bool) -> bool {
    SHORTCUT_TARGET.with_borrow(|target| {
        let Some(target) = target else {
            return false;
        };
        let Some(id) = shortcuts::menu_id(virtual_key, modifiers, target.tabs) else {
            return false;
        };
        if !repeat {
            let _ = target.proxy.send_event(UserEvent::Ipc(Source::Menu, id));
        }
        true
    })
}

/// Ctrl, Alt and Shift as the keyboard state of this thread has them. A
/// WebView2 window is a child of ours, so Windows attaches its input to this
/// thread and the state includes the keys pressed in a page.
fn held_modifiers() -> Modifiers {
    // SAFETY: `GetKeyState` only reads this thread's keyboard state.
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) } < 0;
    Modifiers {
        ctrl: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
    }
}

/// Handles the shortcuts pressed while `webview` has focus, before the page
/// and WebView2's own keys (F5, Ctrl+R, F12, Alt+Left, ...) see them.
fn watch_shortcuts(webview: &WebView) -> windows::core::Result<()> {
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(|_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut virtual_key = 0;
        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
        // SAFETY: `args` is the event's live argument object, used during the
        // event on the main thread; the out pointers are locals.
        unsafe {
            args.KeyEventKind(&mut kind)?;
            args.VirtualKey(&mut virtual_key)?;
            args.PhysicalKeyStatus(&mut status)?;
        }
        let down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
        if down && press(virtual_key, held_modifiers(), status.WasKeyDown.as_bool()) {
            // SAFETY: as above.
            unsafe { args.SetHandled(true)? };
        }
        Ok(())
    }));
    let mut token = EventRegistrationToken::default();
    // SAFETY: the controller belongs to `webview`, which is alive; it keeps
    // its own reference to the handler.
    unsafe {
        webview
            .controller()
            .add_AcceleratorKeyPressed(&handler, &mut token)
    }
}

/// Sees the key presses on devusher's own windows: the main window and wry's
/// container windows, which have focus when no webview has. They are never
/// consumed: nothing else acts on these keys there, and a consumed Alt+Left
/// would make the Alt release open the menu bar.
pub fn configure_event_loop(builder: &mut EventLoopBuilder<UserEvent>) {
    builder.with_msg_hook(|msg| {
        // SAFETY: tao passes the `MSG` it just got from `GetMessageW`.
        let msg = unsafe { &*msg.cast::<MSG>() };
        if (msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN) && in_main_window(msg.hwnd) {
            // Bit 30 of a key-down's lParam: the key was already down.
            let repeat = msg.lParam.0 & (1 << 30) != 0;
            press(msg.wParam.0 as u32, held_modifiers(), repeat);
        }
        false
    });
}

/// Whether `hwnd` is the main window or one of its descendants.
fn in_main_window(hwnd: HWND) -> bool {
    SHORTCUT_TARGET.with_borrow(|target| {
        target.as_ref().is_some_and(|target| {
            let window = HWND(target.window as *mut _);
            // SAFETY: `IsChild` only compares window handles.
            hwnd == window || unsafe { IsChild(window, hwnd) }.as_bool()
        })
    })
}

/// The application icon, embedded so the binary needs no files at runtime.
const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");
/// Title bar and taskbar icon sizes, in pixels: twice their size at 100 %
/// scaling, so Windows only ever shrinks them.
const WINDOW_ICON_SIZE: u32 = 32;
const TASKBAR_ICON_SIZE: u32 = 64;

/// The application icon in the title bar and the taskbar. Without it the
/// window keeps the default icon and says why on stderr.
pub fn configure_window(builder: WindowBuilder) -> WindowBuilder {
    match app_icons() {
        Ok((window_icon, taskbar_icon)) => builder
            .with_window_icon(Some(window_icon))
            .with_taskbar_icon(Some(taskbar_icon)),
        Err(err) => {
            eprintln!("devusher: cannot set the application icon: {err}");
            builder
        }
    }
}

fn app_icons() -> Result<(Icon, Icon), String> {
    let (rgba, width, height) = decode_icon()?;
    let icon = |size| {
        let pixels = downscale(&rgba, width, height, size)
            .ok_or_else(|| format!("the icon is smaller than {size} pixels"))?;
        Icon::from_rgba(pixels, size, size).map_err(|err| err.to_string())
    };
    Ok((icon(WINDOW_ICON_SIZE)?, icon(TASKBAR_ICON_SIZE)?))
}

/// The embedded PNG as RGBA pixels, with its width and height.
fn decode_icon() -> Result<(Vec<u8>, u32, u32), String> {
    let mut decoder = png::Decoder::new(APP_ICON_PNG);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|err| err.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|err| err.to_string())?;
    let pixels = &buffer[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[red, green, blue]| [red, green, blue, u8::MAX])
            .collect(),
        other => return Err(format!("the icon is {other:?}, not RGB or RGBA")),
    };
    Ok((rgba, frame.width, frame.height))
}

/// The icon is set by `configure_window`, on the window itself.
pub fn set_app_icon() -> Result<(), String> {
    Ok(())
}

pub fn setup_after_first_webview() -> Result<(), String> {
    Ok(())
}

/// Menu bar: File (Exit), View (reload, history, developer tools) and Tabs
/// (the first nine services with a tab in sidebar order, labelled
/// `tab_names`). No Edit menu: WebView2 handles Ctrl+C, Ctrl+V, Ctrl+X, Ctrl+A
/// and Ctrl+Z itself. The ids of the custom items are IPC messages (`tab:<k>`,
/// `reload`, ...) that go through `ipc::decide` as `Source::Menu`, from a
/// click or from a shortcut (see the module docs). The menu's accelerators
/// only label the items: muda's accelerator table is never used, because it
/// would miss every key pressed in a webview.
pub fn install_menu(
    window: &Window,
    tab_names: &[&str],
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let hwnd = window.hwnd();
    SHORTCUT_TARGET.set(Some(ShortcutTarget {
        window: hwnd,
        tabs: tab_names.len().min(usize::from(TAB_SHORTCUTS)),
        proxy: proxy.clone(),
    }));
    muda::MenuEvent::set_event_handler(Some(move |event: muda::MenuEvent| {
        let _ = proxy.send_event(UserEvent::Ipc(Source::Menu, event.id.0));
    }));
    build_menu(hwnd, tab_names).map_err(|err| err.to_string())
}

fn build_menu(hwnd: isize, tab_names: &[&str]) -> muda::Result<()> {
    use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let file_menu = Submenu::with_items("&File", true, &[&PredefinedMenuItem::quit(None)])?;
    let [reload, back, forward, devtools] = COMMANDS.map(|(id, label, shortcuts)| {
        MenuItem::with_id(id, label, true, shortcuts.first().copied().map(accelerator))
    });
    let view_menu = Submenu::with_items(
        "&View",
        true,
        &[
            &reload,
            &PredefinedMenuItem::separator(),
            &back,
            &forward,
            &PredefinedMenuItem::separator(),
            &devtools,
        ],
    )?;
    let tabs_menu = Submenu::new("&Tabs", true);
    for (k, name) in (1..=TAB_SHORTCUTS).zip(tab_names) {
        // A single `&` would be read as a mnemonic marker.
        let label = name.replace('&', "&&");
        tabs_menu.append(&MenuItem::with_id(
            format!("tab:{k}"),
            label,
            true,
            Some(accelerator(shortcuts::tab_shortcut(k))),
        ))?;
    }
    let menu = Menu::new();
    menu.append_items(&[&file_menu, &view_menu])?;
    if !tab_names.is_empty() {
        menu.append(&tabs_menu)?;
    }
    // SAFETY: `hwnd` is tao's live main window, used on the thread that owns it.
    unsafe { menu.init_for_hwnd(hwnd)? };
    // The menu must outlive `main`'s locals: dropping it removes the menu bar.
    std::mem::forget(menu);
    Ok(())
}

/// The muda accelerator that labels a menu item with `shortcut`.
fn accelerator(shortcut: Shortcut) -> muda::accelerator::Accelerator {
    use muda::accelerator::{Accelerator, Code, Modifiers as Held};

    const DIGITS: [Code; 10] = [
        Code::Digit0,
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
    let mut held = Held::empty();
    held.set(Held::CONTROL, shortcut.modifiers.ctrl);
    held.set(Held::ALT, shortcut.modifiers.alt);
    held.set(Held::SHIFT, shortcut.modifiers.shift);
    let code = match shortcut.key {
        Key::Digit(digit) => DIGITS[usize::from(digit.min(9))],
        Key::R => Code::KeyR,
        Key::I => Code::KeyI,
        Key::F5 => Code::F5,
        Key::F12 => Code::F12,
        Key::Left => Code::ArrowLeft,
        Key::Right => Code::ArrowRight,
    };
    Accelerator::new(Some(held), code)
}

pub fn open_inspector(webview: &WebView) {
    webview.open_devtools();
}

pub fn connect_unix(_path: &Path, _timeout: Duration) -> io::Result<Box<dyn Stream>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unix sockets are not supported on this platform",
    ))
}
