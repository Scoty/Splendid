---
'splendid': patch
---

- Splendid starts faster. The shaders the TV compiled are kept and reused at the next start, the
  wallpaper decodes once, in the background while the window opens, instead of twice before the
  first frame, and the font metrics load alongside.
- UI sound opens once Home is up, only while UI sounds are on, and closes while an app is in front:
  an open sound device kept three threads busy behind every app.
