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
Page A                                                                        http://127.0.0.1:8101            tcp   tab
Page B                                                                        http://127.0.0.1:8102            tcp   tab
…
TCP only                                                                      tcp 8107                         tcp   no tab
example.com                                                                   https://example.com              none  tab
```

`--check` connects to every service once. With the demo servers running (terminal 1), wait about
15 s for Slow start, then:

```sh
cargo run -- --check examples/devusher.json
```

```text
up       Page A                                                                        127.0.0.1:8101
…
up       Slow start                                                                    127.0.0.1:8104
up       Flaky                                                                         127.0.0.1:8105
down     Never started                                                                 127.0.0.1:8106
…
up       TCP only                                                                      localhost:8107
unknown  example.com                                                                   -
```

The exit code is 3 even then, because Never started is down on purpose (Flaky and, during its
first 15 s, Slow start can be down too). `example.com` is `unknown` because of its
`"check": "none"`, and `unknown` never makes `--check` fail. With the demo servers off, every
checked service is `down`:

```text
down     Page A                                                                        127.0.0.1:8101
…
down     TCP only                                                                      localhost:8107
unknown  example.com                                                                   -
```

Add `--json` to either command for machine-readable output (the fields are documented in the
[README](../README.md#json-output)), and see the exit code with `echo $?`.

## The example config

The example [`devusher.json`](devusher.json) lists every demo service, plus
`https://example.com` with `"check": "none"` (grey dot) and a service with a very long name. It
has more than nine tabs, so the `Cmd+1..9` hints stop at the ninth, and it uses two `group`
values (accepted but not shown yet).

| Port | Service | What it is for |
|---|---|---|
| 8101 | Page A | Plain page with a text input and 3000 px of scroll: tab state survives switching |
| 8102 | Page B | Same with a different title |
| 8103 | SPA | Changes its route with `history.pushState`: the address field and back/forward follow |
| 8104 | Slow start | Starts listening about 15 s after the script: red dot and the "not loaded" page at first, then the tab fills itself when the dot turns green |
| 8105 | Flaky | Up 10 s, down 10 s, repeating: the dot changes and the tab alternates between the page and the "not loaded" page (page state is lost each time) |
| 8106 | Never started | Nothing listens: the "not loaded" page with the reason, the configured URL muted in the address field, red dot, shortcuts still work, no crash |
| 8107 | TCP only | Accepts connections and answers nothing: a status dot without a tab |
| 8108 | HTTP errors | Links to `/404` and `/500`: error status pages render normally |
| 8109 | Redirect | `/` answers 302 to `/landed`: the address field shows `/landed` |
| 8110 | Frame-hostile | `X-Frame-Options: DENY` and a restrictive CSP: still loads, shortcuts still work |
| 8111 | Cookies | Persistent and session cookies plus a visit counter: what survives quit and reopen |
| 8112 | External links | `target=_blank` links do nothing (devusher opens no new windows) and must not crash; the off-origin link opens in the same tab |

HTTPS with a [mkcert](https://github.com/FiloSottile/mkcert) certificate is a manual step and is
not scripted: serve any local page over HTTPS with a mkcert certificate and add its `https://` URL
to a config.
