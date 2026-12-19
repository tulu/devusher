#!/usr/bin/env python3
"""Fake local services for trying devusher. Python 3 standard library only.

    python3 examples/demo-servers.py        # terminal 1, Ctrl+C stops everything
    cargo run -- examples/devusher.json     # terminal 2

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
    (8101, "Page A", "plain page: text input, 3000 px of scroll, /health answers 200", plain_page("A", "#cde")),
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
