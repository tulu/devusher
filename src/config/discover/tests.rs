use std::cell::RefCell;
use std::path::MAIN_SEPARATOR_STR;

use super::*;

use Entry::{Dir, File, Other};

/// A fake filesystem: the listed paths and what they are; nothing else
/// exists (a broken symlink is the same as a missing path). It records every
/// path it is asked about.
///
/// Paths are written with `/` and always compared as `Path`s, component by
/// component: on Windows `discover` joins with `\`, and `/` and `\` are the
/// same separator there.
struct FakeFs {
    entries: Vec<(PathBuf, Entry)>,
    asked: RefCell<Vec<PathBuf>>,
}

impl FakeFs {
    fn new(entries: &[(&str, Entry)]) -> FakeFs {
        FakeFs {
            entries: entries
                .iter()
                .map(|(path, entry)| (PathBuf::from(path), *entry))
                .collect(),
            asked: RefCell::new(Vec::new()),
        }
    }

    fn entry(&self, path: &Path) -> Option<Entry> {
        self.asked.borrow_mut().push(path.to_path_buf());
        self.entries
            .iter()
            .find(|(known, _)| known == path)
            .map(|(_, entry)| *entry)
    }

    fn discover(&self, start: &str, home: Option<&str>) -> Discovery {
        discover(Path::new(start), home.map(Path::new), |path| {
            self.entry(path)
        })
    }

    /// Every path asked about, in order.
    fn asked(&self) -> Vec<PathBuf> {
        self.asked.borrow().clone()
    }

    fn was_asked(&self, path: &str) -> bool {
        self.asked.borrow().contains(&PathBuf::from(path))
    }
}

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

/// `path`, written with `/`, as `Path::display` shows it on this platform.
fn native(path: &str) -> String {
    path.replace('/', MAIN_SEPARATOR_STR)
}

fn found(path: &str) -> Discovery {
    Discovery::Found(PathBuf::from(path))
}

fn not_found(root: Option<&str>) -> Discovery {
    Discovery::NotFound {
        root: root.map(PathBuf::from),
    }
}

#[test]
fn found_in_the_starting_directory() {
    let fs = FakeFs::new(&[("/acme/app/devusher.json", File)]);
    assert_eq!(fs.discover("/acme/app", None), found("./devusher.json"));
    assert_eq!(fs.asked(), paths(&["/acme/app/devusher.json"]));
}

#[test]
fn found_one_and_three_levels_up() {
    let fs = FakeFs::new(&[("/acme/.git", Dir), ("/acme/devusher.json", File)]);
    assert_eq!(fs.discover("/acme/apps", None), found("../devusher.json"));
    assert_eq!(
        fs.discover("/acme/apps/web/src", None),
        found("../../../devusher.json")
    );
}

#[test]
fn found_paths_render_relative_to_the_starting_directory() {
    let fs = FakeFs::new(&[("/acme/.git", Dir), ("/acme/devusher.json", File)]);
    // `./devusher.json` is `DEFAULT_CONFIG_PATH` as written; the parents are
    // joined with the native separator.
    for (start, shown) in [
        ("/acme", "./devusher.json".to_string()),
        ("/acme/tools", native("../devusher.json")),
        ("/acme/tools/devusher", native("../../devusher.json")),
    ] {
        let Discovery::Found(path) = fs.discover(start, None) else {
            panic!("{start}: not found");
        };
        assert_eq!(path.display().to_string(), shown, "{start}");
    }
}

#[test]
fn stops_at_the_first_git_directory_or_file() {
    for git in [Dir, File] {
        let fs = FakeFs::new(&[
            ("/acme/.git", Dir),
            ("/acme/devusher.json", File),
            ("/acme/worktree/.git", git),
        ]);
        assert_eq!(
            fs.discover("/acme/worktree/apps/web", None),
            not_found(Some("/acme/worktree")),
            "{git:?}"
        );
        let asked = fs.asked();
        assert!(
            asked.iter().all(|path| path.starts_with("/acme/worktree")),
            "{git:?}: looked above the root: {asked:?}"
        );
        assert!(
            fs.was_asked("/acme/worktree/devusher.json"),
            "{git:?}: the root itself is checked: {asked:?}"
        );
    }
}

#[test]
fn the_repository_root_is_checked_too() {
    let fs = FakeFs::new(&[("/acme/.git", File), ("/acme/devusher.json", File)]);
    assert_eq!(
        fs.discover("/acme/apps/web", None),
        found("../../devusher.json")
    );
}

#[test]
fn a_config_above_the_repository_root_is_not_found() {
    let fs = FakeFs::new(&[("/work/devusher.json", File), ("/work/acme/.git", Dir)]);
    assert_eq!(
        fs.discover("/work/acme/apps", None),
        not_found(Some("/work/acme"))
    );
    assert!(fs.was_asked("/work/acme/devusher.json"));
    assert!(!fs.was_asked("/work/devusher.json"));
}

#[test]
fn starting_at_the_repository_root_checks_only_it() {
    let fs = FakeFs::new(&[("/work/devusher.json", File), ("/work/acme/.git", Dir)]);
    assert_eq!(fs.discover("/work/acme", None), not_found(None));
    assert_eq!(
        fs.asked(),
        paths(&["/work/acme/devusher.json", "/work/acme/.git"])
    );
}

#[test]
fn without_git_anywhere_only_the_starting_directory_is_checked() {
    let fs = FakeFs::new(&[("/acme/devusher.json", File), ("/devusher.json", File)]);
    assert_eq!(fs.discover("/acme/apps/web", None), not_found(None));
    let configs: Vec<PathBuf> = fs
        .asked()
        .into_iter()
        .filter(|path| path.ends_with("devusher.json"))
        .collect();
    assert_eq!(configs, paths(&["/acme/apps/web/devusher.json"]));
}

#[test]
fn a_directory_or_anything_but_a_regular_file_is_skipped() {
    for skipped in [Dir, Other] {
        let fs = FakeFs::new(&[
            ("/acme/.git", Dir),
            ("/acme/devusher.json", File),
            ("/acme/apps/devusher.json", skipped),
            ("/acme/apps/web/devusher.json", skipped),
        ]);
        assert_eq!(
            fs.discover("/acme/apps/web", None),
            found("../../devusher.json"),
            "{skipped:?}"
        );
    }
}

#[test]
fn a_broken_symlink_is_skipped() {
    // `disk_entry` reports a broken symlink as no entry (see
    // `disk_entry_follows_symlinks`), so the fake leaves it out.
    let fs = FakeFs::new(&[("/acme/.git", Dir), ("/acme/devusher.json", File)]);
    assert_eq!(fs.discover("/acme/apps", None), found("../devusher.json"));
    assert!(fs.was_asked("/acme/apps/devusher.json"));
}

#[test]
fn the_first_match_wins() {
    let fs = FakeFs::new(&[
        ("/acme/.git", Dir),
        ("/acme/devusher.json", File),
        ("/acme/apps/devusher.json", File),
    ]);
    assert_eq!(
        fs.discover("/acme/apps/web", None),
        found("../devusher.json")
    );
    assert_eq!(fs.discover("/acme/apps", None), found("./devusher.json"));
    assert!(fs.was_asked("/acme/apps/devusher.json"));
    assert!(!fs.was_asked("/acme/devusher.json"));
}

#[test]
fn the_home_directory_is_searched_only_as_the_repository_root() {
    let fs = FakeFs::new(&[("/.git", Dir), ("/home/acme/devusher.json", File)]);
    assert_eq!(
        fs.discover("/home/acme/project", Some("/home/acme")),
        not_found(None)
    );
    let asked = fs.asked();
    assert!(fs.was_asked("/home/acme/.git"), "{asked:?}");
    assert!(!fs.was_asked("/home/acme/devusher.json"), "{asked:?}");
    assert!(!fs.was_asked("/.git"), "{asked:?}");

    let fs = FakeFs::new(&[("/home/acme/.git", Dir), ("/home/acme/devusher.json", File)]);
    assert_eq!(
        fs.discover("/home/acme/project", Some("/home/acme")),
        found("../devusher.json")
    );
}

#[test]
fn starting_in_the_home_directory_checks_only_it() {
    let fs = FakeFs::new(&[("/.git", Dir), ("/devusher.json", File)]);
    assert_eq!(
        fs.discover("/home/acme", Some("/home/acme")),
        not_found(None)
    );
    // Without a home directory to stop at, the `.git` at `/` makes it the root.
    assert_eq!(
        fs.discover("/home/acme", None),
        found("../../devusher.json")
    );
}

#[cfg(unix)]
#[test]
fn disk_entry_follows_symlinks() {
    use std::os::unix::fs::symlink;

    let dir = std::env::temp_dir().join(format!("devusher-discover-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("folder")).unwrap();
    fs::write(dir.join("file.json"), "{}").unwrap();
    symlink(dir.join("file.json"), dir.join("to-file")).unwrap();
    symlink(dir.join("folder"), dir.join("to-folder")).unwrap();
    symlink(dir.join("missing.json"), dir.join("broken")).unwrap();

    assert_eq!(disk_entry(&dir.join("file.json")), Some(File));
    assert_eq!(disk_entry(&dir.join("folder")), Some(Dir));
    assert_eq!(disk_entry(&dir.join("to-file")), Some(File));
    assert_eq!(disk_entry(&dir.join("to-folder")), Some(Dir));
    assert_eq!(disk_entry(&dir.join("broken")), None);
    assert_eq!(disk_entry(&dir.join("missing.json")), None);
    fs::remove_dir_all(&dir).unwrap();
}
