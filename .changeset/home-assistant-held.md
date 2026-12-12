---
'splendid': patch
---

- Home Assistant changes reach the screen only while something shows them (its tab, Settings, an
  open camera or entity, Home with a Smart Home widget), and then at most once a second. A busy
  house (power meters, sensors) no longer rebuilds every panel and redraws the screen several
  times a second behind Apps or another app.
