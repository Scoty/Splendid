---
'splendid': patch
---

- Only one Splendid runs once it is Home again. Opening Splendid's tile while LG's Home was in use
  (after holding Home) started it as an ordinary app, and that copy stayed in memory behind Home
  after Splendid took Home back. The safety net now closes it, cleanly, through webOS; when it is
  the app on screen, Home is brought to the front first.
