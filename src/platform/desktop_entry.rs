//! The desktop entry that lets a Linux desktop show devusher's icon in its
//! dock and window switcher: the desktop matches the window to the entry
//! (`StartupWMClass`, or the file name for the Wayland app id) and takes the
//! icon from it, not from the window.
//!
//! Pure, so it is unit tested on every platform.

use std::path::Path;

/// The comment right after the group header that marks an entry devusher
/// wrote, and may rewrite: without it, the entry is the user's.
pub const MARKER: &str =
    "# Written by devusher. Delete this line if you edit the file and want to keep your edits.";

const HEADER: &str = "[Desktop Entry]";

/// The text of `devusher.desktop` for the executable at `exe`, showing the
/// PNG at `icon`. Both paths must be UTF-8 without control characters (a
/// desktop entry is UTF-8 text, one key per line), and `exe` may not contain
/// `=`, which the Desktop Entry specification forbids in the program of
/// `Exec`.
pub fn desktop_entry(exe: &Path, icon: &Path) -> Result<String, String> {
    let exe = entry_value(exe)?;
    if exe.contains('=') {
        return Err(format!("the executable path {exe:?} contains '='"));
    }
    let icon = entry_value(icon)?;
    Ok(format!(
        "{HEADER}\n{MARKER}\nType=Application\nName=devusher\nExec={}\nIcon={}\n\
         StartupWMClass=devusher\nNoDisplay=true\n",
        exec_argument(exe),
        icon.replace('\\', "\\\\"),
    ))
}

fn entry_value(path: &Path) -> Result<&str, String> {
    let value = path
        .to_str()
        .ok_or_else(|| format!("the path {path:?} is not UTF-8"))?;
    if value.chars().any(char::is_control) {
        return Err(format!("the path {value:?} contains a control character"));
    }
    Ok(value)
}

/// `value` as one quoted `Exec` argument: inside double quotes, `"`, `` ` ``,
/// `$` and `\` take a backslash, then the string escape doubles every
/// backslash (so a literal `\` is written `\\\\`), and `%`, which starts a
/// field code, is written `%%`.
fn exec_argument(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether `text` is an entry devusher wrote: its `[Desktop Entry]` header is
/// followed by [`MARKER`].
pub fn is_devusher_entry(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_end);
    lines.any(|line| line == HEADER) && lines.next() == Some(MARKER)
}

/// Whether to write `wanted` over the entry whose current text is `existing`
/// (`None`: there is none). An entry without the marker was installed by the
/// user or by a package and is never touched; devusher's own is rewritten
/// only when it differs (the executable moved, for example).
pub fn needs_writing(existing: Option<&str>, wanted: &str) -> bool {
    existing.is_none_or(|text| is_devusher_entry(text) && text != wanted)
}

#[cfg(test)]
mod tests;
