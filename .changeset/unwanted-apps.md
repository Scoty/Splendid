---
'splendid': minor
---

- Unwanted apps: Splendid looks for store apps that carry an SDK which sells the TV's internet
  connection (Bright Data, Massive, Honeygain) or mines crypto, by their service ids and
  manifests. The setup has a new step that lists them, says whether they run now and how much
  memory they hold, and removes one (or all) after a second OK, through LG's own installer.
  Settings › System › Privacy › Found on this TV opens the same check.
- Settings › System › Privacy › Block unwanted apps (on by default, also on the server page's
  Settings tab): such an app is removed as soon as it installs, with a notice. Apps already
  installed are only reported. LG's system apps, the Homebrew Channel and Splendid are never
  looked at or removed. Needs root.
