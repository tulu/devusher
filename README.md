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
git clone https://github.com/tulu/devusher.git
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

See [Command line](#command-line) for `--list`, `--check` and the other options.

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

## Command line

```sh
devusher [options] [path]
```

| Option | Meaning |
|---|---|
| `[path]` | Config file. Defaults to `./devusher.json`. |
| `-c <path>`, `--config <path>`, `--config=<path>` | Same as `[path]`. Giving the config more than once is an error. |
| `--list` | Print the configured services and exit. No network. |
| `--check` | Check every service once, print the results and exit. |
| `--json` | With `--list` or `--check`: print JSON instead of text. |
| `-h`, `--help` | Print the help and exit. |
| `-V`, `--version` | Print the version and exit. |

Without `--list` or `--check`, devusher opens its window. `--list`, `--check`, `--help` and
`--version` never open a window and work without a display (over SSH, in CI).

`--list` prints one line per service, in config order: name, address (the URL, or `tcp <port>`),
check (`tcp` or `none`) and `tab` or `no tab`.

`--check` connects to every service once, all at the same time, with a 1 second timeout, and prints
one line per service: `up`, `down` or `unknown`, the name and the address checked (`-` when there
is none). `unknown` means the service is not checked (`"check": "none"`, or a host that is not
polled; see [Configuration](#configuration)), as with the grey dot.

With this config (and something listening on port 3000, nothing on 5672):

```json
{
  "services": [
    { "name": "Web", "url": "http://localhost:3000" },
    { "name": "RabbitMQ", "tcp": 5672 },
    { "name": "Console", "url": "https://console.example.com", "check": "none" }
  ]
}
```

```text
$ devusher --list
Web       http://localhost:3000        tcp   tab
RabbitMQ  tcp 5672                     tcp   no tab
Console   https://console.example.com  none  tab
$ devusher --check
up       Web       localhost:3000
down     RabbitMQ  localhost:5672
unknown  Console   -
```

### Exit codes

| Code | Meaning |
|---|---|
| `0` | OK. With `--check`: no service is down (`unknown` does not count). |
| `1` | Config or usage error (missing or invalid config, unknown option). |
| `2` | The window could not be created. |
| `3` | `--check`: at least one service is down. |

### JSON output

For the config above, `devusher --list --json` prints an array with one object per service:

```json
[
  {
    "name": "Web",
    "url": "http://localhost:3000",
    "tcp": null,
    "check": "tcp",
    "has_tab": true
  },
  {
    "name": "RabbitMQ",
    "url": null,
    "tcp": 5672,
    "check": "tcp",
    "has_tab": false
  },
  {
    "name": "Console",
    "url": "https://console.example.com",
    "tcp": null,
    "check": "none",
    "has_tab": true
  }
]
```

| Field | Type |
|---|---|
| `name` | string |
| `url` | string, or `null` when the service has no `url` |
| `tcp` | number, or `null` when the service has no `tcp` |
| `check` | `"tcp"` or `"none"` |
| `has_tab` | boolean |

and `devusher --check --json` prints (exit code 3, because RabbitMQ is down):

```json
[
  {
    "name": "Web",
    "status": "up",
    "target": "localhost:3000"
  },
  {
    "name": "RabbitMQ",
    "status": "down",
    "target": "localhost:5672"
  },
  {
    "name": "Console",
    "status": "unknown",
    "target": null
  }
]
```

| Field | Type |
|---|---|
| `name` | string |
| `status` | `"up"`, `"down"` or `"unknown"` |
| `target` | `"host:port"` that was checked (`"[::1]:port"` for IPv6), or `null` when not checked |

These field names are stable: they will not be renamed without a new major version (before 1.0, without a new minor version).

For example, in a script or a CI step that needs every service up before running end-to-end tests
(it also works under `set -e`, as in GitHub Actions):

```sh
status=0
devusher --check --json > health.json || status=$?
if [ "$status" -eq 3 ]; then
  echo "These services are down:"
  jq -r '.[] | select(.status == "down") | "  \(.name) (\(.target))"' health.json
fi
exit "$status"
```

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
