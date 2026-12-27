//! The keyboard shortcuts of the Windows and Linux menus, as plain data, and
//! the match of a key press against them.
//!
//! On Windows the menu sees no key pressed while a WebView2 webview has focus
//! (the page runs in another process), so `windows.rs` matches key presses
//! itself, from WebView2 and from its own windows, with [`menu_id`]. On Linux
//! `linux.rs` matches every key press the main window gets, before the
//! focused webview does, with [`gtk_menu_id`]. The menu shows the first
//! shortcut of each item.
//!
//! Pure, so it is unit tested on every platform.

/// Modifier keys held during a key press. A shortcut matches only with
/// exactly its modifiers: Ctrl+Alt is AltGr on many keyboard layouts and
/// never part of a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// The keys the shortcuts use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A digit of the top row, 1 to 9.
    Digit(u8),
    R,
    I,
    F5,
    F12,
    Left,
    Right,
}

impl Key {
    /// The Windows virtual-key code (`VK_*` in WinUser.h).
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn virtual_key(self) -> u32 {
        match self {
            Key::Digit(digit) => 0x30 + u32::from(digit),
            Key::R => 0x52,
            Key::I => 0x49,
            Key::F5 => 0x74,
            Key::F12 => 0x7b,
            Key::Left => 0x25,
            Key::Right => 0x27,
        }
    }

    /// The GDK key value (`GDK_KEY_*` in gdkkeysyms.h) the menu shows: the
    /// lower-case letter, as GTK accelerators use.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn gdk_keyval(self) -> u32 {
        match self {
            Key::Digit(digit) => 0x30 + u32::from(digit),
            Key::R => 0x72,
            Key::I => 0x69,
            Key::F5 => 0xffc2,
            Key::F12 => 0xffc9,
            Key::Left => 0xff51,
            Key::Right => 0xff53,
        }
    }

    /// The key a GDK key value stands for: either case of a letter (Shift
    /// or Caps Lock makes it upper case), and the keypad arrows (Num Lock
    /// off) for the arrows, as on Windows.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn from_gdk_keyval(keyval: u32) -> Option<Key> {
        match keyval {
            0x30..=0x39 => u8::try_from(keyval - 0x30).ok().map(Key::Digit),
            0x52 | 0x72 => Some(Key::R),
            0x49 | 0x69 => Some(Key::I),
            0xffc2 => Some(Key::F5),
            0xffc9 => Some(Key::F12),
            // GDK_KEY_Left, GDK_KEY_KP_Left.
            0xff51 | 0xff96 => Some(Key::Left),
            // GDK_KEY_Right, GDK_KEY_KP_Right.
            0xff53 | 0xff98 => Some(Key::Right),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

const fn with(ctrl: bool, alt: bool, shift: bool, key: Key) -> Shortcut {
    Shortcut {
        modifiers: Modifiers { ctrl, alt, shift },
        key,
    }
}

/// The menu items other than the tabs: their id (an IPC message, see
/// `ipc::decide`), their label and their shortcuts, the shown one first.
pub const COMMANDS: [(&str, &str, &[Shortcut]); 4] = [
    (
        "reload",
        "&Reload",
        &[
            with(true, false, false, Key::R),
            with(false, false, false, Key::F5),
        ],
    ),
    ("back", "&Back", &[with(false, true, false, Key::Left)]),
    (
        "forward",
        "&Forward",
        &[with(false, true, false, Key::Right)],
    ),
    (
        "devtools",
        "&Developer Tools",
        &[
            with(true, false, true, Key::I),
            with(false, false, false, Key::F12),
        ],
    ),
];

/// Most tabs with a shortcut: Ctrl+1 to Ctrl+9.
pub const TAB_SHORTCUTS: u8 = 9;

/// Ctrl+`k` selects the `k`-th tab (`tab:<k>`), `k` from 1 to 9.
pub fn tab_shortcut(k: u8) -> Shortcut {
    with(true, false, false, Key::Digit(k))
}

/// The id of the menu item whose shortcut `matches`, `None` when there is
/// none. `tabs` is the number of items in the Tabs menu: a digit past it is
/// no shortcut.
fn find_id(matches: impl Fn(&Shortcut) -> bool, tabs: usize) -> Option<String> {
    let tab = (1..=TAB_SHORTCUTS)
        .take(tabs)
        .find(|&k| matches(&tab_shortcut(k)))
        .map(|k| format!("tab:{k}"));
    tab.or_else(|| {
        COMMANDS
            .iter()
            .find(|(_, _, shortcuts)| shortcuts.iter().any(&matches))
            .map(|(id, _, _)| id.to_string())
    })
}

/// The id of the menu item that the key press `virtual_key` with `modifiers`
/// stands for, `None` when it is no shortcut. `tabs` is the number of items in
/// the Tabs menu: a digit past it is no shortcut.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn menu_id(virtual_key: u32, modifiers: Modifiers, tabs: usize) -> Option<String> {
    find_id(
        |shortcut| shortcut.modifiers == modifiers && shortcut.key.virtual_key() == virtual_key,
        tabs,
    )
}

/// The id of the menu item that a key press with `modifiers` stands for,
/// `None` when it is no shortcut. `keyvals` are the GDK key values of the
/// pressed key, the one GDK reported first and then the others the key
/// types on the keyboard layout (its other levels and groups): the first
/// one that is a shortcut wins. This makes Ctrl+1 the key that types `&`
/// and `1` on a French layout, and Ctrl+R the key that types `к` on a
/// Russian one, as on Windows. `tabs` is as for [`menu_id`].
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gtk_menu_id(
    keyvals: impl IntoIterator<Item = u32>,
    modifiers: Modifiers,
    tabs: usize,
) -> Option<String> {
    keyvals
        .into_iter()
        .filter_map(Key::from_gdk_keyval)
        .find_map(|key| {
            find_id(
                |shortcut| shortcut.modifiers == modifiers && shortcut.key == key,
                tabs,
            )
        })
}

/// A menu label with a Windows mnemonic (`&Reload`) as a GTK mnemonic label
/// (`_Reload`): `&` marks the mnemonic and `&&` is a literal `&`, a literal
/// `_` becomes `__`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gtk_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len() + 1);
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        match c {
            '&' => match chars.next() {
                Some('&') => out.push('&'),
                Some(next) => {
                    out.push('_');
                    if next == '_' {
                        out.push('_');
                    }
                    out.push(next);
                }
                None => out.push('&'),
            },
            '_' => out.push_str("__"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
