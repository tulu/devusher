# Command line

[← Documentation](README.md)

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

## Exit codes

| Code | Meaning |
|---|---|
| `0` | OK. With `--check`: no service is down (`unknown` does not count). |
| `1` | Config or usage error (missing or invalid config, unknown option). |
| `2` | The window could not be created. |
| `3` | `--check`: at least one service is down. |
