# Configuration

[← Documentation](README.md)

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

Then, from that directory or any folder below it:

```sh
devusher                 # finds devusher.json (see below)
devusher path/to/config  # or pass a path
```

See [Command line](cli.md) for `--list`, `--check` and the other options.

Without a path, devusher looks for `devusher.json` in the current directory first. If it is not
there and the current directory is inside a git repository, it looks in each parent directory, one
at a time, up to the repository root: the nearest directory that contains `.git` (a directory, or
a file in a git worktree), which is checked too. It never looks above the repository root, and
outside a git repository it only checks the current directory. The first `devusher.json` that is a
regular file wins (a symlink to one counts; a directory or a broken symlink is skipped). Messages
show the file relative to where you ran devusher, for example `../../devusher.json`
(`..\..\devusher.json` on Windows).

Giving a path (`devusher path/to/config`, `-c` or `--config`) skips the search: that exact file
is used.

If no config is found, devusher prints a hint and exits with code 1. After searching parent
directories the message says where it looked:

```text
devusher: no devusher.json found in /work/acme/apps/web or its parent directories up to /work/acme
  Create one (see the README) or pass a path: devusher path/to/devusher.json
```

When only the current directory was checked (outside a git repository, or at the repository
root), it says `devusher: no config found at ./devusher.json` instead, with the same hint.

## Fields

| Field | Meaning |
|---|---|
| `name` | Required, unique. Shown in the sidebar. |
| `url` | `http://` or `https://` address. The service gets a tab. |
| `tcp` | A port to check. The service gets a status dot but no tab (databases, queues). |
| `check` | `"tcp"`, `"http"`, `"docker"` or `"none"`. See [Checks](checks.md). `"none"` turns the status check off (grey dot). |
| `path` | Only with `"check": "http"`. The path to request (starts with `/`, may have a `?query`) instead of the path of `url`. |
| `timeout_ms` | Only with `"check": "http"`. How long the check may take, 100 to 30000. Default 2000. |
| `container` | Required with `"check": "docker"`, not allowed otherwise. The container name (letters, digits, `_`, `.`, `-`). |
| `group` | Optional. The sidebar section the service is listed under. See [Groups](groups.md). |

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
