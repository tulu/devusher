// Injected into every webview (top frame only). It exposes nothing: it only
// forwards page-load notifications to the host through window.ipc.postMessage.
//
// Keyboard shortcuts (Cmd+1..9, Cmd+R, Cmd+[, Cmd+], Cmd+Alt+I on macOS;
// Ctrl+1..9, Ctrl+R, F5, Alt+Left, Alt+Right, Ctrl+Shift+I, F12 on Windows
// and Linux)
// are handled natively by the host (src/platform/), not by this script: they
// must keep working in a tab whose page never loaded, where this script never
// runs.
(function () {
  if (window.top !== window) return;

  function send(message) {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(message);
    }
  }

  // Tell the host to read location.href as soon as a document commits or its
  // history entry changes, without calling WebView::url() on the host side.
  // Only http(s) pages count as loaded: the host's placeholder page and a
  // failed first load are about:blank.
  function notifyNav() {
    if (location.protocol !== "http:" && location.protocol !== "https:") return;
    send("nav");
  }
  window.addEventListener("DOMContentLoaded", notifyNav);
  window.addEventListener("pageshow", notifyNav);
  window.addEventListener("popstate", notifyNav);
  window.addEventListener("hashchange", notifyNav);
})();
