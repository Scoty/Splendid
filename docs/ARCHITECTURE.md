# Architecture

```
                         ┌───────────────────────────── LG webOS TV ─────────────────────────────┐
 Homebrew Channel ──▶ boot hook (tv/boot.sh) ──▶ splendid-helper supervise (root)                 │
                         │                         │  takeover · crash policy · LKG · gestures    │
                         │                         │  status.json / telemetry.json · agent ───────┼──▶ splendid-server (Docker)
                         │                         ▼                                              │       ▲
                         │   SAM ──▶ splendid (launcher, Rust + SDL2 + GLES2) ──heartbeat──┘      │       │ browser
                         │            │ launch params                                           │
                         │            ├──▶ uk.scoty.splendid.player (Splendid Player, GPL)        │
                         │            ├──▶ uk.scoty.splendid.webplayer (web player, HTML/JS)       │
                         │            └──▶ uk.scoty.splendid.aerials (web)                        │
                         └────────────────────────────────────────────────────────────────────────┘
```

## Pieces

| Path              | Crate / app          | Licence          | What it is                                                                                                                                                                                           |
| ----------------- | -------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/`            | `splendid`           | MIT              | The launcher. Rust 2024, SDL2 (SDL-webOS), OpenGL ES 2 with a draw-list renderer: `State` → `view::scene` → `Renderer`. Text and icons are vector meshes (`vector-geometry`, `tools/vector-assets`). |
| `helper/`         | `splendid-helper`    | MIT              | Root helper: Home takeover, the safety-net supervisor, TV telemetry, the remote agent, `splendidctl`'s backend.                                                                                      |
| `protocol/`       | `splendid-protocol`  | MIT              | Messages between the TV agent and the server; telemetry parsers shared by the helper and the launcher.                                                                                               |
| `server/`         | `splendid-server`    | MIT              | Remote debugging and control server (axum), with its web page and Docker image; its MQTT bridge (`bridge.rs`, `mqtt.rs`) puts every TV in Home Assistant.                                            |
| `tv/`             | shell                | MIT              | Boot hook, `splendidctl` (with a pure-shell emergency restore), wake helper.                                                                                                                         |
| `extras/player/`  | web app              | MIT              | The web player: Jellyfin, Plex, YouTube and music on every supported webOS, with Skip Intro (`skip.js`).                                                                                             |
| `extras/aerials/` | web app              | MIT              | Full-screen aerial videos.                                                                                                                                                                           |
| `player/`         | patches on JellyRust | GPL-3.0-or-later | Splendid Player, a separate native app (see [player/README.md](../player/README.md)).                                                                                                                |
| `native/`         | C/C++                | see notices      | Hardware video helpers for wallpapers and the desktop preview player.                                                                                                                                |
| `addons/`         | –                    | MIT              | Code of add-ons that left the launcher (Moonlight), kept for their return.                                                                                                                           |

## Launcher

- **Frame loop** (`src/main.rs`): SDL events → `State` (pure state machine, `src/state.rs`) →
  `Effect`s → workers (`platform`, `jellyfin`, `plex`, `smart_home`, `weather_service`, player
  backend) → responses back into `State`. Rendering builds a `Scene` (`src/view.rs` and the
  `*_view.rs` files) and draws it. Every network or disk call runs off the UI thread. Pictures
  decode on the renderer's worker threads (clip stills, their frost and camera snapshots on the
  still loader, covers on the poster threads); a frame waits at most 100 ms for one already
  decoding, then goes on without it and redraws when it is in. Work that holds the UI thread for
  250 ms or more is logged (`Splendid UI thread: …` in `launcher.log`).
- **Calm motion.** Opacity and transform only, eased, nothing that loops while idle; the loop
  sleeps when nothing moves (`wait_event_timeout`).
- **Add-ons** (`src/addons.rs`): see [ADDONS.md](ADDONS.md).
- **Safety link** (`src/safety_link.rs`): heartbeat, safe start, the supervisor's status and
  telemetry, requests to the supervisor.
- **Settings** (`src/settings_hub.rs`, `src/tvos_settings_view.rs`): the first list is Home
  screen, Wallpaper, Appearance, Media, Inputs, Smart Home, TV and System (`SECTION_ORDER`). Home
  screen, Media, TV and System are menus whose rows open pages; Widgets and Stacks are sections
  that open from a menu row (`settings_hub::parent`), and Back returns to that row. A page of
  plain settings is drawn from the shared schema (`protocol/src/settings.rs`, `home_care::TvPage`),
  which also names each page's section for the server page. Setting ids and the preferences they
  are stored in never change when a setting moves to another page.
- **TV controls** (`src/tv_controls.rs`): settings and power actions over luna, root actions via
  the Homebrew Channel's elevated `exec`, shown under Settings › TV (Picture and sound, Power,
  Screen care). The Service menu page (Settings › System; `src/service_menu.rs`; schema
  page `service-menu`) launches `com.webos.app.factorywin` with `irKey` `inStart` or `ezAdjust`
  and switches LG's `svcMenuFlag`. Both wait for the `service_menu` preference
  (`settings::needs`/`held_back`), checked by the launcher and by the agent before anything
  reaches the TV; each open is a confirmed action besides.
- **Home and apps** (`src/home_care.rs`, `src/tv_apps.rs`): the apps-in-memory panel, removing
  apps, the remote's battery, pixel shift, the screen-saver hand-off and the idle power-off. Ready
  apps (the last apps used, kept loaded in place of LG's preload list) are the root helper's
  (`helper/src/warmup.rs`); the launcher only writes the choice to `inbox/warmup`.
- **Remote buttons** (`src/remote_buttons.rs`): what the Magic Remote's app buttons, Guide, Home
  Hub and ? open, kept as preferences (`remote_keys`). The root helper carries them out in LG's
  own settings and keeps them there (`helper/src/remote_keys.rs`); the launcher reads how that
  went from `/var/run/splendid/remote-keys.json` while the page is open.
- **Privacy** (`src/privacy.rs`): which kinds of collection to keep off (`privacy` preferences);
  the root helper keeps them off (`helper/src/privacy.rs`, rules in
  `protocol/src/settings/privacy.rs`) and says how it went in `/var/run/splendid/privacy.json`.
  The ad blocker (`privacy.blocker`) is the helper's too (`helper/src/adblock.rs`): a table of
  blocked names bind-mounted over `/etc/hosts`, its state in `/var/run/splendid/adblock.json`.
- **Unwanted apps** (`src/unwanted.rs`, the setup step `Step::Unwanted` and the Privacy page's
  "Found on this TV"): store apps carrying an SDK that sells the TV's connection or mines crypto.
  The rules are `protocol/src/unwanted.rs`; the root helper looks, removes what the launcher asks
  for in `inbox/unwanted`, and with "Block unwanted apps" (`privacy.block_unwanted`, on by
  default) removes such an app as it installs (`helper/src/unwanted.rs`). What it found is in
  `/var/run/splendid/unwanted.json`.
- **Game** (`src/game.rs`; schema page `game`): what the HDMI input in front sends (`game.now`,
  read as root in `protocol/src/settings/tv.rs`, holding `utp.extinputs/bind` for at most 3 s)
  and LG's Game Optimizer settings act on the input on screen, so only the server page shows
  them; the launcher never reads them. Game Optimizer for Moonlight is the helper's
  (`helper/src/game.rs`), journalled in `/var/lib/splendid/game.json`.
- **Screensavers** (`src/screensaver.rs`, drawn by `src/saver.rs`): after
  `screensaver_minutes` on a quiet Home the interface clears away and, unless the style is the
  wallpaper, a drawn saver fades in over everything at 30 frames a second. Each style is a pure
  function of the time since it started and a seed (no state between frames), so the Settings
  preview draws the same one in miniature. LG's own screen saver is never held back: it takes
  over at the TV's Start-after time (`State::saver_minutes`), over a drawn saver too, so
  Splendid's shows only while its own time is shorter. The video stops under a drawn saver.
  Lines are `Draw::Segment` (a capsule at any angle, optionally glowing).
- **Ambient light** (`src/ambient.rs`; schema page `ambient`, `protocol/src/settings/ambient.rs`):
  PicCap's and Hue Sync's services, asked as root only when their app folders exist (asking
  starts them), Hue Sync as its own app id (`luna-send -a com.lighting.huesync`). Read in a root
  shell of its own, and in the launcher only while its page is open, on a second platform worker:
  starting Hue Sync is sent up to three times, 3 s apart, until it streams.
- **Screen time** (`src/screen_time.rs`; schema page `screen-time`, preferences `screen_time`):
  the limits are preferences; the helper keeps them (`helper/src/screen_time.rs`), counting from
  the watch-time record (`helper/src/watch.rs`), and publishes today's time in
  `/var/run/splendid/screen-time.json`, which the page reads every 2 s while it is open. Lists of
  choices (a limit, an app) open in the generic picker (`SettingsLevel::Pick(id)`,
  `pick_view.rs`), which Remote buttons uses too. Turning the limits on turns Record watch time
  on (`settings::implied`), on the TV and from the server page alike.
- **Playback** (`src/playback.rs`, `src/ratings.rs`): player choice and skip choices sent as launch
  parameters; MDBList ratings for title pages.

## The TV side of the safety net and remote

`splendid-helper` runs as root under the boot hook. One supervisor process owns the takeover, the
launcher's health, the gestures and the agent; everything it does is driven by files in
`/var/run/splendid` and `/var/lib/splendid` so the launcher and `splendidctl` can ask without
privileges of their own. Started as an app, the launcher runs jailed, not as root. As Home it does
run as root: webOS starts a native app under LG Home's id as root with no jailer. So it opens the
files it writes in folders others can write (the inbox, its logs) without following links, and
bounds the pictures it decodes. Details: [SAFETY-NET.md](SAFETY-NET.md). The agent
connects out to the server ([REMOTE.md](REMOTE.md)). Home Assistant reaches the TVs through the
server, never directly: the server's MQTT bridge turns each TV's settings schema, telemetry and
Metrics read into MQTT discovery, and Home Assistant's commands into the agent's typed commands.

## Players

Splendid opens a title in one of two players, both following the launcher's accent:

- **Splendid Player** (native, GPL, separate app) for Jellyfin: LG's media pipeline in
  buffer-feed mode (Dolby Vision, HDR10, Atmos, passthrough), its own sign-in, deep link from
  Splendid.
- **Web player** (HTML/JS) for everything else and as the fallback: the TV's video element, HLS
  from the server. This is the compatibility layer: it runs on any supported webOS.

Both implement the same skip rules (Litefin's): Media Segments → Intro Skipper's older endpoints →
chapter names, per-type off / ask / automatic.

## Supported TVs

webOS 10/25 and 11/26 get everything; webOS 6–9 run Splendid as an app (no Home takeover, which
needs SAM's `releaseBlockSystemApp`); webOS 5 and older are not supported. The launcher targets
`armv7-unknown-linux-gnueabi` (soft-float ABI, tuned for cortex-a7 with NEON); see
[development.md](../development.md).

## Research

The research behind these choices, with sources: [research/luma.md](research/luma.md) (the base,
its licences and the takeover), [research/glasshouse.md](research/glasshouse.md) (recovery and TV
controls), [research/player.md](research/player.md) (JellyRust, Litefin, Intro Skipper, MDBList),
[research/unwanted-apps.md](research/unwanted-apps.md) (proxy and mining SDKs in TV apps).
