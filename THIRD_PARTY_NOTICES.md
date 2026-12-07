# Third-party notices

Splendid is MIT-licensed ([LICENSE](LICENSE)). It includes, or is derived from, the works below.
Each is used under its own licence; this file and the licence texts it points to travel inside the
`.ipk`.

## Projects Splendid is built on

| Project                                                                                                                                           | Licence | What Splendid uses                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Text                                                                        |
| ------------------------------------------------------------------------------------------------------------------------------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| [Luma](https://github.com/funnymataleao/luma-webos-launcher) (Luma contributors)                                                                  | MIT     | The launcher it is built from: renderer, UI, design, web player, Aerials, build tooling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | [licenses/LUMA-MIT.txt](licenses/LUMA-MIT.txt)                              |
| [lg-luma](https://github.com/ecklf/lg-luma) (ecklf and contributors)                                                                              | MIT     | Luma's origin; the Home-takeover method in `helper/src/home.rs` and the fake-TV test design are ported from its `tv-helper`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | [licenses/LUMA-MIT.txt](licenses/LUMA-MIT.txt) (same copyright holder line) |
| [GlassHouse](https://github.com/rorygallagher2024/glasshouse) (Rory Gallagher)                                                                    | MIT     | Ideas for the safety net (failsafe flag, boot-attempt counting, suspend-aware watchdog), the TV controls, the Metrics screen, the remote buttons, the privacy switches (which settings, consent flags and agreement rules) the ad blocker (its list of LG's ad and tracking servers and how the hosts file is mounted), the Game tab (Game Optimizer keys, reading the frame rate through the input pipeline) and the screensavers (the Clock, Starfield, Bokeh, Tesseract, Filament and Rain designs, and its rules for savers on OLED panels), re-implemented in Rust; the remote key codes and TV file formats it verified; HDMI status samples from an LG C4 as test data (`protocol/tests/fixtures/hdmi20-c4/`) | [licenses/GLASSHOUSE-MIT.txt](licenses/GLASSHOUSE-MIT.txt)                  |
| [Litefin](https://github.com/MoazSalem/litefin)                                                                                                   | MPL-2.0 | Behaviour only (how Skip Intro and MDBList ratings work), re-implemented from the public APIs; no code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | –                                                                           |
| [Intro Skipper](https://github.com/intro-skipper/intro-skipper), [MDBList Ratings](https://github.com/Druidblack/Jellyfin.Plugin.MDBList_Ratings) | GPL-3.0 | Their HTTP APIs only (server plugins Splendid talks to); no code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | –                                                                           |

**Splendid Player** (`player/`, app `uk.scoty.splendid.player`) is a separate program: a modified
[JellyRust](https://github.com/mac-lucky/jellyrust) by macluckylab, **GPL-3.0-or-later**
([player/LICENSE](player/LICENSE)), with JellyRust's own third-party notices (FFmpeg LGPL and
others) inside its tree. The launcher does not link to it; it starts it with launch parameters.

## Bundled with the launcher

| Component                                                                                                                | Licence                                         | Notice                                                               |
| ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- | -------------------------------------------------------------------- |
| [SDL-webOS](https://github.com/webosbrew/SDL-webOS) 2.30.12 (`lib/libSDL2-2.0.so.0`)                                     | zlib                                            | [assets/licenses/sdl2.txt](assets/licenses/sdl2.txt)                 |
| [Lucide](https://lucide.dev) interface icons (`assets/ui-icons/`)                                                        | ISC                                             | [assets/licenses/lucide.txt](assets/licenses/lucide.txt)             |
| [Simple Icons](https://simpleicons.org) logos where marked in [assets.md](assets.md)                                     | CC0                                             | [assets/licenses/simple-icons.txt](assets/licenses/simple-icons.txt) |
| Fonts in `assets/fonts/` (Inter, Manrope, Nunito, Archivo, Fraunces, Unbounded, Noto Sans and the rest of the catalogue) | SIL Open Font License 1.1                       | One `*-OFL.txt` beside each font                                     |
| Wallpaper photos (Unsplash; Yosemite by David Iliff, CC BY-SA 3.0)                                                       | As listed                                       | [assets.md](assets.md)                                               |
| App and service logos                                                                                                    | Their owners' marks, shown to identify the apps | [assets.md](assets.md)                                               |
| Rust crates (197, all permissive: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, CDLA-Permissive-2.0)                     | As listed                                       | [licenses/CRATES.md](licenses/CRATES.md) (`node tools/notices.mjs`)  |

## Data and services

- Weather data by [Open-Meteo](https://open-meteo.com/), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Ratings come from the MDBList Ratings plugin on the user's own Jellyfin server, which gets them
  from [MDBList](https://mdblist.com). Rating providers' names are their owners' marks.
- Aerial videos are streamed from Apple's and Amazon's public screensaver catalogues and are not
  redistributed; the bundled stills are first frames used while a video starts, as in Luma.

## Known open item

`native/smp/vendor/` (the Starfish media bridge used by hardware video wallpapers: `smp_api.cpp`,
`smp_player.c`, `smp_payload.c`, `pacer.c`, `json_scan.c`, `strbuf.c`) came with Luma, which
distributes it under its MIT licence, but the files carry no licence header or note of their
origin. Splendid ships them under Luma's licence until their origin is confirmed or they are
rewritten against the platform API.

## Trademarks

LG, webOS, Jellyfin, Plex, Home Assistant, Apple, Amazon, IMDb, Rotten Tomatoes, Metacritic,
Letterboxd, Trakt, TMDB and every other product name and logo shown belong to their owners.
Splendid is not affiliated with or endorsed by any of them. "JellyRust" and its artwork are
reserved by its author; Splendid Player uses its own name and artwork.
