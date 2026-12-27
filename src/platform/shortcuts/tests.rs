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

fn gtk_id(key: Key, modifiers: Modifiers) -> Option<String> {
    gtk_menu_id([key.gdk_keyval()], modifiers, 9)
}

const ALL_KEYS: [Key; 8] = [
    Key::Digit(1),
    Key::Digit(9),
    Key::R,
    Key::I,
    Key::F5,
    Key::F12,
    Key::Left,
    Key::Right,
];

#[test]
fn gtk_and_windows_keys_give_the_same_ids() {
    let modifiers = [NONE, CTRL, ALT, CTRL_SHIFT, ALT_GR];
    for key in ALL_KEYS {
        for held in modifiers {
            assert_eq!(gtk_id(key, held), id(key, held), "{key:?} {held:?}");
        }
    }
}

#[test]
fn gdk_keyvals_are_the_gdk_codes() {
    // GDK_KEY_1, GDK_KEY_9, GDK_KEY_r, GDK_KEY_i, GDK_KEY_F5, GDK_KEY_F12,
    // GDK_KEY_Left, GDK_KEY_Right.
    assert_eq!(Key::Digit(1).gdk_keyval(), 0x31);
    assert_eq!(Key::Digit(9).gdk_keyval(), 0x39);
    assert_eq!(Key::R.gdk_keyval(), u32::from(b'r'));
    assert_eq!(Key::I.gdk_keyval(), u32::from(b'i'));
    assert_eq!(Key::F5.gdk_keyval(), 0xffc2);
    assert_eq!(Key::F12.gdk_keyval(), 0xffc9);
    assert_eq!(Key::Left.gdk_keyval(), 0xff51);
    assert_eq!(Key::Right.gdk_keyval(), 0xff53);
    for key in ALL_KEYS {
        assert_eq!(Key::from_gdk_keyval(key.gdk_keyval()), Some(key), "{key:?}");
    }
}

#[test]
fn either_case_of_a_letter_is_the_key() {
    // Ctrl+Shift+I and Caps Lock report the upper-case letter.
    assert_eq!(Key::from_gdk_keyval(u32::from(b'R')), Some(Key::R));
    assert_eq!(Key::from_gdk_keyval(u32::from(b'I')), Some(Key::I));
    assert_eq!(
        gtk_menu_id([u32::from(b'I')], CTRL_SHIFT, 9).as_deref(),
        Some("devtools")
    );
    assert_eq!(
        gtk_menu_id([u32::from(b'R')], CTRL, 9).as_deref(),
        Some("reload")
    );
}

#[test]
fn keypad_arrows_are_the_arrows() {
    // GDK_KEY_KP_Left, GDK_KEY_KP_Right.
    assert_eq!(gtk_menu_id([0xff96], ALT, 9).as_deref(), Some("back"));
    assert_eq!(gtk_menu_id([0xff98], ALT, 9).as_deref(), Some("forward"));
}

#[test]
fn other_keyvals_are_no_key() {
    // GDK_KEY_0 is a digit but no tab; `&`, `!`, `a`, GDK_KEY_KP_1, GDK_KEY_F1.
    assert_eq!(gtk_menu_id([0x30], CTRL, 9), None);
    for keyval in [0x26, 0x21, u32::from(b'a'), 0xffb1, 0xffbe] {
        assert_eq!(Key::from_gdk_keyval(keyval), None, "{keyval:#x}");
        assert_eq!(gtk_menu_id([keyval], CTRL, 9), None, "{keyval:#x}");
    }
}

#[test]
fn another_keyval_of_the_same_key_is_used_when_the_first_is_no_shortcut() {
    // French layout: the key of `1` types `&` without Shift.
    assert_eq!(
        gtk_menu_id([0x26, 0x26, 0x31], CTRL, 9).as_deref(),
        Some("tab:1")
    );
    // Russian layout with a Latin group: the key of `R` types `к`.
    assert_eq!(
        gtk_menu_id([0x6cb, 0x6cb, u32::from(b'r')], CTRL, 9).as_deref(),
        Some("reload")
    );
    // The first keyval that is a shortcut wins.
    assert_eq!(
        gtk_menu_id([u32::from(b'r'), 0x31], CTRL, 9).as_deref(),
        Some("reload")
    );
    assert_eq!(gtk_menu_id([], CTRL, 9), None);
}

#[test]
fn gtk_digits_past_the_last_tab_are_no_shortcut() {
    assert_eq!(gtk_menu_id([0x33], CTRL, 3).as_deref(), Some("tab:3"));
    assert_eq!(gtk_menu_id([0x34], CTRL, 3), None);
    assert_eq!(gtk_menu_id([0x31], CTRL, 0), None);
}

#[test]
fn gtk_mnemonics_follow_the_windows_labels() {
    assert_eq!(gtk_mnemonic("&Reload"), "_Reload");
    assert_eq!(gtk_mnemonic("&Developer Tools"), "_Developer Tools");
    assert_eq!(gtk_mnemonic("A&&B"), "A&B");
    assert_eq!(gtk_mnemonic("snake_case"), "snake__case");
    assert_eq!(gtk_mnemonic("&_x"), "___x");
    assert_eq!(gtk_mnemonic("trailing&"), "trailing&");
    assert_eq!(gtk_mnemonic(""), "");
    for (id, label, _) in COMMANDS {
        let gtk = gtk_mnemonic(label);
        assert_eq!(gtk.matches('_').count(), 1, "{id}: {gtk}");
        assert!(!gtk.contains('&'), "{id}: {gtk}");
    }
}

#[test]
fn menu_labels_escape_no_stray_ampersand() {
    // One `&` marks the mnemonic; a literal one would be `&&`.
    for (id, label, _) in COMMANDS {
        assert_eq!(label.matches('&').count(), 1, "{id}: {label}");
        assert!(!label.ends_with('&'), "{id}: {label}");
    }
}
