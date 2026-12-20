//! Untrusted text (config values, the config path, messages sent by web
//! pages) shown on one terminal line.
//!
//! Pure, so it is unit tested.

/// Most characters of untrusted text that a message shows, counted after
/// escaping. Longer text is cut and ends with `...`.
pub const MAX_SHOWN_CHARS: usize = 80;

/// Makes untrusted text safe for a single line: quotes, backslashes, control
/// characters (newlines, escape sequences) and other invisible characters
/// (bidi overrides) are escaped like Rust's `{:?}`, then the result is cut to
/// `MAX_SHOWN_CHARS` without splitting an escape and marked with `...`.
pub fn sanitize(text: &str) -> String {
    escape(text, Some(MAX_SHOWN_CHARS))
}

/// Like [`sanitize`], for the config path: the same escaping, but never cut,
/// because the whole path says which file has the problem.
pub fn sanitize_path(path: &str) -> String {
    escape(path, None)
}

fn escape(text: &str, limit: Option<usize>) -> String {
    let mut out = String::new();
    let mut chars = 0;
    for c in text.chars() {
        let escaped: String = match c {
            '\'' => "'".to_string(),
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
