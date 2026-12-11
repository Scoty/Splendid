---
'splendid': patch
---

- A video wallpaper no longer turns black when its clip stops: the clip's picture stays until the
  video really plays (frames keep coming, not one), and comes back at once when the frames stop,
  the TV's decoder fails or takes the video back, or the stream ends early. A failed clip is
  tried again after 12 s, then a minute; after a third failure its picture stays until the clip
  changes or Splendid comes back to the front. Each clip's failure is said once in the launcher
  log.
