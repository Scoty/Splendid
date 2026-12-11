---
'splendid': patch
---

- The safety net looks for Splendid's launchers once a second by what each process runs, instead of
  reading every process's command line up to five times a second. On a TV with a few hundred
  processes that was most of the helper's 1-2 % of a core.
