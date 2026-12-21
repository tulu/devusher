//! Finding `devusher.json` when no path is given: the current directory,
//! then its parents up to the repository root.
//!
//! The walk only asks `entry` what a path is, so it is unit tested without
//! real directories; `discover_on_disk` gives it the real filesystem.

use std::fs;
use std::path::{Path, PathBuf};

use super::DEFAULT_CONFIG_PATH;

/// The file looked for in each directory.
pub const CONFIG_FILE_NAME: &str = "devusher.json";

/// What a path is, following symlinks. A broken symlink is no entry at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    File,
    Dir,
    /// Anything else: a socket, a FIFO, a device.
    Other,
}

/// The result of [`discover`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Discovery {
    /// The config to load, relative to the starting directory:
    /// `./devusher.json`, `../devusher.json`, `../../devusher.json`, ...
    Found(PathBuf),
    /// No config. `root` is the repository root when the search went above
    /// the starting directory, `None` when only the starting directory was
    /// checked.
    NotFound { root: Option<PathBuf> },
}

/// Looks for `devusher.json` in `start` (an absolute directory), then in each
/// parent up to the repository root: the nearest directory, `start` included,
/// that has a `.git` directory or file. Without one, only `start` is checked.
/// The search for the root stops at `home`: above it a `.git` does not count,
/// so the home directory is only searched when it is the root. Only regular
/// files count; the first one found wins.
pub fn discover(
    start: &Path,
    home: Option<&Path>,
    entry: impl Fn(&Path) -> Option<Entry>,
) -> Discovery {
    let has_config = |dir: &Path| entry(&dir.join(CONFIG_FILE_NAME)) == Some(Entry::File);
    if has_config(start) {
        return Discovery::Found(PathBuf::from(DEFAULT_CONFIG_PATH));
    }
    let root = match repository_root(start, home, &entry) {
        Some(root) if root != start => root,
        _ => return Discovery::NotFound { root: None },
    };
    let mut shown = PathBuf::new();
    for dir in start.ancestors().skip(1) {
        shown.push("..");
        if has_config(dir) {
            return Discovery::Found(shown.join(CONFIG_FILE_NAME));
        }
        if dir == root {
            break;
        }
    }
    Discovery::NotFound {
        root: Some(root.to_path_buf()),
    }
}

/// The nearest directory from `start` up that has a `.git` directory or file,
/// not looking above `home`.
fn repository_root<'a>(
    start: &'a Path,
    home: Option<&Path>,
    entry: &impl Fn(&Path) -> Option<Entry>,
) -> Option<&'a Path> {
    for dir in start.ancestors() {
        if matches!(entry(&dir.join(".git")), Some(Entry::File | Entry::Dir)) {
            return Some(dir);
        }
        if Some(dir) == home {
            return None;
        }
    }
    None
}

/// [`discover`] on the real filesystem, from `start` (the current directory).
pub fn discover_on_disk(start: &Path) -> Discovery {
    discover(start, std::env::home_dir().as_deref(), disk_entry)
}

fn disk_entry(path: &Path) -> Option<Entry> {
    let metadata = fs::metadata(path).ok()?;
    Some(if metadata.is_file() {
        Entry::File
    } else if metadata.is_dir() {
        Entry::Dir
    } else {
        Entry::Other
    })
}

#[cfg(test)]
mod tests;
