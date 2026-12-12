# Splendid

**A fast, calm home screen for LG webOS TVs.** Your apps, live video wallpapers, widgets, Jellyfin
and Plex, Home Assistant and a native player, in one remote-first launcher written in Rust and drawn
with OpenGL ES.

Splendid is built on [Luma](https://github.com/funnymataleao/luma-webos-launcher) and keeps its look
and its calm motion. On top of it come a safety net that makes it safe to use as the TV's real Home,
an add-on system, a TV status widget, TV controls, a remote debugging server and Splendid Player.

![Home](docs/screenshots/home.jpg)

## Features

**Home**

- Favorite apps and media rows ("stacks") from Jellyfin and Plex, each with a library page.
- **Continue watching for the app in focus**: move along Favorites and the row under them shows
  up to three unfinished titles of that app, in the app's own order (watched last first), only
  while that app is selected (or you are in the row). Litefin,
  Jellyfin, Plex and YouTube say what is unfinished; apps that do not (Netflix, GeForce NOW…) get
  no row. Litefin's titles come from your Jellyfin server once Splendid is signed in there
  (Settings › Media › Continue watching). Optionally sign in to YouTube to add what you watched
  on your other devices.
- Live video wallpapers (Apple and Amazon aerials, played in hardware) or photos.
- One accent colour or gradient across the launcher and both players; fonts and UI resolution.
- A short setup on first start: language, navigation sounds, greeting, clock, weather place, Home
  Assistant, your favorite apps, Splendid as Home and privacy. Run it again any time from
  Settings › System.
- A greeting, the clock, and widgets: weather (Open-Meteo), **TV status** (CPU, memory, SoC
  temperature, OLED panel hours, uptime, storage wear), Home Assistant, **Home climate** (rooms,
  heating and air), HDMI preview, crypto. Settings › System › TV status shows all of it, per
  core and with the last five minutes, plus clock, swap, app storage and Wi-Fi signal.
- **Smart Home tab** (Home Assistant): scenes, cameras and devices, plus **Heating** (each room's
  temperature, target, humidity, heating demand and open windows; set the target, back to the
  schedule; Tado-style Boost / Resume buttons; the boiler), **Air** (purifiers and air sensors:
  PM2.5, humidity, mode) and **Around the house** (vacuum, washer and dryer, the internet
  connection).

**Movies and series**

- Sign in with Quick Connect, a Plex link code or a QR code: no typing with the remote.
- Title pages with **MDBList ratings** (IMDb, Rotten Tomatoes, Metacritic, Letterboxd, Trakt and
  more) from the MDBList Ratings plugin on your Jellyfin server, and episode ratings.
- **Splendid Player**, a native Jellyfin player (Dolby Vision, HDR10, Atmos where the TV has them),
  or the web player on any TV.
- **Skip Intro and Skip Credits** the way Litefin does them: Media Segments, Intro Skipper and
  chapter names; recaps and previews too; ask, skip automatically or ignore, per type.

**Splendid as Home** (rooted webOS 10/25 and 11/26)

- Replaces LG's Home: the Home button and Back out of the last app land on Splendid (and power-on,
  when the TV's Home Auto Launch is on).
- A safety net under it: crash-loop detection, automatic rollback to the last build that worked,
  safe mode, and several ways back to LG's Home that work even when Splendid does not start. See
  [Switching back to LG](#switching-back-to-lg).

**Add-ons**

Video wallpapers, Home Assistant, Continue watching, Jellyfin, Plex, weather, TV status, crypto and
HDMI preview are add-ons: switch off what you do not use and Splendid stops starting, polling and drawing it.

![Add-ons](docs/screenshots/addons.jpg)

**TV controls** (from GlassHouse, in Splendid's style)

Settings › TV holds them by what they are for: **Picture and sound** (OLED light, energy saving,
sound output), **Power** (sleep timer, Quick Start+, screen off, restart and power off) and
**Screen care** (screen shift, logo luminance and panel hours). LG's ads and promotions and Smart
Tips are on its Privacy page, LG's screen saver is with Splendid's under Settings › Appearance ›
Screensaver, and blocking firmware updates is under Settings › System › Splendid as Home. The
picture mode is LG's own: Home's TV settings button opens LG's picture settings, which know this
TV's modes and the ones you saved; the server page and Home Assistant only read out the mode in
use.

Settings › System › **Service menu** opens LG's own service menus, In Start (diagnostics, power-on hours,
error logs, OLED panel care) and EZ Adjust (hardware and Tool Options), and switches LG's lock that
cuts the menu down. Changes made there can harm the TV, so it takes two confirmations: Allow
opening must be on (it is off until you turn it on), and each open asks once more, on the TV and
on the server page alike. LG then asks for its PIN, often 0413. Needs root.

**Home and apps** (also from GlassHouse)

- Back on Home lists the apps webOS keeps in memory, with how much each uses; OK closes one, or
  all of them.
- An app's menu (hold OK) can remove it from the TV. Splendid, the Homebrew Channel and LG's
  system apps are never offered.
- Inputs are named by the HDMI-CEC devices on them (a PlayStation 5, the devices behind a
  receiver), else by LG's own label, unless you rename them. A device that is off keeps the name
  it last gave, until another one shows up on that port. In Auto an input stays on Home while its
  device answers over HDMI-CEC, even asleep (a Fire TV Stick, a console in rest mode): choosing it
  wakes the device.
- The Magic Remote's battery after the date on Home: when low (default), always or never.
- Pixel shift: Home moves by 2 px every 2 minutes so nothing stays on the same OLED pixels.
- At the TV's own screen-saver time a playing video wallpaper stops and LG's screen saver starts
  (a playing video otherwise keeps it away). The next key brings Home and the video back.
- Turn the TV off after 1, 2 or 4 hours without the remote on Splendid, with a notice a minute
  before. It never turns off while another app or an input is in front.

**Remote buttons** (also from GlassHouse)

The Magic Remote's app buttons (Netflix, Prime Video, Disney+, LG Channels, Rakuten TV, Movies),
Guide, Home Hub and ? (pressed or held) can open Splendid, the input list, Live TV, an HDMI input
or any app on the TV, and all but ? can do nothing, under Settings › TV › Remote buttons or
from the server page. Splendid changes them in LG's own settings and puts LG's back when you
choose "As LG has it" or remove it. Needs root and webOS 11; a TV with the older key handling says
so and is left as it is.

**Privacy** (also from GlassHouse)

Settings › TV › Privacy keeps what LG collects off: viewing information (Live Plus and screen
content recognition), ad tracking, usage reports, and LG's log uploads, which its menus don't
show. LG turns some of these on again by itself, so Splendid checks after each switch-on and
hourly. The page shows what is on now. It never turns anything on: that is for LG's menus, where
the agreement is shown. Needs root.

Its ad blocker (off until switched on) answers LG's ad, tracking and screen-recognition servers
with nowhere, for every app, through the TV's hosts file. The file itself is never written:
Splendid's copy is mounted over it and taken off again when switched off or removed. LG's store,
updates and the servers that set the TV's clock are never blocked. Apps that use their own DNS
are not covered.

It also looks for unwanted apps: store apps that carry an SDK which sells the TV's internet
connection to other companies' customers (Bright Data, Massive, Honeygain) or mines crypto. LG
bans these SDKs, but copies already installed keep running in the background. The setup shows
what it found and removes an app only when you press OK twice; "Block unwanted apps" (on by
default, also on the server page) removes such an app as soon as it installs. LG's own apps are
never looked at. Needs root.

**Game** (also from GlassHouse)

The server page's Game tab shows what the HDMI input on screen sends (frame rate, VRR and its
range, ALLM, HDR, whether Game Optimizer is on) and changes LG's Game Optimizer for it while you
play: genre, Boost, VRR & G-Sync, FreeSync, ALLM, dark room mode, the stabilizers and AI Game
Sound. A change LG's own menu would grey out is refused. New in Splendid: Game Optimizer for
Moonlight (Settings › TV › Game, also on the server page) switches the picture to LG's Game
Optimizer while Moonlight streams and puts your picture mode back after. Needs root.

**Screensavers** (also from GlassHouse)

After the chosen minutes without the remote on Home (2 by default, before LG's own screen saver),
one of six screensavers drawn on black by Splendid itself fades in: Starfield unless you choose
Clock, Bokeh, Tesseract, Filament or Rain, a different one each time, or none (the interface just
clears away to the wallpaper). Like GlassHouse's they never stand still, start somewhere new each
time and turn their colours round the whole wheel every five minutes, to spare the OLED panel.
LG's own screen saver still takes over at the TV's own time, as it does over any app, which also
lets the TV look after the panel. Choose the style and its brightness under Settings › Appearance
› Screensaver, with a live preview, or from the server page. Any key ends it. They show only
while Splendid is on screen; LG's screen saver itself is left as it is.

**Ambient light** (also from GlassHouse)

Settings › TV › Ambient light, and the server page, switch lights that follow the picture on
and off: PicCap (the Homebrew Channel's screen capture for a Hyperion server) and LG's Philips Hue
Sync app, with Hue Sync's own settings (mode, intensity, brightness, background lights, starting
with the TV) and whether its bridge is connected. Starting Hue Sync is checked and sent again
until it streams, as its service often says yes without starting. An app that isn't installed is
never asked. Needs root.

**Screen time** (also from GlassHouse)

Settings › TV › Screen time, and the server page, set a daily limit for everything on screen,
a bedtime, and limits for up to three apps or inputs (live TV, an HDMI port). Five minutes before
a limit the TV says so; a minute after it, it switches off, turns the screen off, goes Home (for
an app) or only warns, as chosen. Switched back on while the limit still holds, the TV says so and
switches off again after 5 minutes, time enough to change the limit. Time is counted from Record
watch time, which turns on with the limits; the page shows today's time and what is left. Safe
mode (hold Home, press it five times) stops it. Needs root.

**Remote debugging**

A small server for a home server or NAS (Docker): every TV's health, logs, screen and safety net
on one page, with restart, roll back, remote keys and build installs; a **Metrics** tab like
GlassHouse's (per-core CPU, temperature, memory, network, storage and flash health, each HDMI
input's signal, the Magic Remote, watch time, system info, and 24 hours of charts); and every
setting of the TV's Settings. It can also put every TV in **Home Assistant** over MQTT (also from
GlassHouse): its settings, what is on screen, an app list to open, the remote's keys and battery,
and its health, through MQTT discovery, with TLS if you want it. See
[docs/REMOTE.md](docs/REMOTE.md).

![Server](docs/screenshots/server.jpg)

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/title-ratings.jpg" alt="Title page with MDBList ratings"></td>
    <td width="50%"><img src="docs/screenshots/playback.jpg" alt="Settings › Media › Playback"></td>
  </tr>
</table>

## Which TVs

| webOS                        | Splendid as an app | Splendid as Home | Splendid Player | Web player |
| ---------------------------- | ------------------ | ---------------- | --------------- | ---------- |
| 10 (webOS 25), 11 (webOS 26) | yes                | yes (root)       | yes             | yes        |
| 6 – 9 (2021 – 2024)          | yes                | no               | yes             | yes        |
| 5 and older                  | no                 | no               | –               | no         |

Home takeover needs SAM's `releaseBlockSystemApp`, which only webOS 10 and newer have; on older
TVs, Splendid runs as an app you open from LG's launcher. webOS 5 and older are not supported:
supporting them would cost speed on every TV. Root (via the Homebrew Channel) is needed for
Splendid as Home and for some TV controls; everything else works on developer-mode TVs too.

## Install

### Homebrew Channel

Add this repository in Homebrew Channel › Settings › Repositories, for this version:

```text
https://github.com/Scoty/Splendid/releases/download/v0.3.0/repo.json
```

or this one, to follow every release:

```text
https://github.com/Scoty/Splendid/releases/latest/download/repo.json
```

Install **Splendid**. On a rooted TV that is all: Splendid downloads its players itself when you
want them (Settings › System › Add-ons › Players, or the first time a title needs one). Without
root, install **Splendid Player** (Jellyfin in Dolby Vision, HDR10 and Atmos) and **Splendid Web
Player** (Plex, music and the fallback) from the same repository.

### LG Dev Manager

[LG Dev Manager](https://github.com/Scoty/lg-dev-manager)'s Splendid page installs any release, or
one of the dev builds made for every change to `main` (untested; to go back, install a release).

### Manual (IPK)

Download `uk.scoty.splendid_0.3.0_arm.ipk` from [Releases](../../releases) and install it with
[webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop), LG Dev Manager or
`ares-install`. On a rooted TV the players then come from Settings › System › Add-ons. Without
root, install the web player (`uk.scoty.splendid.webplayer`, same release) and Splendid Player
(its [own release](../../releases?q=player-v), with its source) the same way.

### Make Splendid your Home

Settings › System › Splendid as Home, then OK on **Splendid as Home** (press OK twice to
confirm). Splendid takes over at once and again after every boot. It needs root and webOS 10 or
newer.

## Switching back to LG

Every route leaves nothing behind: the takeover is a bind mount that disappears at reboot, and the
boot hook removes itself when Splendid is uninstalled.

| Want                                  | Do                                                                                                                                 |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| LG's Home for a moment                | Hold Home for 1.5 s, or Splendid as Home › Open LG Home now                                                                        |
| LG's Home for good                    | Settings › System › Splendid as Home, OK on Splendid as Home (Off)                                                                 |
| Splendid is broken and will not start | Press Home 5 times within 3 s: LG's Home, and Splendid in safe mode                                                                |
| Nothing reacts                        | Reboot twice in a row, or put a file named `SPLENDID_SAFE` on a USB stick                                                          |
| Over SSH                              | `splendidctl stock`, or `splendidctl emergency` (pure shell)                                                                       |
| Remove it all                         | Uninstall Splendid in the Homebrew Channel (`splendidctl uninstall --purge` also clears settings); the players it installed go too |

A build that crashes over and over is rolled back automatically to the last one that ran fine for
90 seconds. Details: [docs/SAFETY-NET.md](docs/SAFETY-NET.md).

## Build from source

Requirements: Rust 1.88+, Node 22+, pnpm 10, SDL2 (for the desktop preview).

```sh
pnpm install --frozen-lockfile
pnpm sdk                     # downloads the webOS NDK and runtime into .build/
export WEBOS_NDK="$PWD/.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot"
pnpm run package             # → dist/*.ipk, sha256sums, repo.json
```

Desktop preview with sample data (no TV needed): `pnpm assets && pnpm dev`. Tests: `pnpm test`.
Lint and format: `pnpm check`, `pnpm format`. The server: `cargo run -p splendid-server`.
Splendid Player: `sh player/fetch.sh && sh player/build.sh` ([player/README.md](player/README.md)).

More in [development.md](development.md), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
[docs/ADDONS.md](docs/ADDONS.md).

## Privacy

- No analytics, no accounts, no ads. The TV status widget and the remote server read the TV's own
  numbers and send them nowhere you did not set up.
- Watch time (for the server's Metrics) is off unless you turn on Settings › TV › Screen time
  › Record watch time. It stays on the TV, readable by root alone, and turning it off deletes it.
- Continue watching keeps its record on the TV: which apps were in front and when, and the YouTube
  videos this TV played (ids and positions). Titles and thumbnails come from YouTube's public pages;
  nothing is sent anywhere else. Switch the add-on off and nothing is recorded. The optional
  YouTube sign-in reads only your watch history; its token stays on the TV.
- Settings, favorites and tokens stay in a local JSON file on the TV. The remote server keeps TV
  tokens only as hashes.
- Home Assistant over MQTT is off unless you give the server a broker. Then your broker gets each
  TV's settings, what is on screen and its health, and keeps the last of each.
- No API keys are built in. Ratings come from your own Jellyfin server's plugin.
- Weather uses the location you choose, never IP geolocation.

## Credits and licences

Splendid is MIT ([LICENSE](LICENSE)). It is built on code from:

- [Luma](https://github.com/funnymataleao/luma-webos-launcher) by Luma contributors (MIT): the
  launcher, its design and the web player. Luma started from
  [ecklf/lg-luma](https://github.com/ecklf/lg-luma) (MIT), whose Home-takeover helper the safety
  net builds on.
- [GlassHouse](https://github.com/rorygallagher2024/glasshouse) by Rory Gallagher (MIT): the
  safety-net ideas and the TV controls (re-implemented).
- [JellyRust](https://github.com/mac-lucky/jellyrust) by macluckylab (GPL-3.0-or-later): Splendid
  Player, a separate app with its own licence ([player/](player/)).
- [Litefin](https://github.com/MoazSalem/litefin): how Skip Intro and MDBList ratings behave
  (re-implemented from the Jellyfin, Intro Skipper and MDBList Ratings APIs; no code).

Every licence and notice is in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

LG, webOS, Jellyfin, Plex, Home Assistant, IMDb, Rotten Tomatoes, Metacritic and every other name
or logo shown belong to their owners. Splendid is not affiliated with or endorsed by any of them.
