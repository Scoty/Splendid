---
'splendid': patch
---

- When LG's own screen saver (or the screen switched off) comes over Splendid, Splendid stops
  drawing under it: its own screen saver ends, the video wallpaper and the Settings pictures stop,
  and Home is back as it was when LG's saver goes. LG's saver does not hide Splendid's window, so
  until now a starfield went on running under it (about 8 % of one core on a G5). Once LG's
  screen-saver time has passed while Splendid still draws, Splendid asks the TV every 30 seconds
  whether LG's saver is on.
