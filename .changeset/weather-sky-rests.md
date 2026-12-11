---
'splendid': patch
---

- The weather sky on Home (and on the weather page) now moves for a minute after the last key, then
  rests until the next one. A Home left on screen no longer redraws the whole picture 30 times a
  second for it: on a G5 that was about a tenth of a core all day. When it moves again it carries on
  from where it stopped.
