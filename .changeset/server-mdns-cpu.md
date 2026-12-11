---
'splendid': patch
---

- Splendid server no longer holds a CPU core on a NAS: it announces itself only on the IPv4
  network TVs look on, not on Docker's bridges or IPv6, and no longer probes its own name, which
  with several addresses on one port could rename it in an endless loop.
