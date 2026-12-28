# Checks and status dots

[← Documentation](README.md)

## Checks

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

`docker` asks the Docker daemon. On macOS and Linux it uses the unix socket: `DOCKER_HOST` (only
`unix://` addresses), otherwise `~/.docker/run/docker.sock` if it exists, otherwise
`/var/run/docker.sock`. With Colima, OrbStack, Rancher Desktop or another setup whose socket is
elsewhere, launch devusher with `DOCKER_HOST=unix:///path/to/docker.sock`. On Windows it uses a
named pipe: `DOCKER_HOST` (only `npipe://` addresses), otherwise
`\\.\pipe\dockerDesktopLinuxEngine` and then `\\.\pipe\docker_engine`, using the first that
connects. Launch with `DOCKER_HOST=npipe:////./pipe/NAME` when the daemon listens on another
pipe. A `DOCKER_HOST` with another scheme (`tcp://`, `ssh://`, or the other OS's scheme) counts
as unreachable. devusher never starts or stops containers, and never runs the `docker` command.

A Docker service with no `url` only gets a status dot. Add a `url` (and publish the port with
`-p`) to get a tab as well: the tab opens the published port and the dot follows the container.

```json
{ "name": "Web", "url": "http://127.0.0.1:8180", "check": "docker", "container": "web" }
```

```sh
docker run -d --name web -p 8180:80 nginx
```

## Status dots

| Dot | Meaning |
|---|---|
| Green | The service passes its check: the port accepts connections (`tcp`), it answers below 500 (`http`) or the container runs (`docker`). |
| Red | The check fails. If nothing answers at all, the tab (if the service has one) shows the "not loaded" page with the reason; an `http` service that answers with an error status keeps showing its page. |
| Grey | Not checked (`"check": "none"`) or not known yet. |

Services are checked every 2 seconds, each on its own, so a slow check never holds up the others.
A service that was up is shown as down after two failed checks in a row, so a busy dev server does
not flicker.
