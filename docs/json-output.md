# JSON output

[← Documentation](README.md)

For the config in [Command line](cli.md), `devusher --list --json` prints an array with one object per service:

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
