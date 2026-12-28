# Changelog

All notable changes to this project are documented in this file. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) (before 1.0, a minor version can include
breaking changes).

## [Unreleased]

## [0.3.1] - 2026-12-28

### Fixed

- The `docker` check always reported the service as down on Windows. It now talks to Docker Desktop
  through named pipes (`DOCKER_HOST=npipe://...` or the default pipes).

## [0.3.0] - 2026-12-28

### Added

- Linux on x64 (glibc) is now supported, on X11 and Wayland, with the new npm package
  `@devusher/linux-x64`: a GTK window with WebKitGTK webviews. It needs WebKitGTK 2.38 or newer
  and glibc 2.34 or newer (the highest version the release build was measured to require). On
  Ubuntu and Debian, the runtime libraries are installed with apt. See "Known limitations on
  Linux" in the README.
- On Linux, a menu bar (File, View, Tabs) and the same shortcuts as on Windows: Ctrl+1..9,
  Ctrl+R or F5, Alt+Left, Alt+Right, Ctrl+Shift+I or F12.
- On Linux, the developer tools open docked at the bottom of the active tab.
- On Linux, the webviews keep their website data (cookies, cache, local storage) in
  `$XDG_DATA_HOME/devusher/WebKitGTK` (`~/.local/share/devusher/WebKitGTK` when `XDG_DATA_HOME` is
  not set).
- On Linux, the `docker` check talks to Docker over its unix socket, as on macOS.
- On Linux, devusher writes `devusher.desktop` and its icon in the user's XDG data folder
  (`applications/devusher.desktop` and `devusher/icon.png`), so the desktop can show the window
  icon. An existing `devusher.desktop` without devusher's marker comment is left untouched.
- On Linux, the sidebar hints, the reload button's tooltip and the "not loaded" page show the
  shortcuts of the platform (`Ctrl+1` and `Ctrl+R`).
- The `devusher` npm package now installs the Linux x64 binary.
- The Release workflow also builds `@devusher/linux-x64` on Ubuntu 22.04 and checks with `ldd`
  that none of its libraries is missing. `scripts/build-npm.sh` builds it on Linux.

### Changed

- The CI jobs are now named `<task>-<os>`, except `fmt`: `clippy` and `test` became
  `clippy-macos` and `test-macos`. `check-linux` was replaced by `clippy-linux` and `test-linux`
  (informational).
- The README and docs describe devusher on macOS, Windows and Linux.

## [0.2.0] - 2026-12-26

### Added

- Windows on x64 is now supported, with the new npm package `@devusher/win32-x64`: a native window
  with WebView2 webviews, a menu bar (File, View, Tabs) and keyboard shortcuts with Ctrl:
  Ctrl+1..9, Ctrl+R or F5, Alt+Left, Alt+Right, Ctrl+Shift+I or F12. The shortcuts work wherever
  the keyboard focus is, also in a tab whose service is down. See "Known limitations on Windows" in
  the README.
- Window and taskbar icon on Windows.
- On Windows, the webviews keep their data (cookies, cache, local storage) in
  `%LOCALAPPDATA%\devusher\WebView2`.
- The sidebar hints, the reload button's tooltip and the "not loaded" page show the shortcuts of
  the platform (`⌘1` and `Cmd+R` on macOS, `Ctrl+1` and `Ctrl+R` on Windows).
- On Windows on ARM64, the `devusher` npm package says that only x64 builds exist.
- CI runs `clippy-windows` and `test-windows` on Windows (informational).
- The Release workflow also builds `@devusher/win32-x64` on Windows, and checks that all four npm
  packages have the version of `Cargo.toml`. `scripts/build-npm.sh` builds it on Windows, in Git
  Bash.

### Changed

- The platform packages are now published under the `@devusher` scope: `@devusher/darwin-arm64`,
  `@devusher/darwin-x64` and `@devusher/win32-x64`.
- The README and docs describe devusher on macOS and Windows, with the shortcuts of both.
- Text files are checked out with LF line endings on every platform (`.gitattributes`).
- The `fmt` CI job runs on Linux; `clippy` and `test` still run on macOS.

### Fixed

- File paths in messages are no longer shown with doubled backslashes on Windows.
- The `http` check shares its connect time across the addresses of a host. On Windows `localhost`
  can resolve first to `[::1]`, which takes about 2 s to refuse a connection, and that used to
  leave no time for `127.0.0.1`.
- The demo servers in `examples/` no longer print a traceback when a client disconnects
  mid-response, which happened on Windows.

## [0.1.3] - 2026-12-21

### Changed

- The npm page of `devusher` now shows the full README. It is generated from the repository
  README, with its links and images pointing at GitHub.

## [0.1.2] - 2026-12-21

### Added

- macOS on Intel (x86_64) is now supported, with the new npm package `devusher-darwin-x64`.

### Changed

- The npm packages are now built by the Release GitHub Actions workflow.

## [0.1.1] - 2026-12-21

### Changed

- The hint printed by `devusher init` now uses `pnpm devusher` or `npx devusher` so the suggested
  commands work with a local install.
- The README and docs now show installing from npm (`pnpm add -D devusher`) and running it as
  `pnpm devusher` or `npx devusher`, with a note that devusher currently runs on macOS on Apple
  Silicon only.

## [0.1.0] - 2026-12-21

### Added

- Native window with a sidebar of services, one tab per service and a status dot (macOS).
- Toolbar with back, forward, reload and a read-only address bar.
- "Not loaded" page for tabs whose service stops answering; the tab loads by itself when it answers
  again.
- Keyboard shortcuts: Cmd+1..9, Cmd+R, Cmd+[, Cmd+], Cmd+Alt+I.
- Web Inspector docked inside the active tab.
- `--list` and `--check` (with `--json`) run without a window.
- `--config`, `--config=<path>`, `--help` and `--version`.
- `check: "http"`: a service is up when `GET` on its URL (or `path`) answers below 500 within
  `timeout_ms`. The dot turns red when the endpoint answers 500 or higher, but the tab still loads
  its page; the "not loaded" page appears only when nothing answers. `https://` URLs fall back to a
  `tcp` check with a warning.
- `check: "docker"`: a service is up when its Docker `container` is running (and healthy, if it has
  a healthcheck). Restarting and paused containers count as down. The Docker socket is found through
  `DOCKER_HOST` (`unix://`), `~/.docker/run/docker.sock` or `/var/run/docker.sock`.
- `--list` and `--check` show and report the new check kinds; in `--check --json`, `target` is
  `host:port`, `http://host:port/path` or `docker:<container>`.
- Sidebar groups: services with the same `group` are listed under a collapsible header; services
  without a group go under "Ungrouped". `Cmd+1..9` follow the sidebar order. `--list` shows the
  group (a `group` field in `--list --json`).
- The sidebar scrolls when the list is taller than the window.
- `--verbose` / `-v` logs health transitions and ignored messages to stderr.
- App icon.
- CI on GitHub Actions.
- A UTF-8 byte order mark at the start of the config file is accepted.
- `devusher init` generates a `devusher.json` from the workspace packages (`pnpm-workspace.yaml`
  or `workspaces` in package.json) whose `dev` script sets an explicit port; `--force` overwrites
  an existing file.
- `devusher init` reads a port written as a variable default in the dev script (`${VAR:-N}` or
  `${VAR-N}`) and accepts `*` in any path segment of a workspace pattern (`plugins/*/*`).
- Guide to launch devusher next to your dev command (two terminals, Turborepo, other tools),
  `docs/launching.md`.
- devusher looks for devusher.json in parent directories up to the repository root when no path is
  given.

### Changed

- Clearer config errors: each one names the file, the service (`service #2 "Web"`) and the field,
  says what is expected, and shows config text escaped (no raw control characters). JSON syntax
  errors keep their line and column; config warnings name the file too.
- A JSON array is no longer accepted in place of an object, for the whole config or for a service.
- Control characters (including bidi controls) in `name` and `group` are rejected.

[Unreleased]: https://github.com/tulu/devusher/compare/v0.3.1...HEAD
[0.3.1]: https://github.com/tulu/devusher/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/tulu/devusher/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/tulu/devusher/compare/v0.1.3...v0.2.0
[0.1.3]: https://github.com/tulu/devusher/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/tulu/devusher/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/tulu/devusher/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/tulu/devusher/releases/tag/v0.1.0
