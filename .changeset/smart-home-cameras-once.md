---
'splendid': patch
---

- Home looks up which Smart Home cameras to take snapshots of once a second while something shows
  them, not on every pass of its loop (up to 30 a second) and not at all while hidden. Each look
  filters and sorts every Home Assistant entity.
