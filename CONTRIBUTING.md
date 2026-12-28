# Contributing

## Requirements

- Stable Rust, installed with [rustup](https://rustup.rs) (`rust-toolchain.toml` selects it). On
  Windows, rustup's default MSVC toolchain, which needs the Visual Studio C++ Build Tools.
- Python 3 for the demo servers (standard library only).
- macOS, Windows or Linux. On Linux, the WebKitGTK and GTK development packages (see "On Linux").

## Build and test

```sh
cargo run -- examples/devusher.json
cargo run -- --check examples/devusher.json   # headless, no window
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### On Windows

The same commands work natively on Windows, in PowerShell, `cmd` or Git Bash: `cargo build`,
`cargo run`, `cargo test` and `cargo clippy` need nothing else. Start the demo servers with
`python examples/demo-servers.py` (or `py`). The tests that need a unix socket (the `docker` check
against a fake daemon) are `#[cfg(unix)]` and do not run there, and the shim tests that need
`/bin/sh` or POSIX signals are skipped. `.gitattributes` keeps every text file LF, so a checkout
with `core.autocrlf=true` works too.

devusher has been run on Windows 11 x64 and, built from source, on Windows 11 ARM64 in a virtual
machine; CI runs on GitHub's `windows-latest` runner. See the
[known limitations on Windows](README.md#known-limitations-on-windows).

### On Linux

Install the system packages first. On Ubuntu 22.04 and 24.04 (on 22.04 with `jammy-updates`, as
devusher needs WebKitGTK 2.38 or later):

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
  libsoup-3.0-dev libgtk-3-dev
```

Then `cargo build`, `cargo clippy --all-targets -- -D warnings` and `cargo test` work as on macOS.
The CI jobs `clippy-linux` and `test-linux` run the same commands and are informational for now.
The repository owner tried devusher by hand on Zorin OS 18.2 (based on Ubuntu 24.04, x86_64), in a
Wayland (GNOME) session and in an Xorg (X11) session. See the
[known limitations on Linux](README.md#known-limitations-on-linux).

## Continuous integration

Every pull request (and every push to `main`) runs GitHub Actions (`.github/workflows/ci.yml`):

Every job is named `<task>-<os>`, except `fmt`, which does not depend on the OS.

- Required: `fmt` (`cargo fmt --check`, on Linux), and on macOS `clippy-macos`
  (`cargo clippy --all-targets -- -D warnings`) and `test-macos` (`cargo test`).
- On Windows, required: `clippy-windows` and `test-windows` run the same clippy and `cargo test`
  commands on `windows-latest`.
- On Linux, informational: `clippy-linux` and `test-linux` run the same clippy and `cargo test`
  commands on `ubuntu-latest`, after installing the WebKitGTK and GTK packages.

Running the three commands from "Build and test" locally before pushing avoids red PRs. A change
under `src/platform/` should also pass `clippy-windows`, `test-windows`, `clippy-linux` and
`test-linux`.

`.github/workflows/release.yml` builds the npm tarballs on macOS, Windows and Linux (see
"Releasing"). It runs on `v*` tags, by hand (`workflow_dispatch`), and on pull requests that
change it, `.gitattributes`, `scripts/build-npm.sh`, `scripts/npm-readme.js`, `README.md` or
`npm/`. It never publishes.

## Building the npm package locally

`npm/` holds five packages: `devusher`, a small Node shim (`bin/devusher.js`, no dependencies, no
install scripts) that finds and runs the binary, and the scoped platform packages
`@devusher/darwin-arm64` (macOS on Apple Silicon, in `npm/devusher-darwin-arm64`),
`@devusher/darwin-x64` (macOS on Intel, in `npm/devusher-darwin-x64`), `@devusher/linux-x64`
(Linux on x64 with glibc, in `npm/devusher-linux-x64`) and `@devusher/win32-x64`
(Windows on x64, in `npm/devusher-win32-x64`), which contain the binary (`bin/devusher`, or
`bin/devusher.exe` on Windows) and are optional dependencies of `devusher`. Publishing is manual,
see "Releasing" below.

```sh
(cd npm/devusher && npm test)                  # shim and README script tests, with node --test
scripts/build-npm.sh                           # for this machine; never publishes
scripts/build-npm.sh x86_64-apple-darwin       # or pick the target: aarch64-apple-darwin, x86_64-apple-darwin
scripts/build-npm.sh x86_64-unknown-linux-gnu  # Linux
scripts/build-npm.sh x86_64-pc-windows-msvc    # Windows, in Git Bash
```

The macOS targets build on macOS only (the script runs `codesign`), `x86_64-unknown-linux-gnu`
on Linux only (with the system packages from "On Linux"), and `x86_64-pc-windows-msvc`
on Windows only, in Git Bash (it needs `node` and `npm` on the `PATH`). For a target other than
this Mac's, add it once with `rustup target add <target>`. The script checks that the
`package.json` files of `devusher` and of the target's platform package (and the optional
dependency) have the version of `Cargo.toml`, that the platform package has its scoped name and
`publishConfig.access` `public`, generates the `devusher` README (see below), runs
`cargo build --release --locked --target <target>`, copies the binary and `LICENSE` into `npm/`,
and writes two tarballs, ignored by git (npm names the tarball of a scoped package without the
`@` and with `-` for `/`):

- `dist/npm/devusher-<version>.tgz`
- `dist/npm/devusher-darwin-arm64-<version>.tgz`, `dist/npm/devusher-darwin-x64-<version>.tgz`,
  `dist/npm/devusher-linux-x64-<version>.tgz` or `dist/npm/devusher-win32-x64-<version>.tgz`, for
  `@devusher/darwin-arm64`, `@devusher/darwin-x64`, `@devusher/linux-x64` or `@devusher/win32-x64`

On macOS it prints their paths, sizes, the `file` and `codesign -dv` output of the packed binary,
and runs its `--version` (through Rosetta with `arch -x86_64` for the Intel binary on Apple
Silicon). The arm64 binary must carry the linker's ad-hoc signature; the x86_64 one is unsigned,
which Intel Macs and Rosetta accept. On Windows there is no signing step: it prints the paths and
sizes, checks that the packed `devusher.exe --version` prints the `Cargo.toml` version and that
`--check` of a config with one unchecked service exits with 0. On Linux it runs the same checks,
prints the `file` and `ldd` output of the packed binary, and fails if `ldd` lists a library as
`not found`. To try them in a monorepo, install both tarballs in one command, with absolute paths:

```sh
pnpm add -D -w /abs/path/dist/npm/devusher-0.3.0.tgz /abs/path/dist/npm/devusher-darwin-arm64-0.3.0.tgz
# or, with npm workspaces
npm install -D /abs/path/dist/npm/devusher-0.3.0.tgz /abs/path/dist/npm/devusher-darwin-arm64-0.3.0.tgz
pnpm devusher --version     # or: npx --no-install devusher --version
```

On Windows, install `devusher-win32-x64-0.3.0.tgz` instead of the darwin one, with its absolute
Windows path (`C:\...\dist\npm\...`). On Linux, install `devusher-linux-x64-0.3.0.tgz`.

The platform tarball is needed: pnpm and npm look up the optional dependency on the registry, get
a 404 and skip it without a warning. With only `devusher` installed, the shim prints
`devusher: @devusher/darwin-arm64 is not installed ...` (or `@devusher/win32-x64` on Windows,
`@devusher/linux-x64` on Linux) and exits with 1. On Windows on ARM64 it says that only x64 builds
exist. To run another binary through the shim during development, set `DEVUSHER_BINARY` to its
absolute path.

The README shown on npm is the root `README.md`. `npm/devusher/README.md` is generated (and ignored
by git, like the `LICENSE` copies): `node scripts/npm-readme.js <commit sha>` copies the root
README and rewrites every relative link to `https://github.com/tulu/devusher/blob/<sha>/...` (or
`/tree/` for a directory) and every relative image to
`https://raw.githubusercontent.com/tulu/devusher/<sha>/...`, leaving code, anchors and absolute
URLs alone. GitHub alert markers such as `> [!NOTE]`, which npmjs.com does not render, become
bold labels (`> **Note**`). It fails if a relative target does not exist in the repository, so a broken link stops
the build. `scripts/build-npm.sh` passes the current commit (`git rev-parse HEAD`) and warns if
`README.md` has uncommitted changes: the links point at the commit, not at the working tree. They
only resolve once that commit is pushed to GitHub, so a tarball built from an unpushed commit has
broken links and images on npm.

## Releasing

The Release workflow (`.github/workflows/release.yml`) builds the tarballs; publishing is still
manual, done by the owner with `npm publish`:

- [ ] `main` is green, and `CHANGELOG.md`, `Cargo.toml` and the five `package.json` files
  (including the optional dependencies) agree on the version.
- [ ] Tag the merge commit and push the tag: `git tag v0.3.0 <merge commit>`,
  `git push origin v0.3.0`. The push runs the Release workflow, which fails if the tag is not
  `v` followed by the `Cargo.toml` version. To build without a tag, run it by hand:
  `gh workflow run release.yml --ref main`.
- [ ] When the run is green, download its five artifacts (`devusher-darwin-arm64`,
  `devusher-darwin-x64`, `devusher-linux-x64`, `devusher-win32-x64`, `devusher`, named like the
  tarballs; kept 14 days).
  Each one is a directory holding one tarball:

  ```sh
  gh run list --workflow release.yml --branch v0.3.0   # the run of the tag
  gh run download <run-id> --dir dist/release
  shasum -a 256 dist/release/*/*.tgz                   # compare with the run summary
  ```

  The run's page on GitHub (Actions tab, "Artifacts") offers the same files as zip downloads.
- [ ] Fallback without the workflow: on macOS, `scripts/build-npm.sh aarch64-apple-darwin` and
  `scripts/build-npm.sh x86_64-apple-darwin`, on Linux,
  `scripts/build-npm.sh x86_64-unknown-linux-gnu`, and on Windows, in Git Bash,
  `scripts/build-npm.sh x86_64-pc-windows-msvc` (see "Building the npm package locally") write the
  same tarballs to `dist/npm/`; check their names, sizes and the `codesign -dv` output (macOS).
  Build from `main` after the merge, with a clean `README.md`, at a commit that is pushed.
- [ ] The `devusher` tarball's README is the root README with its relative links pointing at the
  commit it was built from (`$GITHUB_SHA` in the workflow). Publish only tarballs built from a
  pushed commit (the tag's merge commit on `main`), or the links and images on npm will not
  resolve. To check, `tar -xzOf <devusher tgz> package/README.md | head -40`.
- [ ] The account is ready (`npm whoami` works) and is a member of the npm organization
  `devusher`, which must exist: it owns the `@devusher` scope of the platform packages. A scoped
  package is private by default; the platform packages are public through
  `"publishConfig": {"access": "public"}` in their `package.json`, so `npm publish` needs no
  `--access public`. Before its first release, `npm view @devusher/linux-x64` returns 404.
- [ ] Publish the four platform packages first (`@devusher/darwin-arm64`, `@devusher/darwin-x64`,
  `@devusher/linux-x64`, `@devusher/win32-x64`), then `devusher`, so the optional dependencies
  exist when `devusher` is installed (use `dist/npm/` paths for a local build):

  ```sh
  npm publish dist/release/devusher-darwin-arm64/devusher-darwin-arm64-0.3.0.tgz
  npm publish dist/release/devusher-darwin-x64/devusher-darwin-x64-0.3.0.tgz
  npm publish dist/release/devusher-linux-x64/devusher-linux-x64-0.3.0.tgz
  npm publish dist/release/devusher-win32-x64/devusher-win32-x64-0.3.0.tgz
  npm publish dist/release/devusher/devusher-0.3.0.tgz
  ```

  npm asks for the 2FA code. A published version cannot be changed or reused, only deprecated.
- [ ] In a scratch project, `pnpm add -D devusher` and `pnpm devusher --version`, on macOS, on
  Windows and on Linux.
- [ ] A GitHub release for the tag, with the CHANGELOG section.
- [x] In a separate PR, update the README: replace the "early development, not published yet"
  note and the "npm packaging is planned" line with the real install commands.

## Code layout

- `src/platform/` is the only place in production code with `#[cfg(target_os = ...)]` or
  `#[cfg(unix)]`; `macos.rs`, `windows.rs`, `linux.rs` and `generic.rs` (any other OS) export the
  same items (the contract is documented in `platform/mod.rs`), including `connect_unix` for the
  Docker socket (`socket.rs` on macOS and Linux), which is unsupported on Windows. `shortcuts.rs`,
  `icon.rs` and `profile.rs` are the pure parts of `windows.rs` and `linux.rs` (the shortcuts both
  share, the icon sizes, the WebView2 and WebKitGTK data folders and where the Linux desktop entry
  goes), and `desktop_entry.rs` builds that entry's text for `linux.rs`; all are unit tested on
  every platform.
- `layout.rs` is pure geometry, `app.rs` holds the window, tabs and health handling, `config.rs`,
  `groups.rs`, `health.rs`, `http.rs` and `ipc.rs` are GUI-free. `groups.rs` turns `group` into
  the sidebar's sections; only the display order (and with it `Cmd+1..9`) comes from there,
  everything else uses config indices. `http.rs` is the tiny HTTP/1.1 client used by
  the `http` and `docker` checks (no TLS, no redirects, no dependencies).
- `config.rs` validates the config field by field on the tree from `config/json.rs`, which keeps
  duplicate keys so they can be rejected; every config error names the file, the service and the
  field. `text.rs` holds `sanitize`, the one escaper for untrusted text in messages (config values,
  the config path, IPC messages).
- `cli.rs` parses the command line and `report.rs` formats the `--list` / `--check` output; both
  are pure. `init.rs` is `devusher init`: detection works on a read-only `Tree` (the directory on
  disk, or an in-memory one in its tests) and the summary escapes everything it shows. `log.rs` builds the `--verbose` lines (pure, so the exact lines are unit tested) and
  holds `Logger`, a copyable flag that writes them to stderr; there is no global logging state. `main.rs` handles `--help`, `--version`, `--list` and `--check` before any tao or wry
  call and before any `platform::*` call other than `connect_unix`, so these modes never open a
  window.
- Unit tests live in `tests.rs` submodules (`src/config/tests.rs`, `src/groups/tests.rs`, `src/ipc/tests.rs`,
  `src/health/tests.rs`, `src/http/tests.rs`, `src/cli/tests.rs`, `src/report/tests.rs`,
  `src/log/tests.rs`, `src/text/tests.rs`, `src/init/tests.rs`) next to
  the code they test. `src/http/tests.rs` feeds raw response bytes to the client through an
  in-memory stream.
- `tests/cli.rs` runs the real binary in its headless modes (`--help`, `--version`, `--list`,
  `--check`, `init` in temporary directories, config and usage errors). They need no display, open no window and only connect to
  local listeners the tests start, so they run anywhere `cargo test` runs, CI included. Keep it
  that way: a new integration test must not start the window.
- The `http` check tests start a fake HTTP server on a `TcpListener` (200, 404, 500, a request
  that never gets an answer, and a log of the request lines to check `path`). The `docker` check
  tests start a fake Docker daemon on a unix socket in a temporary directory and pass it to the
  binary with `DOCKER_HOST=unix://...`; they never talk to a real Docker, and are `#[cfg(unix)]`.
- IPC messages are a strict grammar (`src/ipc.rs`) and tabs may only send `nav`.
- The toolbar URL depends on `keys.js` sending `nav`: a tab only counts as loaded, and its address
  is only read, after that script reports an http(s) page.
- Shortcuts are handled natively, not by injected scripts: on macOS every shortcut belongs to the
  native menu; on Windows `windows.rs` matches key presses from WebView2 (`AcceleratorKeyPressed`)
  and from devusher's own windows against `shortcuts.rs`, and the menu only labels them; on Linux
  `linux.rs` does the same with the window's GTK key presses.
- In debug builds, right-click > Inspect Element also works on the sidebar and the toolbar (cramped:
  their containers are 240 px wide and 40 px high); release builds only allow inspecting tabs.

## Manual test checklist (macOS)

Run the demo (see [examples/README.md](examples/README.md)) and check:

- [ ] `cargo run` opens the window with sidebar and the first tab side by side
- [ ] switching tabs keeps each page's state (scroll position, text typed in a form)
- [ ] after any resize (drag, maximize, restore) the sidebar stays 240 px wide and the active tab fills the rest with no visible gap or overlap; switching to a previously hidden tab afterwards also fills it correctly
- [ ] the toolbar sits above the active tab at x = 240 and keeps that after any resize; the URL field cannot be edited
- [ ] `Cmd+1..9`, `Cmd+R`, `Cmd+[`, `Cmd+]`, `Cmd+Alt+I` work **while a page has focus**, while the sidebar has focus, and in a tab whose service is down (Never started); the Tabs menu lists the first nine services by name, in sidebar order
- [ ] back, forward and reload work with the buttons and with `Cmd+[` / `Cmd+]`
- [ ] `Cmd+Alt+I` opens the inspector docked at the bottom of the active tab's area only; the sidebar and toolbar do not move. Moving it into its own window and pressing `Cmd+Alt+I` again in another tab opens that one docked at the bottom
- [ ] resizing the window (drag, maximize, restore) with the inspector docked and with it undocked keeps the sidebar, the toolbar and the tab area (page plus docked inspector) in place with no gap or overlap
- [ ] with the inspector docked, switching to another tab hides it and switching back shows it again inside that tab
- [ ] right-click > Inspect Element also works and, if it opens docked, stays inside the active tab's area
- [ ] after clicking a link or an SPA route change the URL field updates within about 1 s; switching tabs shows that tab's URL
- [ ] starting the app while the first service is down does not crash, switches the first tab to the "not loaded" page within ~3 s (as soon as its dot turns red) with the configured URL muted in the URL field, and the tab fills itself once the service is up
- [ ] Never started shows the "not loaded" page (service name, URL, "Nothing is listening on 127.0.0.1:8106", the Cmd+R hint) and the configured URL muted in the URL field with the tooltip "Not loaded yet"; `Cmd+R` keeps showing that page and does not go blank
- [ ] Slow start, opened right after launching the demo servers, shows the "not loaded" page at first and fills itself when its dot turns green; the URL field then switches to the real address in the normal style
- [ ] switching between a loaded tab and Never started shows the right URL field state for each one (normal real address vs. muted configured URL)
- [ ] start devusher **before** the demo servers and open the Slow start and Flaky tabs: each fills itself as soon as its dot turns green, without pressing reload
- [ ] dots go green within ~3 s of a demo service coming up and red within ~5 s of it going down (two failed checks in a row are needed; watch Flaky and Slow start); a service with `check: "none"` stays grey
- [ ] Healthy page is green; Unhealthy API is red but its tab loads its page normally (never the "not loaded" page); Docker demo is red with the "not loaded" page in its tab, turns green within ~3 s of `docker run -d --name devusher-demo -p 8180:80 nginx` and its tab then shows the nginx welcome page, and it is red again (tab back on the "not loaded" page) after `docker rm -f devusher-demo`
- [ ] stop a demo server while its tab shows a real page (Ctrl+C in terminal 1 while Page A is open, or just watch Flaky): after about 4 s the tab turns into the "not loaded" page and the URL field shows the configured URL muted; start it again and the tab loads by itself. The page's state (scroll position, typed text) is lost
- [ ] copy/paste and `Cmd+Q` work
- [ ] an HTTPS service using a `mkcert` certificate loads
- [ ] in External links, clicking the `target=_blank` links does nothing and does not crash; the off-origin link opens example.com in the same tab and `Cmd+[` comes back
- [ ] groups: the sidebar shows "demo apps", "edge cases", "checks" and "Ungrouped" (example.com) in that order, External links sits under "demo apps" although it comes after Slow start in the file, and each header shows its count; in a copy of the config with a very long group name, the header cuts it with an ellipsis and its tooltip shows the full name
- [ ] clicking a header (or Enter / Space on a focused header, reached with Tab, or Option+Tab when macOS keyboard navigation is off) collapses and expands its group; every group starts expanded on each launch
- [ ] `Cmd+1..9` and the hints follow the sidebar order: `Cmd+6` is External links, `Cmd+9` is Never started, and the hints stop there; the first tab at launch is Page A
- [ ] selecting a service in a collapsed group expands it, with `Cmd+n`, from the Tabs menu, and with `Cmd+n` on the already active service after collapsing its group
- [ ] a collapsed group shows one dot: red when any service is down (edge cases: Never started), green when every checked service is up (demo apps with the demo servers running), grey otherwise (Ungrouped: example.com has no check); the collapsed group holding the active tab gets the active accent
- [ ] with the window made short (or a config with 30 services) the sidebar scrolls with a slim dark scrollbar, the active row stays visible after `Cmd+n` (also when its group was collapsed), collapsing or expanding a group does not scroll, and the rows do not jump sideways when the scrollbar appears or disappears
- [ ] with a copy of `examples/devusher.json` without any `group` field the sidebar is the plain list, with no headers, in config order
- [ ] a tab page can only send `nav`: `window.ipc.postMessage("tab:1")`, `"reload"` or `"select:999"` from a tab's DevTools console is ignored and nothing crashes
- [ ] `cargo run --release -- --verbose examples/devusher.json` with the demo servers running prints `devusher: loaded examples/devusher.json: 17 services, 3 groups` and the first `unknown -> ...` line of each checked service; stopping one demo server (Ctrl+C in terminal 1) prints `up -> down` and `tab reachable -> unreachable` lines after about 4 s (the debounce needs two failed polls) and starting it again prints `down -> up` and `tab unreachable -> reachable`; nothing is printed on every poll or navigation; `window.ipc.postMessage("tab:1\n\u001b[2J")` from a tab's DevTools console prints one `ignored "tab:1\n\u{1b}[2J" from tab "..."` line with the escapes visible and the terminal not cleared
- [ ] without `--verbose` the terminal stays silent while the window runs (no new lines)
- [ ] in a scratch pnpm monorepo outside this repo (two apps whose `dev` scripts set `--port`, one without a port), `devusher init` writes `devusher.json`, lists both apps with their ports and names the one without a port; in the same monorepo, an app whose `dev` script uses `--port ${WEB_PORT:-3000}` is listed with port 3000, and a `plugins/*/*` entry in `pnpm-workspace.yaml` finds a package two levels down (`devusher init` lists it with the parent directory as its group, e.g. `plugins/acme/web` in group `acme`); `devusher --list` loads the file. Running `devusher init` again prints `devusher: ./devusher.json already exists (use --force to overwrite)`, exits 1 and leaves the file alone; `devusher init --force` rewrites it
- [ ] in a scratch git repo outside this repo with `devusher.json` at its root, `devusher --list` from a subdirectory (e.g. `tools/devusher`) loads it, and a config error or warning names it as `../../devusher.json`; from a directory outside any repo with `devusher.json` only in a parent, `devusher --list` prints `devusher: no config found at ./devusher.json` and exits 1 (inside a repo without any config it prints `no devusher.json found in <dir> or its parent directories up to <repo root>`); from the subdirectory, `devusher -c devusher.json --list` and `devusher --list devusher.json` do not search (`cannot read devusher.json: ...`)
- [ ] `cargo run -- <copy of examples/devusher.json>` with `"check"` misspelled as `"chek"` in one service, then with `"tcp": "5432"` in another: each prints one `devusher: <path>: service #N "<name>": ...` line that names the field and says how to fix it (the typo also lists the known fields), no window opens, and `echo $?` prints 1; read both messages

## Known limitations (macOS)

- `target="_blank"` links (and `window.open`) are ignored. wry 0.45 aborts on new-window
  navigations, so devusher swizzles wry's navigation delegate to cancel them; re-test and remove
  the guard (`platform/macos.rs`) when upgrading wry.
- The docked inspector relies on a private WebKit preference (the "inspector starts attached" and
  "attachment side" user defaults), which WebKit may change.

## Manual test checklist (Windows)

Run the demo as above (`python examples/demo-servers.py` in terminal 1) and check, on Windows 11:

- [ ] the window and the taskbar show the devusher icon
- [ ] the menu bar has File, View and Tabs; the Tabs menu lists the first nine services by name,
  in sidebar order, with `Ctrl+1` … `Ctrl+9`
- [ ] `Ctrl+1..9`, `Ctrl+R`, `F5`, `Alt+Left`, `Alt+Right`, `Ctrl+Shift+I` and `F12` work with the
  focus in the sidebar, in the toolbar, in a loaded tab and in a tab whose service is down (Never
  started)
- [ ] the sidebar hints read `Ctrl+1` …, the reload button's tooltip reads `Reload (Ctrl+R)` and
  the "not loaded" page says `Ctrl+R`
- [ ] the WebView2 data folder is `%LOCALAPPDATA%\devusher\WebView2`, and nothing is written next
  to `devusher.exe`

See also the [known limitations on Windows](README.md#known-limitations-on-windows).

## Changelog

Every pull request with a change visible to users adds one line under `## [Unreleased]` in
[CHANGELOG.md](CHANGELOG.md), in the right group (Added, Changed, Fixed or Removed). Internal-only
changes do not need one.

## License

devusher is released under the MIT license, see [LICENSE](LICENSE). By contributing you agree
that your contributions are licensed under it.
