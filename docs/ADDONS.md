# Add-ons

Everything in Splendid that costs time, network or memory and that someone might not use is an
add-on: it can be switched off in Settings › System › Add-ons, and then Splendid does not start,
poll, connect or draw it. The goal is speed: a TV that only needs apps and a clock gets a launcher
that does only that.

## Built-in add-ons

| Id                  | Name              | What it brings                            | What it costs                                  | Default |
| ------------------- | ----------------- | ----------------------------------------- | ---------------------------------------------- | ------- |
| `video-wallpaper`   | Video wallpapers  | Aerial videos behind Home                 | The video decoder and network                  | on      |
| `smart-home`        | Home Assistant    | Smart Home tab, heating, air, widgets     | A live connection                              | on      |
| `continue-watching` | Continue watching | Unfinished titles from your apps, on Home | Notes the app in front every 5 s (root helper) | on      |
| `jellyfin`          | Jellyfin          | Rows, libraries and playback              | Network on refresh                             | on      |
| `plex`              | Plex              | Rows, libraries and playback              | Network on refresh                             | on      |
| `weather`           | Weather           | Forecast widget and headline              | Network every 15 min                           | on      |
| `telemetry`         | TV status         | CPU, memory, temperature, panel hours     | Counters every 5 s                             | on      |
| `hdmi`              | HDMI input        | Live preview tile of an HDMI input        | Checks HDMI signals                            | on      |
| `crypto`            | Crypto prices     | Price widget with charts                  | Network every 30 s                             | off     |

How it works (`src/addons.rs`):

- `preferences.addons` maps an id to on/off; an id that is not there uses the add-on's default, so
  a new add-on starts in its default state on existing installs.
- `State::addon_on(addon)` is the one question every subsystem asks. It is false for every add-on
  during a **safe start** (the safety net's answer to a crash loop; see
  [SAFETY-NET.md](SAFETY-NET.md)), so a bad add-on cannot keep Splendid from starting.
- **Continue watching** (`src/continue_watching.rs`, `helper/src/played.rs`,
  `helper/src/youtube.rs`): the Home row under Favorites shows the unfinished titles of the
  Favorites app in focus, at most three, in that app's own order (watched last first), and goes
  for an app that says nothing about them. It shows only while that app's tile has focus, or focus
  is in the rows under Favorites (the row itself first, so Down reaches its titles and Home does
  not move under the remote); up on the top bar or the widgets it goes. It follows the remote at
  once and the pointer once it rests on a tile for 0.3 s (passing over tiles on the way down to
  the row changes nothing); in the row, Up goes back to that app. Jellyfin and Plex give their servers' unfinished titles;
  Litefin (a Jellyfin app) shows the Jellyfin server's and opens them in Litefin on that title (by
  TMDB id; a title without one keeps Splendid's page). The launch also carries the episode's or
  film's own server id with `play`, so a Litefin that takes `itemId` plays it from where it
  stopped; older Litefin versions ignore it and open the title's page. YouTube's come from the
  TV's own YouTube app, which the root helper follows the way a linked phone does (YouTube's
  "lounge", found through DIAL on the TV, no Google account); videos only this TV saw drop out
  after 30 days. YouTube plays no Short while a phone is linked and asks to disconnect it: after
  Disconnect the helper stays away, and notes no videos, until YouTube has been out of the front
  for a minute and is opened again.
  Netflix, Prime Video, Disney+, Max, SkyShowtime, Apple TV, GeForce NOW and other apps share
  nothing, so they get no row. With the add-on off the helper records nothing
  (`inbox/played-off`).
  While it is on, Jellyfin's Resume and Plex's On Deck rows are folded into it. Litefin keeps its
  list on the Jellyfin server and shares it with no other app, so Splendid reads it from the
  server: Settings › Media › Continue watching › Your Jellyfin server signs in with Quick Connect
  (the same sign-in as Stacks, but it adds no rows to Home) and signs out again. Settings › Media
  › Continue watching also offers an optional YouTube sign-in (`src/youtube_account.rs`): the
  account's watch history from every device, read the way the TV's YouTube app reads it (a
  google.com/device code; the app's OAuth client is read from youtube.com/tv at sign-in and is
  never in this repository). It is unofficial and can stop working; signed out, nothing changes.
- Switching one off stops its work at once: Home Assistant pauses its connection, the weather and
  price workers stop polling, rows from a switched-off media source disappear, widgets of a
  switched-off add-on cannot be placed, and video wallpapers fall back to a photo.

Playback options for the Jellyfin add-on (player, skipping, ratings) are in
Settings › Media › Playback.

The Home Assistant add-on's tab groups what it finds into panels (`src/smart_panels.rs`), built
once per state update from the entities and the device registry:

- **Heating**: one card per `climate` entity (named after its area when the area has one), with
  the device's humidity, heating power and window sensors; the heating integration's buttons
  (Boost, Resume schedules, Turn off all) as a row; an EMS-ESP boiler (`boiler_*`: flow, burner,
  hot water). OK opens a room: Up/Down set the target, OK goes back to the schedule (or off).
- **Air**: a device with a PM2.5, PM10, CO₂ or VOC sensor, with its purifier fan and humidifier.
  OK switches the purifier; hold, then Up/Down, changes its mode.
- **Around the house**: vacuums (OK starts cleaning or sends it home), Home Connect washers and
  dryers (`*_operation_state`: progress and time left), the internet connection (a router's
  speed sensors).

What a panel shows leaves the Devices grid of the recommended set. The only service calls are
`smart_home::callable`: switches and lights on/off, covers, scenes and scripts, climate target and
mode, fan and humidifier modes, vacuum start/pause/home and button press. The **Home climate**
widget shows the rooms, the air and the boiler on Home.

## Players (downloaded add-ons)

The two players are separate webOS apps, because webOS installs one app per package: Splendid
Player (`uk.scoty.splendid.player`, native, GPL-3.0, based on JellyRust) and the web player
(`uk.scoty.splendid.webplayer`, HTML/JS). Splendid installs only itself; the players are
downloaded when wanted, from Settings › System › Add-ons › Players or the first time a title needs
one (that title's row opens there, focused: one OK installs it).

- **Catalog.** The release build writes `packages.json` into Splendid's package
  (`tools/catalog.mjs`): each player's version, size, URL and SHA-256. Splendid Player comes from
  its own `player-v*` release (pinned in `player/release.json`, with its source beside it); the
  web player from the same `v*` release as the launcher.
- **Install.** As root, the helper from Splendid's own package (`helper/src/packages.rs`) downloads
  over HTTPS from `https://github.com/Scoty/Splendid/releases/download/` only, refuses any file
  whose size or SHA-256 differs, installs it with appinstalld and records it. Progress goes to
  `/var/run/splendid/packages.json`, which Settings reads once a second while it runs. One install
  at a time.
- **Updates.** When a new Splendid build has run healthy for 90 s, the supervisor brings installed
  players to that build's versions.
- **Removal.** OK twice on an installed player removes it. Removing Splendid removes the players it
  installed (`splendidctl uninstall --purge`, the uninstall reaper and the boot hook).
- **Without root** nothing is downloaded: the rows say to install the players from the Homebrew
  Channel, where Splendid's feed lists both.

`splendidctl package list | install ID | remove ID | sync` does the same over SSH.

## Moved out: Moonlight

Moonlight game streaming and the Steam library, which Luma had built in, are out of the launcher.
The code is kept, uncompiled, in [addons/moonlight](../addons/moonlight) for its return as an
external add-on.

## External add-ons (design)

Not implemented yet. This is the contract external add-ons, starting with Moonlight, will use. It
keeps the launcher fast: an add-on is a **separate webOS app**, so it never runs inside Splendid's
process or slows its frame loop.

- **Discovery.** An installed app declares itself an add-on in its `appinfo.json`:

  ```json
  {
    "id": "uk.scoty.splendid.moonlight",
    "splendidAddon": {
      "api": 1,
      "name": "Moonlight",
      "summary": "Stream PC games",
      "cost": "Network on refresh",
      "rows": true,
      "settings": true
    }
  }
  ```

  Splendid reads it from SAM's app list (which it already loads) and lists the add-on beside the
  built-in ones, off until switched on.

- **Rows.** A `rows` add-on writes `rows.json` (titles, cards with an image path, a launch target
  per card) to its own data folder, refreshed when it likes. Splendid reads the file when Home
  shows and draws the cards itself, in its own style and at its own frame rate. Opening a card
  launches the add-on with that card's parameters. The file format follows `StackItem`.
- **Settings.** A `settings` add-on gets a row in Settings › System › Add-ons that launches it with
  `{"splendid": 1, "show": "settings", "accent": …}`, so its own screen can follow the accent.
- **Return.** An add-on returns to Splendid by launching `uk.scoty.splendid` with
  `{"addonClosed": "<id>"}`.
- **Safety.** Splendid never runs add-on code and only reads its data files; a broken file is
  ignored and logged. Safe start hides external add-ons too.
