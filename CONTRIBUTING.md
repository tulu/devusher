# Contributing

## Requirements

- Stable Rust, installed with [rustup](https://rustup.rs) (`rust-toolchain.toml` selects it).
- Python 3 for the demo servers (standard library only).
- macOS, for now.

## Build and test

```sh
cargo run -- examples/devusher.json
cargo run -- --check examples/devusher.json   # headless, no window
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Continuous integration

Every pull request (and every push to `main`) runs GitHub Actions (`.github/workflows/ci.yml`):

- On macOS, required: `fmt` (`cargo fmt --check`), `clippy`
  (`cargo clippy --all-targets -- -D warnings`) and `test` (`cargo test`).
- On Linux and Windows, informational: `check-linux` and `check-windows` run
  `cargo check --all-targets` to confirm the platform-generic code compiles.

Running the three commands from "Build and test" locally before pushing avoids red PRs.

## Code layout

- `src/platform/` is the only place in production code with `#[cfg(target_os = ...)]` or
  `#[cfg(unix)]`; `macos.rs` and `generic.rs` export the same items (the contract is documented in
  `platform/mod.rs`), including `connect_unix` for the Docker socket.
- `layout.rs` is pure geometry, `app.rs` holds the window, tabs and health handling, `config.rs`,
  `health.rs`, `http.rs` and `ipc.rs` are GUI-free. `http.rs` is the tiny HTTP/1.1 client used by
  the `http` and `docker` checks (no TLS, no redirects, no dependencies).
- `cli.rs` parses the command line and `report.rs` formats the `--list` / `--check` output; both
  are pure. `main.rs` handles `--help`, `--version`, `--list` and `--check` before any tao or wry
  call and before any `platform::*` call other than `connect_unix`, so these modes never open a
  window.
- Unit tests live in `tests.rs` submodules (`src/config/tests.rs`, `src/ipc/tests.rs`,
  `src/health/tests.rs`, `src/http/tests.rs`, `src/cli/tests.rs`, `src/report/tests.rs`) next to
  the code they test. `src/http/tests.rs` feeds raw response bytes to the client through an
  in-memory stream.
- `tests/cli.rs` runs the real binary in its headless modes (`--help`, `--version`, `--list`,
  `--check`, config and usage errors). They need no display, open no window and only connect to
  local listeners the tests start, so they run anywhere `cargo test` runs, CI included. Keep it
  that way: a new integration test must not start the window.
- The `http` check tests start a fake HTTP server on a `TcpListener` (200, 404, 500, a request
  that never gets an answer, and a log of the request lines to check `path`). The `docker` check
  tests start a fake Docker daemon on a unix socket in a temporary directory and pass it to the
  binary with `DOCKER_HOST=unix://...`; they never talk to a real Docker, and are `#[cfg(unix)]`.
- IPC messages are a strict grammar (`src/ipc.rs`) and tabs may only send `nav`.
- The toolbar URL depends on `keys.js` sending `nav`: a tab only counts as loaded, and its address
  is only read, after that script reports an http(s) page.
- Every shortcut belongs to the native macOS menu, not to injected scripts.
- In debug builds, right-click > Inspect Element also works on the sidebar and the toolbar (cramped:
  their containers are 240 px wide and 40 px high); release builds only allow inspecting tabs.

## Manual test checklist (macOS)

Run the demo (see [examples/README.md](examples/README.md)) and check:

- [ ] `cargo run` opens the window with sidebar and the first tab side by side
- [ ] switching tabs keeps each page's state (scroll position, text typed in a form)
- [ ] after any resize (drag, maximize, restore) the sidebar stays 240 px wide and the active tab fills the rest with no visible gap or overlap; switching to a previously hidden tab afterwards also fills it correctly
- [ ] the toolbar sits above the active tab at x = 240 and keeps that after any resize; the URL field cannot be edited
- [ ] `Cmd+1..9`, `Cmd+R`, `Cmd+[`, `Cmd+]`, `Cmd+Alt+I` work **while a page has focus**, while the sidebar has focus, and in a tab whose service is down (Never started); the Tabs menu lists the first nine services by name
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
- [ ] a tab page can only send `nav`: `window.ipc.postMessage("tab:1")`, `"reload"` or `"select:999"` from a tab's DevTools console is ignored and nothing crashes

## Known limitations (macOS)

- `target="_blank"` links (and `window.open`) are ignored. wry 0.45 aborts on new-window
  navigations, so devusher swizzles wry's navigation delegate to cancel them; re-test and remove
  the guard (`platform/macos.rs`) when upgrading wry.
- The docked inspector relies on a private WebKit preference (the "inspector starts attached" and
  "attachment side" user defaults), which WebKit may change.

## Changelog

Every pull request with a change visible to users adds one line under `## [Unreleased]` in
[CHANGELOG.md](CHANGELOG.md), in the right group (Added, Changed, Fixed or Removed). Internal-only
changes do not need one.

## License

devusher is released under the MIT license, see [LICENSE](LICENSE). By contributing you agree
that your contributions are licensed under it.
