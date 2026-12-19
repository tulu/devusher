# devusher

<p align="center">
  <img src="assets/icon.png" alt="devusher icon" width="128">
</p>

[![CI](https://github.com/tulu/devusher/actions/workflows/ci.yml/badge.svg)](https://github.com/tulu/devusher/actions/workflows/ci.yml)

**One window for all your local dev services.**

A monorepo can easily have a dozen things listening on localhost: apps, APIs, mail catchers,
database UIs, Docker dashboards. devusher is a small native app that puts them in vertical tabs
and shows, at a glance, which ones are up. Run it next to `turbo dev` (or any dev command).

devusher only observes. It never starts, stops or restarts your processes.

## Features

- Vertical tab per service, with a live status dot (green, red or grey).
- Tabs load lazily and keep their state while you switch (scroll, forms, SPA routes).
- A service that is down shows a clear "not loaded" page with the URL it will open, and the tab
  loads by itself as soon as the service comes up.
- Back, forward and reload buttons plus a read-only address bar.
- Web Inspector for each tab, docked inside the tab.
- Keyboard shortcuts for switching tabs, reloading, history and the inspector.
- Native and light: a single binary of about 1.6 MB, using the system webview. No Electron, no
  Chrome required.

## Install

devusher is in early development and is not published yet. For now, build it from source with a
stable Rust toolchain ([rustup](https://rustup.rs)):

```sh
git clone <this repository>
cd devusher
cargo build --release
# the binary is target/release/devusher
```

Packaging as `npm i -D devusher` is planned.

**Platform support:** macOS on Apple Silicon (developed on macOS 26; other macOS versions and Intel
Macs have not been tried). Windows and Linux are planned.

## Usage

Create a `devusher.json` in your project root:

```json
{
  "services": [
    { "name": "Web",     "url": "http://localhost:3000" },
    { "name": "API",     "url": "http://localhost:3001" },
    { "name": "Mail",    "url": "http://localhost:8025" },
    { "name": "Postgres", "tcp": 5432 }
  ]
}
```

Then, from that directory:

```sh
devusher                 # reads ./devusher.json
devusher path/to/config  # or pass a path
```

If there is no devusher.json in the current directory, devusher prints a hint and exits.

### Configuration

| Field | Meaning |
|---|---|
| `name` | Required, unique. Shown in the sidebar. |
| `url` | `http://` or `https://` address. The service gets a tab. |
| `tcp` | A port to check. The service gets a status dot but no tab (databases, queues). |
| `check` | `"tcp"` or `"none"`. `"none"` turns the status check off (grey dot). |
| `group` | Accepted, not shown yet. |

Each service needs at least a `url` or a `tcp`. When both are present, `tcp` is checked and `url`
opens the tab. Addresses on hosts other than `localhost`, `127.0.0.1`, `::1`, `*.localhost` and
`*.test` are not polled unless you set `"check": "tcp"`.

### Status dots

| Dot | Meaning |
|---|---|
| Green | Something is accepting connections on the service's port. |
| Red | Nothing is listening. The tab shows the "not loaded" page. |
| Grey | Not checked (`"check": "none"`) or not known yet. |

Ports are checked every 2 seconds. A service that was up is shown as down after two failed checks
in a row, so a busy dev server does not flicker.

### Shortcuts

| Shortcut | Action |
|---|---|
| `Cmd+1` … `Cmd+9` | Go to the n-th service that has a tab |
| `Cmd+R` | Reload the active tab |
| `Cmd+[` / `Cmd+]` | Back / forward |
| `Cmd+Alt+I` | Open the Web Inspector of the active tab |

## Good to know

- When a service goes down, its tab is replaced by the "not loaded" page, so unsaved page state
  (a half-filled form, for example) is lost. The tab reloads by itself when the service is back.
- Links that open a new window (`target="_blank"`) are ignored; devusher has a single window.
- The address bar is display only: devusher never navigates to a URL you type.
- Cookies with an expiry date are kept between runs.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To try devusher without your own services, see
[examples/](examples/README.md).

## License

MIT
