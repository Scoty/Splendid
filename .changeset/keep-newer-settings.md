---
'splendid': patch
---

Going back to an older build (a rollback, or installing an earlier one) no longer loses the
settings it doesn't have. It runs on its own defaults for them and keeps them in the settings
file, so the newer build finds them again. A setting changed in the older build is saved as
changed.
