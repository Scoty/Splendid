---
'splendid': patch
---

- Switching the TV on no longer leaves a black screen where Home should be. webOS hides Home's
  window at standby, and a TV still switching on (a G5 with Always Ready) dropped Splendid's
  request to show it again. The safety net now asks again each second while the window stays
  hidden, and starts Splendid again if it has not shown 6 seconds after the TV asked for Home.
