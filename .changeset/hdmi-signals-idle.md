---
'splendid': patch
---

- Home asks the TV which inputs carry a picture every 4 seconds only while it is in use. After a
  minute without a key it asks every 30 seconds, and not at all under LG's or Splendid's screen
  saver or when no HDMI input is set to Auto. Each ask starts a root shell and a `luna-send`
  through the Homebrew Channel, which an idle Home did 15 times a minute all day.
