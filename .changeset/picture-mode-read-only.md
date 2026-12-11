---
'splendid': patch
---

- Settings › System › TV controls no longer offers a picture mode: it stepped through a fixed list
  of LG's mode ids that missed the modes your TV has for the picture on screen (HDR and Dolby
  Vision have their own) and the ones you saved. Home's TV settings button opens LG's own picture
  settings, which know them. The server page and Home Assistant read out the mode in use by name
  (a sensor in Home Assistant; the old picture mode list goes away).
