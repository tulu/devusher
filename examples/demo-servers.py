#!/usr/bin/env python3
"""Fake local services for trying devusher. Python 3 standard library only.

    python3 examples/demo-servers.py        # terminal 1, Ctrl+C stops everything
    cargo run -- examples/devusher.json     # terminal 2

On Windows, start terminal 1 with `python examples/demo-servers.py` (or `py`
instead of `python`).

Everything listens on 127.0.0.1, ports 8101 and up. Port 8106 is left unused
on purpose (the "never started" service).
"""

import html
import http.cookies
import http.server
import signal
import socket
import socketserver
import sys
import threading

HOST = "127.0.0.1"
PAGE_A_PORT = 8101
SLOW_START_PORT = 8104
FLAKY_PORT = 8105
NEVER_STARTED_PORT = 8106
TCP_ONLY_PORT = 8107
SLOW_START_DELAY = 15
FLAKY_PERIOD = 10
POLL = 0.2

STYLE = """<style>
body { font: 15px -apple-system, BlinkMacSystemFont, sans-serif; margin: 2em; max-width: 46em; }
input { font: inherit; padding: 4px 8px; width: 24em; }
.tall { height: 3000px; margin: 1em 0; border-radius: 8px; }
code { background: #eee; padding: 1px 4px; border-radius: 4px; }
</style>"""


def page(title, body, extra_head=""):
    return (
        "<!doctype html><html><head><meta charset='utf-8'>"
        f"<title>{html.escape(title)}</title>{STYLE}{extra_head}</head>"
        f"<body>{body}</body></html>"
    )


class Handler(http.server.BaseHTTPRequestHandler):
    # HTTP/1.0 closes the connection after each response, so a stopped server
    # really is unreachable (no lingering keep-alive connections).
    protocol_version = "HTTP/1.0"
    server_version = "devusher-demo"

    def handle(self):
        # A client that goes away mid-response (e.g. the window closes) is not an error.
        try:
            super().handle()
        except ConnectionError:
            pass

    def do_GET(self):
        status, headers, body = self.server.respond(self)
        data = body.encode("utf-8")
        self.send_response(status)
        if not any(name.lower() == "content-type" for name, _ in headers):
            self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, format, *args):
        pass


class DemoServer(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port, respond):
        self.respond = respond
        super().__init__((HOST, port), Handler)

    def server_bind(self):
        # Skips HTTPServer's reverse DNS lookup of the host name.
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


# --- Responders: request handler -> (status, extra headers, HTML body) ---

PLAIN_TEXT = [("Content-Type", "text/plain; charset=utf-8")]


def request_path(request):
    return request.path.split("?", 1)[0]


def plain_page(letter, color):
    def respond(request):
        if request_path(request) == "/health":
            return 200, PLAIN_TEXT, "ok"
        body = (
            f"<h1>Demo page {letter}</h1>"
            "<p>Type something, scroll down, switch to another tab and come back: "
            "both should be kept.</p>"
            "<input placeholder='type here'>"
            f"<div class='tall' style='background:linear-gradient({color}, #fff)'></div>"
            f"<p>Bottom of page {letter}.</p>"
        )
        return 200, [], page(f"Demo page {letter}", body)

    return respond


PAGE_A_STYLE = """<style>
:root {
  color-scheme: light dark;
  --bg: #fbfbfd; --surface: #ffffff; --border: #e2e5ec; --text: #1b1f2a;
  --muted: #586072; --accent: #6fa0ff; --accent-text: #2a5bcf; --code: #eef1f7;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0f1117; --surface: #161a23; --border: #262c3a; --text: #e6e8ee;
    --muted: #9ba3b4; --accent-text: #8fb5ff; --code: #1f2430;
  }
}
* { box-sizing: border-box; }
body {
  margin: 0; background: var(--bg); color: var(--text);
  font: 16px/1.55 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto,
    "Helvetica Neue", Arial, sans-serif;
}
main { max-width: 880px; margin: 0 auto; padding: 56px 32px 48px; }
.hero { display: flex; align-items: center; gap: 20px; flex-wrap: wrap; }
.mark { flex: none; border-radius: 15px; box-shadow: 0 6px 20px rgba(15, 17, 23, .18); }
h1 { margin: 0; font-size: 2.6rem; line-height: 1.1; letter-spacing: -.03em; }
.tagline { margin: 6px 0 0; font-size: 1.15rem; color: var(--muted); }
.pill {
  display: inline-flex; align-items: center; gap: 8px; margin: 28px 0 0;
  padding: 5px 12px; border: 1px solid var(--border); border-radius: 999px;
  background: var(--surface); color: var(--muted); font-size: .85rem;
}
.pill .dot { width: 8px; height: 8px; border-radius: 50%; background: #3fb950; }
.cards { display: grid; grid-template-columns: repeat(3, 1fr); gap: 16px; margin: 40px 0; }
.card, .panel {
  background: var(--surface); border: 1px solid var(--border); border-radius: 16px;
}
.card { padding: 20px 22px; }
.card h2 { margin: 0 0 8px; font-size: 1.02rem; color: var(--accent-text); }
.card p { margin: 0; color: var(--muted); font-size: .95rem; }
code {
  font: .88em ui-monospace, SFMono-Regular, Menlo, monospace;
  background: var(--code); padding: 1px 5px; border-radius: 5px; color: var(--text);
}
.panel { padding: 24px; }
.panel label { display: block; font-weight: 600; margin-bottom: 10px; }
.panel input {
  width: 100%; max-width: 30em; font: inherit; color: var(--text); background: var(--bg);
  padding: 10px 14px; border: 1px solid var(--border); border-radius: 10px;
}
.panel input:focus {
  outline: 3px solid rgba(111, 160, 255, .4); outline-offset: 1px; border-color: var(--accent);
}
.panel p { margin: 10px 0 0; color: var(--muted); font-size: .9rem; }
.scroll { margin-top: 48px; }
.scroll h2 { margin: 0 0 6px; font-size: 1.3rem; letter-spacing: -.01em; }
.scroll > p { margin: 0 0 16px; color: var(--muted); }
.tall {
  position: relative; height: 3000px; border-radius: 20px; border: 1px solid var(--border);
  background: linear-gradient(180deg, rgba(111, 160, 255, .45), rgba(111, 160, 255, .12) 35%,
    rgba(63, 185, 80, .14) 70%, rgba(248, 81, 73, .14));
}
.tall span {
  position: absolute; left: 20px; font: .8rem ui-monospace, SFMono-Regular, Menlo, monospace;
  color: var(--muted);
}
.bottom { margin: 20px 0 0; text-align: center; color: var(--muted); }
@media (max-width: 720px) {
  main { padding: 36px 20px 32px; }
  .cards { grid-template-columns: 1fr; margin: 32px 0; }
  h1 { font-size: 2.2rem; }
}
</style>"""

PAGE_A_MARK = (
    "<svg class='mark' viewBox='0 0 64 64' width='64' height='64' aria-hidden='true'>"
    "<rect x='.5' y='.5' width='63' height='63' rx='14.5' fill='#161a23' "
    "stroke='#fff' stroke-opacity='.1'/>"
    "<rect x='9' y='11' width='15' height='42' rx='5' fill='#272d3b'/>"
    "<circle cx='16.5' cy='20' r='3.5' fill='#3fb950'/>"
    "<circle cx='16.5' cy='32' r='3.5' fill='#3fb950'/>"
    "<circle cx='16.5' cy='44' r='3.5' fill='#f85149'/>"
    "<rect x='28' y='11' width='27' height='42' rx='6' fill='#6fa0ff'/>"
    "</svg>"
)


def page_a(request):
    if request_path(request) == "/health":
        return 200, PLAIN_TEXT, "ok"
    address = html.escape(f"{HOST}:{PAGE_A_PORT}")
    markers = "".join(
        f"<span style='top:{px}px'>{px} px</span>" for px in (500, 1000, 1500, 2000, 2500)
    )
    body = (
        "<main>"
        f"<header class='hero'>{PAGE_A_MARK}<div><h1>devusher</h1>"
        "<p class='tagline'>One window for all your local dev services.</p></div></header>"
        f"<p class='pill'><span class='dot'></span>Page A · {address}</p>"
        "<section class='cards'>"
        "<article class='card'><h2>This tab is a service</h2>"
        f"<p>This is Page A, a demo server on <code>{address}</code>, shown inside "
        "devusher.</p></article>"
        "<article class='card'><h2>The dot tells you if it is up</h2>"
        "<p>Its dot in the sidebar is green, red or grey; stop this server and the tab "
        "turns into a \"not loaded\" page that reloads itself when the server is back."
        "</p></article>"
        "<article class='card'><h2>Tabs keep their state</h2>"
        "<p>Type something below, scroll down, switch to another tab and come back: "
        "both are kept.</p></article>"
        "</section>"
        "<section class='panel'><label for='note'>Try it</label>"
        "<input id='note' type='text' placeholder='Type something here' autocomplete='off'>"
        "<p>Then scroll to the bottom, switch tabs and come back.</p></section>"
        "<section class='scroll'><h2>Scroll test</h2>"
        "<p>About 3000 px to scroll; the scroll position should survive switching tabs.</p>"
        f"<div class='tall' aria-hidden='true'>{markers}</div>"
        "<p class='bottom'>Bottom of page A.</p></section>"
        "</main>"
    )
    return 200, [], (
        "<!doctype html><html lang='en'><head><meta charset='utf-8'>"
        "<meta name='viewport' content='width=device-width, initial-scale=1'>"
        f"<title>{html.escape('Demo page A')}</title>{PAGE_A_STYLE}</head>"
        f"<body>{body}</body></html>"
    )


SPA_SCRIPT = """<script>
const routes = { "/": "Home", "/about": "About", "/settings": "Settings" };
function render() {
  const name = routes[location.pathname] || "Unknown route";
  document.getElementById("view").textContent =
    name + " (" + location.pathname + location.hash + ")";
}
document.addEventListener("click", (event) => {
  const link = event.target.closest("a[data-route]");
  if (!link) return;
  event.preventDefault();
  history.pushState(null, "", link.getAttribute("href"));
  render();
});
window.addEventListener("popstate", render);
window.addEventListener("hashchange", render);
render();
</script>"""


def spa(request):
    body = (
        "<h1>SPA</h1>"
        "<p>These links change the route with <code>history.pushState</code> "
        "without reloading. The toolbar address should follow, and back/forward "
        "should walk the routes.</p>"
        "<nav><a data-route href='/'>Home</a> · <a data-route href='/about'>About</a> · "
        "<a data-route href='/settings'>Settings</a> · <a href='#details'>#details</a></nav>"
        "<h2 id='view'></h2>"
        "<p>Reloading on any route serves the same app.</p>"
        f"{SPA_SCRIPT}"
    )
    return 200, [], page("SPA", body)


def slow_start(request):
    body = (
        "<h1>Slow start</h1>"
        f"<p>This server started listening {SLOW_START_DELAY} s after the demo script.</p>"
    )
    return 200, [], page("Slow start", body)


def flaky(request):
    body = (
        "<h1>Flaky</h1>"
        f"<p>Up for {FLAKY_PERIOD} s, down for {FLAKY_PERIOD} s, repeating. "
        "Watch the dot, and try reload while it is down.</p>"
    )
    return 200, [], page("Flaky", body)


def http_errors(request):
    path = request.path.split("?", 1)[0]
    if path == "/":
        body = (
            "<h1>HTTP errors</h1>"
            "<ul><li><a href='/404'>/404</a> answers 404 Not Found</li>"
            "<li><a href='/500'>/500</a> answers 500 Internal Server Error</li></ul>"
        )
        return 200, [], page("HTTP errors", body)
    if path == "/500":
        body = "<h1>500 Internal Server Error</h1><p><a href='/'>Back</a></p>"
        return 500, [], page("500", body)
    body = "<h1>404 Not Found</h1><p><a href='/'>Back</a></p>"
    return 404, [], page("404", body)


def redirect(request):
    path = request.path.split("?", 1)[0]
    if path == "/landed":
        body = (
            "<h1>Redirected</h1>"
            "<p>You asked for <code>/</code> and got a 302 to <code>/landed</code>. "
            "The toolbar should show <code>/landed</code>.</p>"
            "<p><a href='/'>Go through the redirect again</a></p>"
        )
        return 200, [], page("Redirected", body)
    return 302, [("Location", "/landed")], page("302", "<p>Redirecting to /landed</p>")


FRAME_HOSTILE_CSP = (
    "default-src 'none'; style-src 'unsafe-inline'; script-src 'none'; "
    "frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
)


def frame_hostile(request):
    body = (
        "<h1>Frame-hostile</h1>"
        "<p>This page sends <code>X-Frame-Options: DENY</code> and a restrictive CSP "
        f"(<code>{html.escape(FRAME_HOSTILE_CSP)}</code>).</p>"
        "<p>devusher does not use iframes, so it should load normally. Check that "
        "the keyboard shortcuts and the toolbar address still work here.</p>"
    )
    headers = [
        ("X-Frame-Options", "DENY"),
        ("Content-Security-Policy", FRAME_HOSTILE_CSP),
    ]
    return 200, headers, page("Frame-hostile", body)


def cookies(request):
    jar = http.cookies.SimpleCookie()
    try:
        jar.load(request.headers.get("Cookie", ""))
    except http.cookies.CookieError:
        jar = http.cookies.SimpleCookie()
    try:
        visits = int(jar["demo_visits"].value) + 1 if "demo_visits" in jar else 1
    except ValueError:
        visits = 1
    received = request.headers.get("Cookie") or "(none)"
    headers = [
        ("Set-Cookie", f"demo_visits={visits}; Max-Age=2592000; Path=/; SameSite=Lax"),
    ]
    if "demo_session" not in jar:
        headers.append(("Set-Cookie", "demo_session=yes; Path=/; SameSite=Lax"))
    body = (
        "<h1>Cookies</h1>"
        f"<p>Visit number <strong>{visits}</strong> (persistent cookie "
        "<code>demo_visits</code>, kept for 30 days).</p>"
        "<p><code>demo_session</code> is a session cookie: it should disappear "
        "when the app quits.</p>"
        f"<p>Cookie header received: <code>{html.escape(received)}</code></p>"
        "<p>Reload to count up. Quit and reopen devusher to see what was kept.</p>"
    )
    return 200, headers, page("Cookies", body)


def unhealthy_api(request):
    if request_path(request) == "/health":
        return 503, PLAIN_TEXT, "unhealthy"
    body = (
        "<h1>Unhealthy API</h1>"
        "<p>This page answers normally, but <code>/health</code> answers "
        "503 Service Unavailable, so a <code>check: \"http\"</code> on "
        "<code>/health</code> reports it down.</p>"
    )
    return 200, [], page("Unhealthy API", body)


def external_links(request):
    body = (
        "<h1>External links</h1>"
        "<ul>"
        "<li><a href='http://127.0.0.1:8101/' target='_blank'>Page A with "
        "<code>target=_blank</code></a></li>"
        "<li><a href='https://example.com/'>example.com (off-origin, same tab)</a></li>"
        "<li><a href='https://example.com/' target='_blank'>example.com with "
        "<code>target=_blank</code></a></li>"
        "</ul>"
    )
    return 200, [], page("External links", body)


# --- Runners ---


def serve(server, stop, seconds=None):
    """Serves until `stop` is set or `seconds` pass. Returns True if stopped."""
    thread = threading.Thread(
        target=server.serve_forever, kwargs={"poll_interval": POLL}, daemon=True
    )
    thread.start()
    try:
        return stop.wait(seconds)
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


def bind_or_warn(port, respond):
    try:
        return DemoServer(port, respond)
    except OSError as err:
        print(f"demo-servers: cannot listen on {HOST}:{port}: {err}", file=sys.stderr)
        return None


def run_slow_start(port, stop):
    if stop.wait(SLOW_START_DELAY):
        return
    server = bind_or_warn(port, slow_start)
    if server is not None:
        serve(server, stop)


def run_flaky(server, stop):
    while True:
        if server is not None and serve(server, stop, FLAKY_PERIOD):
            return
        if stop.wait(FLAKY_PERIOD):
            return
        server = bind_or_warn(FLAKY_PORT, flaky)


def hold_silently(conn, stop):
    conn.settimeout(POLL)
    with conn:
        while not stop.is_set():
            try:
                if not conn.recv(4096):
                    return
            except socket.timeout:
                continue
            except OSError:
                return


def run_tcp_silent(listener, stop):
    listener.settimeout(POLL)
    with listener:
        while not stop.is_set():
            try:
                conn, _ = listener.accept()
            except socket.timeout:
                continue
            except OSError:
                return
            threading.Thread(target=hold_silently, args=(conn, stop), daemon=True).start()


# (port, name, what it does, responder). Bound at startup, served until Ctrl+C.
ALWAYS_ON = [
    (PAGE_A_PORT, "Page A", "product page: text input, 3000 px of scroll, /health answers 200", page_a),
    (8102, "Page B", "plain page with a different title", plain_page("B", "#edc")),
    (8103, "SPA", "changes its route with history.pushState", spa),
    (8108, "HTTP errors", "links to /404 and /500", http_errors),
    (8109, "Redirect", "/ answers 302 to /landed", redirect),
    (8110, "Frame-hostile", "X-Frame-Options: DENY and a restrictive CSP", frame_hostile),
    (8111, "Cookies", "sets cookies and shows what it received", cookies),
    (8112, "External links", "target=_blank and off-origin links", external_links),
    (8113, "Unhealthy API", "/ is a normal page, /health answers 503", unhealthy_api),
]


def main():
    stop = threading.Event()
    # Set explicitly: a SIGINT that is ignored when the script starts (for
    # example as a background job) would otherwise stay ignored.
    for signum in (signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, lambda *_: stop.set())

    servers = []
    port = None
    try:
        for port, _, _, respond in ALWAYS_ON:
            servers.append(DemoServer(port, respond))
        port = FLAKY_PORT
        flaky_server = DemoServer(port, flaky)
        servers.append(flaky_server)
        port = TCP_ONLY_PORT
        tcp_listener = socket.create_server((HOST, port))
    except OSError as err:
        print(f"demo-servers: cannot listen on {HOST}:{port}: {err}", file=sys.stderr)
        for server in servers:
            server.server_close()
        return 1

    lines = [(port, name, what) for port, name, what, _ in ALWAYS_ON] + [
        (SLOW_START_PORT, "Slow start", f"starts listening {SLOW_START_DELAY} s after this script"),
        (FLAKY_PORT, "Flaky", f"up {FLAKY_PERIOD} s, down {FLAKY_PERIOD} s, repeating"),
        (NEVER_STARTED_PORT, "Never started", "nothing listens here, on purpose"),
        (TCP_ONLY_PORT, "TCP only", "accepts connections and never answers"),
    ]
    print(f"devusher demo services on {HOST} (Ctrl+C stops everything):")
    for port, name, what in sorted(lines):
        print(f"  {port}  {name:<15} {what}")
    sys.stdout.flush()

    threads = [
        threading.Thread(target=serve, args=(server, stop))
        for server in servers
        if server is not flaky_server
    ]
    threads.append(threading.Thread(target=run_flaky, args=(flaky_server, stop)))
    threads.append(threading.Thread(target=run_slow_start, args=(SLOW_START_PORT, stop)))
    threads.append(threading.Thread(target=run_tcp_silent, args=(tcp_listener, stop)))
    for thread in threads:
        thread.daemon = True
        thread.start()

    while not stop.wait(0.5):
        pass
    for thread in threads:
        thread.join()
    print("demo-servers: stopped")
    return 0


if __name__ == "__main__":
    sys.exit(main())
