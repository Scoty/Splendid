---
'splendid': patch
---

- The Home Assistant setup step and the Smart Home Connect page show "Searching for Home
  Assistant…" with a spinner while they look, and say so when nothing was found, pointing to
  the address field. The search starts as the setup opens, asks often for its first seconds and
  also tries homeassistant.local:8123 directly, so a server is usually listed within seconds. It
  runs only while one of these pages needs it.
- A server announced under a name the TV can't look up (such as a NAS's .local name) is listed
  by its IP address instead, so the TV can finish the sign-in.
- The phone sign-in QR code keeps answering for as long as it shows (now 10 minutes), keeps its
  port when you select New QR code, and a phone back from an earlier QR code is told to scan the
  new one.
- A failed sign-in says why on the TV and the phone (Home Assistant's own reason, the TV can't
  find or reach the server, or the code was from an earlier QR code), and launcher.log records
  it without codes or tokens.
