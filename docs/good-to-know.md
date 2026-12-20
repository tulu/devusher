# Good to know

[← Documentation](README.md)

- When a service stops answering, its tab is replaced by the "not loaded" page, so unsaved page
  state (a half-filled form, for example) is lost. The tab reloads by itself when the service is
  back.
- Links that open a new window (`target="_blank"`) are ignored; devusher has a single window.
- The address bar is display only: devusher never navigates to a URL you type.
- Cookies with an expiry date are kept between runs.
