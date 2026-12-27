<p align="center">
  <img src="assets/logo.svg" alt="devusher" width="420">
</p>

<p align="center">
  <strong>One window for all your local dev services.</strong><br>
  Vertical tabs, live status dots, one JSON file.
</p>

<p align="center">
  <a href="https://github.com/tulu/devusher/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/tulu/devusher/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://www.npmjs.com/package/devusher"><img alt="npm" src="https://img.shields.io/npm/v/devusher"></a>
  <a href="CHANGELOG.md"><img alt="Version" src="https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2Ftulu%2Fdevusher%2Fmain%2FCargo.toml&query=%24.package.version&label=version&color=blue"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <a href="https://www.rust-lang.org"><img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-orange"></a>
  <a href="https://github.com/tulu/devusher/commits/main"><img alt="Last commit" src="https://img.shields.io/github/last-commit/tulu/devusher"></a>
</p>

<p align="center">
  <a href="docs/README.md">Documentation</a> ·
  <a href="examples/README.md">Examples</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="assets/screenshot.png" alt="The devusher window: a sidebar with grouped services and status dots, and the selected service open in a tab" width="900">
</p>

> [!NOTE]
> devusher is in early development and runs on macOS (Apple Silicon and Intel) and on Windows 11
> (x64) for now; on Linux it has no npm package yet and is built from source. On Windows and on
> Linux, read the known limitations ([Windows](#known-limitations-on-windows),
> [Linux](#known-limitations-on-linux)).

## 🤔 Why devusher

A monorepo easily has a dozen things listening on localhost: apps, APIs, mail catchers, database
UIs, Docker dashboards. `turbo dev` (or any dev command) prints their logs, but not a map of
what is up, and you end up with a pile of browser tabs on `localhost:xxxx` and no idea which one
died. devusher is a small native window with one sidebar and one tab per service, and a dot that
tells you if it is up.

It only observes: it never starts, stops or restarts your processes, so it works next to
`turbo dev`, `docker compose` or whatever you already use.

## ✨ Features

- **Vertical tabs, live status dots.** Green, red or grey for every service, checked every 2 seconds.
- **Three kinds of check.** A TCP port, an HTTP health endpoint or a Docker container's state.
- **Tabs that keep their state.** They load lazily, and scroll, forms and SPA routes survive switching.
- **A clear empty state.** A service that does not answer shows a "not loaded" page with the URL, and the tab loads by itself when the service is back.
- **Groups and shortcuts.** Collapsible sidebar groups, `Cmd+1..9` on macOS (`Ctrl+1..9` on
  Windows and Linux), reload, history and the developer tools.
- **Browser basics.** Back, forward and reload buttons, a read-only address bar and the developer
  tools: on macOS a Web Inspector docked inside each tab, on Linux developer tools docked at the
  bottom of the active tab, on Windows the WebView2 DevTools in their own window.
- **Scriptable.** `--list`, `--check` and `--json` with stable exit codes, for scripts and CI.
- **Native and light.** One small binary (about 1.8 MB on macOS) using the system webview: WebKit
  on macOS, WebView2 on Windows, WebKitGTK on Linux. No Electron, no Chrome required.

## 🚀 Quick start

Install it as a dev dependency, write the config and open the window:

```sh
pnpm add -D devusher   # or: npm i -D devusher
pnpm devusher init     # writes devusher.json from your workspace packages
pnpm devusher          # opens the window
```

No script is needed: pnpm runs `devusher` from `node_modules/.bin`. With npm, write
`npx devusher` instead of `pnpm devusher`. The commands are the same on macOS and Windows; in
Windows PowerShell, if `npm`, `npx` or `pnpm` fail with "running scripts is disabled on this
system", see the [known limitations on Windows](#known-limitations-on-windows).

Platform support: devusher runs on macOS (Apple Silicon and Intel) and on Windows 11 (x64) for
now. On Linux there is no npm package yet: build it from source (see
[Build from source](#build-from-source)). It is developed on macOS 26; other macOS versions have
not been tried. On Windows it was tried on Windows 11 x64; Windows 10 has not been tried. On Linux
the repository owner tried it by hand on Zorin OS 18.2 (based on Ubuntu 24.04, x86_64), in a
Wayland (GNOME) session and in an Xorg (X11) session; other distributions, desktops and ARM Linux
have not been tried.

`devusher init`, run in your monorepo root, writes a `devusher.json` with every app whose `dev`
script sets a port (see the [command line](docs/cli.md#init)). Or write it by hand.

Create a `devusher.json` in your project root:

```json
{
  "services": [
    { "name": "Web",      "url": "http://localhost:3000" },
    { "name": "API",      "url": "http://localhost:3001", "check": "http", "path": "/health" },
    { "name": "Mail",     "url": "http://localhost:8025" },
    { "name": "Postgres", "tcp": 5432 }
  ]
}
```

and run it from that directory:

```sh
pnpm devusher                  # reads ./devusher.json
pnpm devusher path/to/config   # or pass a path
```

devusher looks for devusher.json in the current directory and then up to the repository root, so
you can run it from any folder of the repo.

### Build from source

For contributors, or to try an unreleased change. You need a stable Rust toolchain
([rustup](https://rustup.rs)); on Windows, rustup's default MSVC toolchain, which needs the
Visual Studio C++ Build Tools:

```sh
git clone https://github.com/tulu/devusher.git
cd devusher
cargo build --release
# the binary is target/release/devusher (target\release\devusher.exe on Windows)
```

On Linux, install the system packages first. On Ubuntu 22.04 and 24.04:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
  libsoup-3.0-dev libgtk-3-dev
```

devusher needs WebKitGTK 2.38 or later. On Ubuntu 22.04 the WebKitGTK of the release pocket (2.36)
is too old; the one from `jammy-updates` and `jammy-security` is recent enough. To run, devusher
needs `libwebkit2gtk-4.1-0`, `libjavascriptcoregtk-4.1-0`, `libsoup-3.0-0` and `libgtk-3-0`
(`libgtk-3-0t64` on 24.04).

### Known limitations on Windows

- The `docker` check always reports the service as down: devusher talks to Docker through a unix
  socket, and Docker's named pipe on Windows is not supported yet.
- Only x64 builds exist. Windows on ARM can run the x64 build under emulation, but that is
  untested. A native ARM64 build from source (see [Build from source](#build-from-source)) was
  tried in a Windows 11 ARM64 virtual machine.
- `devusher.exe` is not code-signed, so some antivirus tools may warn about it.
- devusher needs the WebView2 runtime, which Windows 11 includes.
- In Windows PowerShell with the default execution policy, `npm`, `npx` and `pnpm` can fail with
  "running scripts is disabled on this system". This comes from PowerShell, not from devusher:
  run `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` once, or call `npm.cmd` and `npx.cmd`
  instead.

### Known limitations on Linux

- There is no npm package for Linux yet: build devusher from source (see
  [Build from source](#build-from-source)). Installed from npm, `devusher` prints
  `devusher: no prebuilt binary for linux-x64 (supported: darwin-arm64, darwin-x64, win32-x64).
  See https://github.com/tulu/devusher` and exits with 1, unless `DEVUSHER_BINARY` is set to the
  absolute path of a binary (one built from source, for example), which it then runs.
- Links that open a new window (`target="_blank"`) are ignored, as on macOS; devusher has a single
  window.
- The `docker` check talks to Docker through a unix socket, as on macOS: the `unix://` address in
  `DOCKER_HOST`, otherwise `~/.docker/run/docker.sock` if it exists, otherwise
  `/var/run/docker.sock`. A `DOCKER_HOST` with another scheme (`tcp://`, `ssh://`) reports the
  service as down (see [Checks and status dots](docs/checks.md)).

## ⌨️ Shortcuts

| Action | macOS | Windows and Linux |
|---|---|---|
| Go to the n-th service in the sidebar | `Cmd+1` … `Cmd+9` | `Ctrl+1` … `Ctrl+9` |
| Reload the active tab | `Cmd+R` | `Ctrl+R` or `F5` |
| Back / forward | `Cmd+[` / `Cmd+]` | `Alt+Left` / `Alt+Right` |
| Developer tools of the active tab | `Cmd+Alt+I` | `Ctrl+Shift+I` or `F12` |

They work wherever the keyboard focus is, also in a tab whose service is down. See
[Shortcuts](docs/shortcuts.md).

## 🧩 Next to your dev command

devusher does not start anything, so it works next to any dev command. Keep your usual command
and open devusher beside it:

```sh
# terminal 1
pnpm dev        # or whatever starts your apps

# terminal 2
pnpm devusher
```

Services that are not up yet show as red, and their tabs load by themselves as soon as they answer.
To start both with one command, see [Launch devusher next to your dev command](docs/launching.md).

## 🔎 In scripts and CI

```sh
pnpm devusher --check         # one line per service; exit code 3 if any is down
pnpm devusher --check --json  # the same, as JSON
```

See the [command line](docs/cli.md) and the [JSON output](docs/json-output.md) reference.

## 📚 Documentation

| | |
|---|---|
| [Configuration](docs/configuration.md) | Every field of `devusher.json` |
| [Checks and status dots](docs/checks.md) | tcp, http and docker, and what the dots mean |
| [Groups](docs/groups.md) | Collapsible sidebar sections |
| [Shortcuts](docs/shortcuts.md) | Keyboard shortcuts |
| [Command line](docs/cli.md) | Options, `--list`, `--check`, `--verbose`, `init`, exit codes |
| [Launch it next to your dev command](docs/launching.md) | Two terminals, Turborepo, concurrently or pnpm alone |
| [JSON output](docs/json-output.md) | Stable field names for scripts |
| [Config errors](docs/config-errors.md) | What the messages look like |
| [Good to know](docs/good-to-know.md) | Behaviors worth knowing |
| [Examples](examples/README.md) | Try devusher without your own services |

## 🤝 Contributing

Bug reports and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md). To try
devusher without your own services, see [examples/](examples/README.md).

## 📄 License

[MIT](LICENSE)
