//! The keyboard shortcuts of the Windows menu, as plain data, and the match of
//! a key press against them.
//!
//! On Windows the menu sees no key pressed while a WebView2 webview has focus
//! (the page runs in another process), so `windows.rs` matches key presses
//! itself, from WebView2 and from its own windows, with [`menu_id`]. The menu
//! shows the first shortcut of each item.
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

/// The id of the menu item that the key press `virtual_key` with `modifiers`
/// stands for, `None` when it is no shortcut. `tabs` is the number of items in
/// the Tabs menu: a digit past it is no shortcut.
pub fn menu_id(virtual_key: u32, modifiers: Modifiers, tabs: usize) -> Option<String> {
    let matches = |shortcut: &Shortcut| {
        shortcut.modifiers == modifiers && shortcut.key.virtual_key() == virtual_key
    };
    let tab = (1..=TAB_SHORTCUTS)
        .take(tabs)
        .find(|&k| matches(&tab_shortcut(k)))
        .map(|k| format!("tab:{k}"));
    tab.or_else(|| {
        COMMANDS
            .iter()
            .find(|(_, _, shortcuts)| shortcuts.iter().any(matches))
            .map(|(id, _, _)| id.to_string())
    })
}

#[cfg(test)]
mod tests;
