---
'splendid': patch
---

- Settings no longer freezes for a moment while a wallpaper picture is still being prepared: the
  screen waits a tenth of a second for it at most, then goes on and shows the picture as soon as
  it is ready. The frosted glass and the clip pictures in the Wallpaper and Stacks previews are
  prepared in the background too, never while the screen waits. Anything that still holds the
  screen for a quarter of a second or more is noted in the launcher log, with the page it was on.
