---
'splendid': patch
---

- Restart TV (Settings › System › TV controls, and the remote page's Reboot) comes back on
  Splendid's Home, whatever the TV opens first after a restart, and a restart no longer counts as
  a failed start (two in a row could put Splendid in safe mode with LG Home). If taking over Home
  fails while the TV is still starting up, Splendid tries again 30 seconds, then 1, 2 and 4
  minutes later instead of leaving LG Home for the whole day; holding Home, safe mode and the
  other ways back to LG Home stop those tries. The supervisor log now says what was in front at
  boot.
