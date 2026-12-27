# Good to know

[← Documentation](README.md)

- When a service stops answering, its tab is replaced by the "not loaded" page, so unsaved page
  state (a half-filled form, for example) is lost. The tab reloads by itself when the service is
  back.
- On macOS and Linux, links that open a new window (`target="_blank"`) are ignored; devusher has a
  single window. On Windows, links that navigate in place stay inside the tab (and Back works),
  and links that ask for a new window open a separate window, handled by the WebView2 runtime,
  outside devusher's sidebar and tabs.
- The address bar is display only: devusher never navigates to a URL you type.
- Cookies with an expiry date are kept between runs. On Windows they are kept, with the cache and
  local storage, in `%LOCALAPPDATA%\devusher\WebView2` (`%USERPROFILE%\AppData\Local\devusher\WebView2`
  when `LOCALAPPDATA` is not set). On Linux the website data is kept in
  `$XDG_DATA_HOME/devusher/WebKitGTK` (`~/.local/share/devusher/WebKitGTK` when `XDG_DATA_HOME` is
  not set).
- On Linux devusher writes `devusher.desktop` in `~/.local/share/applications` and `icon.png` in
  `~/.local/share/devusher` (under `$XDG_DATA_HOME` when it is set) so the desktop can show its
  icon. Deleting them is safe: devusher writes them again on the next run. It also rewrites an
  edited `devusher.desktop` on the next run unless its first comment line is removed.
- A `.git` directory or file inside a subdirectory (a nested repository or a submodule) counts as a
  repository root and stops the search for `devusher.json` in parent directories there; pass the
  path explicitly (or use `-c`) to use a config above it.
