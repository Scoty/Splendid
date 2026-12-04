# Moonlight add-on (planned)

Splendid ships without game streaming. Luma's Moonlight integration (Sunshine/Apollo pairing,
Games stacks with Steam artwork, the game card and the gamepad "close game" watcher) was removed
from the launcher and kept here, **not compiled**, as the starting point for a future add-on.

- `archived/moonlight.rs`, `steam.rs`, `game.rs`, `game_view.rs`, `pad_watch.rs`: the original
  code (MIT, Luma contributors), unchanged except for the Splendid rename.
- Moonlight itself is GPL-3.0 and is a separate app (`com.limelight.webos`); Luma only paired with
  the PC and launched it. The add-on should keep that arm's-length shape.
- Its logo was not licensed for reuse and has been removed.

When the external add-on protocol lands (see `docs/ADDONS.md`), this becomes an out-of-process
add-on that contributes a "Games" stack and a settings page, and can be disabled entirely.
