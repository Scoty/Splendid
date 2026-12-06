---
'splendid': patch
---

- Updates leave nothing of the old build running. The old launcher ends by itself once another
  app is in front, so the next Home press opens the new build, and once the new build has run
  healthy the safety net restarts on its new helper. Updating no longer needs a reboot or
  `splendid-helper enable` to take full effect.
- Fixed the Home key not bringing Splendid back after an update. A heartbeat file left by
  Splendid opened as an app could not be replaced by Home, so the safety net stopped passing the
  Home key on and could not tell a hung launcher until the TV restarted.
- A restarted safety net no longer leaves its old Home registration running beside the new one.
