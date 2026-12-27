# Examples

## Try the demo

You need a stable Rust toolchain (`rustup`) and Python 3 (standard library only) for the fake
services.

```sh
# Terminal 1: fake services on 127.0.0.1:8101 and up (Ctrl+C stops them all)
python3 examples/demo-servers.py

# Terminal 2: devusher with the example config
cargo run -- examples/devusher.json
```

On Windows, start terminal 1 with `python examples/demo-servers.py` (or `py` instead of `python`);
terminal 2 runs `cargo run -- examples/devusher.json` as above.

Without an argument, devusher reads `./devusher.json` from the current directory. If that file
does not exist it prints `no config found at ./devusher.json` and a hint to create one or pass a
path (`devusher path/to/devusher.json`), and exits with code 1. That is why the demo command above
passes `examples/devusher.json`.

If every dot is red and the tabs say "Nothing is listening on …", the demo servers are not running:
start terminal 1. A tab whose service is down shows that page instead of the site (also the first
tab, as soon as devusher learns the service is down), and loads by itself once the dot turns green.

## Without the window

`--list` and `--check` print to the terminal and exit; they never open a window. `--list` reads
the config only (no network):

```sh
cargo run -- --list examples/devusher.json
```

```text
Page A                                                                        demo apps   http://127.0.0.1:8101            tcp     tab
Page B                                                                        demo apps   http://127.0.0.1:8102            tcp     tab
…
Slow start                                                                    edge cases  http://127.0.0.1:8104            tcp     tab
External links                                                                demo apps   http://127.0.0.1:8112            tcp     tab
…
TCP only                                                                      edge cases  tcp 8107                         tcp     no tab
Healthy page                                                                  checks      http://127.0.0.1:8101            http    tab
Unhealthy API                                                                 checks      http://127.0.0.1:8113            http    tab
Docker demo                                                                   checks      http://127.0.0.1:8180            docker  tab
example.com                                                                   -           https://example.com              none    tab
```

`--list` keeps the config order; the sidebar gathers each group.

`--check` connects to every service once. With the demo servers running (terminal 1), wait about
15 s for Slow start, then:

```sh
cargo run -- --check examples/devusher.json
```

```text
up       Page A                                                                        127.0.0.1:8101
…
up       Slow start                                                                    127.0.0.1:8104
up       External links                                                                127.0.0.1:8112
up       Flaky                                                                         127.0.0.1:8105
down     Never started                                                                 127.0.0.1:8106
…
up       TCP only                                                                      localhost:8107
up       Healthy page                                                                  http://127.0.0.1:8101/health
down     Unhealthy API                                                                 http://127.0.0.1:8113/health
down     Docker demo                                                                   docker:devusher-demo
unknown  example.com                                                                   -
```

The exit code is 3 even then, because Never started, Unhealthy API and (without its container)
Docker demo are down on purpose (Flaky and, during its first 15 s, Slow start can be down too).
`example.com` is `unknown` because of its `"check": "none"`, and `unknown` never makes `--check`
fail. With the demo servers off, every checked service is `down`:

```text
down     Page A                                                                        127.0.0.1:8101
…
down     TCP only                                                                      localhost:8107
down     Healthy page                                                                  http://127.0.0.1:8101/health
down     Unhealthy API                                                                 http://127.0.0.1:8113/health
down     Docker demo                                                                   docker:devusher-demo
unknown  example.com                                                                   -
```

Add `--json` to either command for machine-readable output (the fields are documented in the
[JSON output reference](../docs/json-output.md)), and see the exit code with `echo $?` (on
Windows: `echo $LASTEXITCODE` in PowerShell, `echo %ERRORLEVEL%` in `cmd`).

## The example config

The example [`devusher.json`](devusher.json) lists every demo service, plus
`https://example.com` with `"check": "none"` (grey dot), a service with a very long name and three
services that show the `http` and `docker` checks. It has more than nine tabs, so the `Cmd+1..9`
hints (`Ctrl+1..9` on Windows and Linux) stop at the ninth. Its services are in three groups
("demo apps", "edge cases", "checks"), with example.com ungrouped. External links (demo apps) comes
after Slow start (edge cases) in the file, yet the sidebar lists it with the other demo apps, and
`Cmd+6` (`Ctrl+6` on Windows and Linux) opens it.

| Port | Service | What it is for |
|---|---|---|
| 8101 | Page A | Small product page about devusher with a text input and 3000 px of scroll: tab state survives switching. `/health` answers 200 `ok` (for Healthy page) |
| 8102 | Page B | Plain page with a text input and 3000 px of scroll, under a different title |
| 8103 | SPA | Changes its route with `history.pushState`: the address field and back/forward follow |
| 8104 | Slow start | Starts listening about 15 s after the script: red dot and the "not loaded" page at first, then the tab fills itself when the dot turns green |
| 8105 | Flaky | Up 10 s, down 10 s, repeating: the dot changes and the tab alternates between the page and the "not loaded" page (page state is lost each time) |
| 8106 | Never started | Nothing listens: the "not loaded" page with the reason, the configured URL muted in the address field, red dot, shortcuts still work, no crash |
| 8107 | TCP only | Accepts connections and answers nothing: a status dot without a tab |
| 8108 | HTTP errors | Links to `/404` and `/500`: error status pages render normally |
| 8109 | Redirect | `/` answers 302 to `/landed`: the address field shows `/landed` |
| 8110 | Frame-hostile | `X-Frame-Options: DENY` and a restrictive CSP: still loads, shortcuts still work |
| 8111 | Cookies | Persistent and session cookies plus a visit counter: what survives quit and reopen |
| 8112 | External links | On macOS and Linux, `target=_blank` links do nothing (devusher opens no new windows) and must not crash; on Windows they open a separate window, handled by the WebView2 runtime, outside devusher's sidebar and tabs. The off-origin link opens in the same tab |
| 8101 | Healthy page | `check: "http"` on `/health`, which Page A answers with 200 `ok`: green dot, and the tab shows Page A |
| 8113 | Unhealthy API | `check: "http"` on `/health`, which answers 503 while `/` is a normal page: the dot is red, but the server answers, so the tab loads its page normally |
| 8180 | Docker demo | `check: "docker"` on the container `devusher-demo`, with `url` `http://127.0.0.1:8180`: red dot and the "not loaded" page unless that container is running and publishes port 8180 |

### Trying the Docker check

Docker demo asks the Docker daemon about a container named `devusher-demo`, and its tab opens
`http://127.0.0.1:8180`. It is red, with the "not loaded" page in its tab, until you start the
container, then the dot turns green within a few seconds and the tab shows the nginx welcome page:

```sh
docker run -d --name devusher-demo -p 8180:80 nginx   # dot green, tab shows the nginx welcome page
docker rm -f devusher-demo                            # dot red, tab shows the "not loaded" page
```

The port must be published with `-p 8180:80`. Without it the container runs and the dot turns
green, but nothing answers on 8180, so there is nothing for the tab to open.

devusher only reads the container's state; it never starts or stops containers. Without Docker
(or with the daemon stopped) the dot simply stays red. On Windows it always stays red: the
`docker` check does not support Docker's named pipe yet (see the
[known limitations on Windows](../README.md#known-limitations-on-windows)).

HTTPS with a [mkcert](https://github.com/FiloSottile/mkcert) certificate is a manual step and is
not scripted: serve any local page over HTTPS with a mkcert certificate and add its `https://` URL
to a config.
