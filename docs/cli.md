# Command line

[← Documentation](README.md)

```sh
devusher [options] [path]
devusher init [--force] [path]
```

With devusher installed as a dev dependency, run these as `pnpm devusher ...` (npm:
`npx devusher ...`); package scripts can write plain `devusher`.

`devusher init` writes a starter config; see [init](#init).

| Option | Meaning |
|---|---|
| `[path]` | Config file. Defaults to `./devusher.json`, or the nearest `devusher.json` in a parent directory up to the repository root (see [Configuration](configuration.md#usage)). |
| `-c <path>`, `--config <path>`, `--config=<path>` | Same as `[path]`: that exact file is used, with no search in parent directories. Giving the config more than once is an error. |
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
(`"check": "none"`, or a host that is not polled; see [Configuration](configuration.md#fields)), as with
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

## Verbose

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

## init

```sh
devusher init [--force] [path]
```

Writes a starter config for the monorepo in the current directory. `init` is a subcommand only
as the first argument: a config file named `init` is still opened with `devusher ./init`.

`init` reads pnpm and npm workspaces (`pnpm-workspace.yaml`, `workspaces` in package.json); it does
not depend on Turborepo or any other tool.

The closing hint suggests `pnpm devusher` when the scanned directory has a `pnpm-workspace.yaml`
or `pnpm-lock.yaml`, and `npx devusher` otherwise, so the commands work with a local install.

| Option | Meaning |
|---|---|
| `[path]` | Where to write. Defaults to `./devusher.json`. |
| `--force` | Overwrite the file if it exists. Without it, an existing file is left alone and devusher prints `devusher: <path> already exists (use --force to overwrite)` and exits with 1. |
| `-h`, `--help` | Print the help of `init` and exit. |
| `-V`, `--version` | Print the version and exit. |

What it reads, and nothing else (it starts nothing and makes no network calls):

- The workspace packages: the `packages:` list of `pnpm-workspace.yaml` and the `workspaces` of
  the root `package.json` (an array, or an object with `packages`), both when both exist. An entry
  is a path whose segments are directory names or a whole `*`, at any position: `tools/devusher`,
  `apps/*`, `plugins/*/*`, `apps/*/web`. A `*` skips hidden directories and `node_modules`.
  Entries starting with `!` or containing `**` are skipped and listed, and so are entries with a
  `*` inside a segment (`pkg-*`), `?`, `[]` or `{}`; entries that match nothing are ignored.
- The `scripts.dev` of each package, for an **explicit** port: `--port N`, `--port=N`, `-p N`,
  `-p=N`, a leading `PORT=N`, or `:N` after `localhost`, `127.0.0.1` or `0.0.0.0`. In the first
  five, `N` may also be a variable whose default is written in the script: `${WEB_PORT:-3000}` or
  `${WEB_PORT-3000}` (quoted or not) counts as port 3000. `${WEB_PORT}` without a default, an empty
  default or one that is not a port is not a port. Framework default ports are never assumed, and
  `.env` files are not read.

Each package with a port becomes a service: `name` is the package name without its scope
(`@acme/os` becomes `os`; the directory name when there is no package name), `group` is the
directory that holds the package (`apps`, `tools`, ...; `acme` for `plugins/acme/docs`) and `url`
is `http://localhost:<port>`.
Services are ordered by group, in the order the groups first appear in the workspace list, then by
directory name. When two services would get the same name, the group is added (`os (apps)`); when
two have the same port, the first is kept and the other is listed as skipped. A dev script with
several different ports is skipped too.

Packages with a `dev` script but no explicit port are not written; the summary lists them so you
add them by hand (see [Configuration](configuration.md)). When nothing is found, the file gets one
example service, `{ "name": "Web", "url": "http://localhost:3000" }`.

The file is pretty-printed JSON that `devusher --list` loads as is. Text from the repo (names,
paths) is escaped in the summary, as in every other message.

```text
$ devusher init
devusher: wrote ./devusher.json (3 services)
  api         apps  http://localhost:4000  from apps/api (scripts.dev)
  backoffice  apps  http://localhost:3001  from apps/backoffice (scripts.dev)
  os          apps  http://localhost:3000  from apps/os (scripts.dev)
No port found for: apps/mcp, packages/ui. Add them to devusher.json by hand
(see docs/configuration.md).
Skipped entries: pnpm-workspace.yaml: "!**/test/**" (exclusions are not supported).
Next: run `pnpm devusher --check`, then `pnpm devusher`. To start it with your dev command, see docs/launching.md.
$ devusher init
devusher: ./devusher.json already exists (use --force to overwrite)
```

To start devusher together with your apps, see
[Launch devusher next to your dev command](launching.md).

## Exit codes

| Code | Meaning |
|---|---|
| `0` | OK. With `--check`: no service is down (`unknown` does not count). |
| `1` | Config or usage error (missing or invalid config, unknown option; with `init`: the file already exists or cannot be written). |
| `2` | The window could not be created. |
| `3` | `--check`: at least one service is down. |
