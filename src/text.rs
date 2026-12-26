//! Untrusted text (config values, the config path, messages sent by web
//! pages) shown on one terminal line.
//!
//! Pure, so it is unit tested.

use std::path::MAIN_SEPARATOR;

/// Most characters of untrusted text that a message shows, counted after
/// escaping. Longer text is cut and ends with `...`.
pub const MAX_SHOWN_CHARS: usize = 80;

/// Makes untrusted text safe for a single line: quotes, backslashes, control
/// characters (newlines, escape sequences) and other invisible characters
/// (bidi overrides) are escaped like Rust's `{:?}`, then the result is cut to
/// `MAX_SHOWN_CHARS` without splitting an escape and marked with `...`.
pub fn sanitize(text: &str) -> String {
    escape(text, Some(MAX_SHOWN_CHARS), false)
}

/// Like [`sanitize`], for a file path: the same escaping, but never cut,
/// because the whole path says which file has the problem, and a backslash is
/// escaped only where it can be part of a file name. Where it is the path
/// separator (Windows) it cannot, so it stays as is. There a separator
/// followed by an escape (`\u{202e}`) reads like a separator followed by a
/// name starting with `u{`; control characters are escaped either way.
pub fn sanitize_path(path: &str) -> String {
    escape_path(path, MAIN_SEPARATOR)
}

/// [`sanitize_path`] for a platform whose path separator is `separator`.
fn escape_path(path: &str, separator: char) -> String {
    escape(path, None, separator == '\\')
}

fn escape(text: &str, limit: Option<usize>, raw_backslash: bool) -> String {
    let mut out = String::new();
    let mut chars = 0;
    for c in text.chars() {
        let escaped: String = match c {
            '\'' => "'".to_string(),
            '\\' if raw_backslash => "\\".to_string(),
            c => c.escape_debug().collect(),
        };
        let len = escaped.chars().count();
        if limit.is_some_and(|limit| chars + len > limit) {
            out.push_str("...");
            break;
        }
        out.push_str(&escaped);
        chars += len;
    }
    out
}

/// Whether `text` has a character that changes how a terminal shows the rest
/// of the line: `char::is_control`, or a bidi embedding, override or isolate
/// (U+202A..U+202E, U+2066..U+2069).
pub fn has_control_characters(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

#[cfg(test)]
mod tests;
