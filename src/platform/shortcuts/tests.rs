use super::*;
use crate::ipc::parse_message;

const NONE: Modifiers = Modifiers {
    ctrl: false,
    alt: false,
    shift: false,
};
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };
const CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    shift: true,
    ..NONE
};
const ALT_GR: Modifiers = Modifiers {
    ctrl: true,
    alt: true,
    ..NONE
};

fn id(key: Key, modifiers: Modifiers) -> Option<String> {
    menu_id(key.virtual_key(), modifiers, 9)
}

#[test]
fn ctrl_and_a_digit_select_that_tab() {
    for k in 1..=9 {
        assert_eq!(id(Key::Digit(k), CTRL), Some(format!("tab:{k}")), "{k}");
    }
}

#[test]
fn a_digit_past_the_last_tab_is_no_shortcut() {
    let digit = |k| Key::Digit(k).virtual_key();
    assert_eq!(menu_id(digit(3), CTRL, 3), Some("tab:3".to_string()));
    assert_eq!(menu_id(digit(4), CTRL, 3), None);
    assert_eq!(menu_id(digit(1), CTRL, 0), None);
    // Ctrl+0 never selects a tab.
    assert_eq!(menu_id(0x30, CTRL, 9), None);
}

#[test]
fn commands_have_every_shortcut_of_the_windows_set() {
    assert_eq!(id(Key::R, CTRL).as_deref(), Some("reload"));
    assert_eq!(id(Key::F5, NONE).as_deref(), Some("reload"));
    assert_eq!(id(Key::Left, ALT).as_deref(), Some("back"));
    assert_eq!(id(Key::Right, ALT).as_deref(), Some("forward"));
    assert_eq!(id(Key::I, CTRL_SHIFT).as_deref(), Some("devtools"));
    assert_eq!(id(Key::F12, NONE).as_deref(), Some("devtools"));
}

#[test]
fn only_the_exact_modifiers_match() {
    // Plain typing and other modifiers are no shortcut.
    assert_eq!(id(Key::R, NONE), None);
    assert_eq!(id(Key::R, CTRL_SHIFT), None);
    assert_eq!(id(Key::Digit(1), NONE), None);
    assert_eq!(id(Key::Digit(1), CTRL_SHIFT), None);
    assert_eq!(id(Key::Left, NONE), None);
    assert_eq!(id(Key::Left, CTRL), None);
    assert_eq!(id(Key::I, CTRL), None);
    assert_eq!(id(Key::F5, CTRL), None);
    // AltGr (Ctrl+Alt) types characters on many layouts: never a shortcut.
    for key in [
        Key::Digit(1),
        Key::Digit(9),
        Key::R,
        Key::I,
        Key::F5,
        Key::F12,
        Key::Left,
        Key::Right,
    ] {
        assert_eq!(id(key, ALT_GR), None, "{key:?}");
    }
}

#[test]
fn no_shortcut_uses_ctrl_and_alt_together() {
    let shortcuts = COMMANDS
        .iter()
        .flat_map(|(_, _, shortcuts)| shortcuts.iter().copied())
        .chain((1..=TAB_SHORTCUTS).map(tab_shortcut));
    for shortcut in shortcuts {
        let Modifiers { ctrl, alt, .. } = shortcut.modifiers;
        assert!(!(ctrl && alt), "{shortcut:?}");
    }
}

#[test]
fn every_menu_id_is_an_ipc_message() {
    for (id, _, shortcuts) in COMMANDS {
        assert!(parse_message(id).is_some(), "{id}");
        assert!(!shortcuts.is_empty(), "{id}");
    }
    for k in 1..=TAB_SHORTCUTS {
        let shortcut = tab_shortcut(k);
        let id = menu_id(shortcut.key.virtual_key(), shortcut.modifiers, 9).unwrap();
        assert!(parse_message(&id).is_some(), "{id}");
    }
}

#[test]
fn no_two_items_share_a_shortcut() {
    let all: Vec<Shortcut> = COMMANDS
        .iter()
        .flat_map(|(_, _, shortcuts)| shortcuts.iter().copied())
        .chain((1..=TAB_SHORTCUTS).map(tab_shortcut))
        .collect();
    for (i, shortcut) in all.iter().enumerate() {
        assert!(!all[i + 1..].contains(shortcut), "{shortcut:?}");
    }
}

#[test]
fn virtual_keys_are_the_windows_codes() {
    // VK_1, VK_9, 'R', 'I', VK_F5, VK_F12, VK_LEFT, VK_RIGHT.
    assert_eq!(Key::Digit(1).virtual_key(), 0x31);
    assert_eq!(Key::Digit(9).virtual_key(), 0x39);
    assert_eq!(Key::R.virtual_key(), u32::from(b'R'));
    assert_eq!(Key::I.virtual_key(), u32::from(b'I'));
    assert_eq!(Key::F5.virtual_key(), 0x74);
    assert_eq!(Key::F12.virtual_key(), 0x7b);
    assert_eq!(Key::Left.virtual_key(), 0x25);
    assert_eq!(Key::Right.virtual_key(), 0x27);
}

#[test]
fn menu_labels_escape_no_stray_ampersand() {
    // One `&` marks the mnemonic; a literal one would be `&&`.
    for (id, label, _) in COMMANDS {
        assert_eq!(label.matches('&').count(), 1, "{id}: {label}");
        assert!(!label.ends_with('&'), "{id}: {label}");
    }
}
