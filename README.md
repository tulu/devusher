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
- Status from a TCP port, an HTTP health endpoint or a Docker container's state.
- Tabs load lazily and keep their state while you switch (scroll, forms, SPA routes).
- A service that does not answer shows a clear "not loaded" page with the URL it will open, and
  the tab loads by itself as soon as the service answers again.
- Back, forward and reload buttons plus a read-only address bar.
- Web Inspector for each tab, docked inside the tab.
- Optional collapsible groups in the sidebar.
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
| `check` | `"tcp"`, `"http"`, `"docker"` or `"none"`. See [Checks](#checks). `"none"` turns the status check off (grey dot). |
| `path` | Only with `"check": "http"`. The path to request (starts with `/`, may have a `?query`) instead of the path of `url`. |
| `timeout_ms` | Only with `"check": "http"`. How long the check may take, 100 to 30000. Default 2000. |
| `container` | Required with `"check": "docker"`, not allowed otherwise. The container name (letters, digits, `_`, `.`, `-`). |
| `group` | Optional. The sidebar section the service is listed under. See [Groups](#groups). |

Each service needs at least a `url` or a `tcp`, except with `"check": "docker"`, which needs
neither (without a `url` the service has a dot but no tab). Without `check`, `tcp` is checked when
present, otherwise the port of `url`. Addresses on hosts other than `localhost`, `127.0.0.1`,
`::1`, `*.localhost` and `*.test` are not polled unless `check` is set explicitly.

For example, a dev server whose port opens before it can serve requests, and a worker that only
runs in Docker:

```json
{ "name": "API", "url": "http://localhost:3001", "check": "http", "path": "/health" },
{ "name": "Worker", "check": "docker", "container": "worker" }
```

### Config errors

devusher checks the whole config before it does anything else. At the first problem it prints one
line on stderr naming the file, the service (its position, and its name when it has a valid one)
and the field, says what is expected, and exits with code 1. The window, `--list` and `--check`
print the same line. For example, with `"tcp": "5432"` in the second service:

```text
devusher: ./devusher.json: service #2 "Postgres": "tcp" must be a port number between 1 and 65535 (the host is always localhost)
```

JSON syntax errors keep the line and column (`invalid JSON at line 4 column 3: trailing comma`).
Unknown fields are rejected, not ignored, so a typo such as `"chek"` is caught; the message lists
the known fields. Text taken from the config (names, values, field names) and the config path are
shown escaped and cut to 80 characters, and `name` and `group` may not contain control characters.
A UTF-8 byte order mark at the start of the file is accepted.

### Checks

| `check` | Up means |
|---|---|
| `tcp` | A TCP connection to the port succeeds. |
| `http` | `GET` on the `url` (or on its `path`) answers with a status below 500 within `timeout_ms`. 404 and redirects count as up; redirects are not followed. A refused connection, a timeout, a response that is not HTTP or a 5xx status is down. |
| `docker` | The container is running and, if it has a healthcheck, `healthy`. `starting`, `unhealthy`, restarting, paused, stopped, unknown container or an unreachable Docker daemon is down. |

With `http`, the dot turns red when the health endpoint fails (status 500 or higher, or no answer),
but the tab still loads its page whenever the server answers at all, whatever the status. The
"not loaded" page appears only when nothing answers (connection refused, timeout or a response
that is not HTTP). That way an API whose `/health` says 503 still shows its pages.

`http` does not support `https://` yet: with an `https://` URL, devusher prints one warning when it
loads the config and checks the port with `tcp` instead.

`docker` asks the Docker daemon through its unix socket. devusher looks for the socket in this
order: `DOCKER_HOST` (only `unix://` addresses), `~/.docker/run/docker.sock`, then
`/var/run/docker.sock`. With Colima, OrbStack, Rancher Desktop or another setup whose socket is
elsewhere, launch devusher with `DOCKER_HOST=unix:///path/to/docker.sock`. A `DOCKER_HOST` with
another scheme (`tcp://`, `ssh://`) counts as unreachable. devusher never starts or stops
containers, and never runs the `docker` command.

A Docker service with no `url` only gets a status dot. Add a `url` (and publish the port with
`-p`) to get a tab as well: the tab opens the published port and the dot follows the container.

```json
{ "name": "Web", "url": "http://127.0.0.1:8180", "check": "docker", "container": "web" }
```

```sh
docker run -d --name web -p 8180:80 nginx
```

### Status dots

| Dot | Meaning |
|---|---|
| Green | The service passes its check: the port accepts connections (`tcp`), it answers below 500 (`http`) or the container runs (`docker`). |
| Red | The check fails. If nothing answers at all, the tab (if the service has one) shows the "not loaded" page with the reason; an `http` service that answers with an error status keeps showing its page. |
| Grey | Not checked (`"check": "none"`) or not known yet. |

Services are checked every 2 seconds, each on its own, so a slow check never holds up the others.
A service that was up is shown as down after two failed checks in a row, so a busy dev server does
not flicker.

### Groups

Services with the same `group` are listed together in the sidebar under a header that can be
collapsed and expanded with a click (or Enter / Space when it has focus). Groups appear in the
order of their first service in the config, and services keep their config order inside each
group, even when services of different groups are mixed in the file. Services without a group
(or with an empty one) go last, under "Ungrouped". Group names are trimmed and compared exactly
(case-sensitive). If no service has a group, the sidebar is a plain list with no headers.

A collapsed header shows how many services it holds and one dot for all of them: red if any is
down, green if every checked service is up, grey otherwise. Selecting a service in a collapsed
group (with `Cmd+1..9`, for example) expands it. Every group starts expanded: which ones are
collapsed is not remembered yet.

### Shortcuts

| Shortcut | Action |
|---|---|
| `Cmd+1` … `Cmd+9` | Go to the n-th service that has a tab, in sidebar order (groups first to last) |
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
| `--check` | Check every service once (tcp, http or docker), print the results and exit. |
| `--json` | With `--list` or `--check`: print JSON instead of text. |
| `-v`, `--verbose` | Window: log health changes and ignored messages to stderr (see [Verbose](#verbose)). Accepted with `--list` and `--check`, where it changes nothing. |
| `-h`, `--help` | Print the help and exit. |
| `-V`, `--version` | Print the version and exit. |

Without `--list` or `--check`, devusher opens its window. `--list`, `--check`, `--help` and
`--version` never open a window and work without a display (over SSH, in CI).

`--list` prints one line per service, in config order (not the sidebar's group order): name,
group (`-` without one), address (the URL, `tcp <port>`, or `-` for a Docker check without
either), the check that actually runs (`tcp`, `http`, `docker` or `none`; an `http` check on an
`https://` URL shows `tcp`) and `tab` or `no tab`.

`--check` checks every service once, all at the same time (1 second timeout for `tcp` and
`docker`, `timeout_ms` for `http`), and prints one line per service: `up`, `down` or `unknown`,
the name and what was checked: `host:port` for `tcp`, `http://host:port/path` for `http`,
`docker:<container>` for `docker`, `-` when nothing is. `unknown` means the service is not checked
(`"check": "none"`, or a host that is not polled; see [Configuration](#configuration)), as with
the grey dot.

With this config (and something listening on port 3000, an API on 3001 whose `/health` answers
200, nothing on 5672 and no container named `worker`):

```json
{
  "services": [
    { "name": "Web", "group": "apps", "url": "http://localhost:3000" },
    { "name": "API", "group": "apps", "url": "http://localhost:3001", "check": "http", "path": "/health" },
    { "name": "RabbitMQ", "group": "backend", "tcp": 5672 },
    { "name": "Worker", "group": "backend", "check": "docker", "container": "worker" },
    { "name": "Console", "url": "https://console.example.com", "check": "none" }
  ]
}
```

```text
$ devusher --list
Web       apps     http://localhost:3000        tcp     tab
API       apps     http://localhost:3001        http    tab
RabbitMQ  backend  tcp 5672                     tcp     no tab
Worker    backend  -                            docker  no tab
Console   -        https://console.example.com  none    tab
$ devusher --check
up       Web       localhost:3000
up       API       http://localhost:3001/health
down     RabbitMQ  localhost:5672
down     Worker    docker:worker
unknown  Console   -
```

### Verbose

`--verbose` (or `-v`) makes the window print diagnostic lines to **stderr only**, one per event,
prefixed with `devusher: ` (no timestamps, no colors): the config it loaded, every change of a
sidebar dot (after the debounce, not every poll), every change of a tab's reachability (which
decides between the "not loaded" page and the real one) and every ignored IPC message with the
reason. The message is cut to 80 characters and control characters are escaped, because a web page
can send anything. stdout is never touched, so `--list`, `--check` and their `--json` output are
the same with or without it. For the config above:

```text
$ devusher --verbose
devusher: loaded ./devusher.json: 5 services, 2 groups
devusher: Web: unknown -> up
devusher: Web: tab unknown -> reachable
devusher: API: unknown -> up
devusher: API: tab unknown -> reachable
devusher: RabbitMQ: unknown -> down
devusher: Worker: unknown -> down
devusher: API: up -> down
devusher: ignored "reload" from tab "Web": a tab may only send nav
```

Here `/health` of the API started answering 500: its dot turned red but its tab stays reachable.
Without `--verbose` nothing of this is printed.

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
    "group": "apps",
    "url": "http://localhost:3000",
    "tcp": null,
    "check": "tcp",
    "has_tab": true
  },
  {
    "name": "API",
    "group": "apps",
    "url": "http://localhost:3001",
    "tcp": null,
    "check": "http",
    "has_tab": true
  },
  {
    "name": "RabbitMQ",
    "group": "backend",
    "url": null,
    "tcp": 5672,
    "check": "tcp",
    "has_tab": false
  },
  {
    "name": "Worker",
    "group": "backend",
    "url": null,
    "tcp": null,
    "check": "docker",
    "has_tab": false
  },
  {
    "name": "Console",
    "group": null,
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
| `group` | string (trimmed), or `null` when the service has no group (missing, empty or only whitespace) |
| `url` | string, or `null` when the service has no `url` |
| `tcp` | number, or `null` when the service has no `tcp` |
| `check` | `"tcp"`, `"http"`, `"docker"` or `"none"`: the check that actually runs (`"tcp"` for an `http` check on an `https://` URL) |
| `has_tab` | boolean |

and `devusher --check --json` prints (exit code 3, because RabbitMQ and Worker are down):

```json
[
  {
    "name": "Web",
    "status": "up",
    "target": "localhost:3000"
  },
  {
    "name": "API",
    "status": "up",
    "target": "http://localhost:3001/health"
  },
  {
    "name": "RabbitMQ",
    "status": "down",
    "target": "localhost:5672"
  },
  {
    "name": "Worker",
    "status": "down",
    "target": "docker:worker"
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
| `target` | What was checked: `"host:port"` for `tcp` (`"[::1]:port"` for IPv6), `"http://host:port/path"` for `http`, `"docker:<container>"` for `docker`; `null` when not checked |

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

- When a service stops answering, its tab is replaced by the "not loaded" page, so unsaved page
  state (a half-filled form, for example) is lost. The tab reloads by itself when the service is
  back.
- Links that open a new window (`target="_blank"`) are ignored; devusher has a single window.
- The address bar is display only: devusher never navigates to a URL you type.
- Cookies with an expiry date are kept between runs.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To try devusher without your own services, see
[examples/](examples/README.md).

## License

MIT
