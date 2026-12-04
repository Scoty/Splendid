# Luma webOS launcher: research report for Splendid

Researched 2026-12-04 from a shallow clone of `https://github.com/funnymataleao/luma-webos-launcher`
(commit `40994fc144b5af481056d14e2fb93304aa1e2c82`, 2026-10-27, "README: link the case study",
app version **2.2.160**) and the case-study page `https://denisefremov.com/work/luma.html`.

Path convention: every `path:line` below is relative to the repo root
(local clone: `/home/claude/research/src/luma/repo/`). Line numbers refer to that commit.

How each fact was established is marked where it matters:

- **[code]** read directly in the source at the cited line.
- **[doc]** stated by the repo's own docs (`README.md`, `development.md`, `assets.md`), not re-verified in code.
- **[shot]** measured by eye on a 1920x1080 screenshot in `docs/screenshots/` (accuracy about +/-3 px).
- **[page]** taken from the case-study page (read through a summarising fetch, so wording is paraphrased).
- **[inferred]** my reading of how pieces fit; treat as a hypothesis.

---

## 0. Read this first: three things that change the plan

1. **Luma is not an HTML/CSS app.** The launcher is a native Rust 2024 binary drawn with SDL2 +
   OpenGL ES 2 and hand-written GLSL (`Cargo.toml:1-48`, `README.md:196-210`). There is no CSS, no
   React, no Enact, no Lightning. `development.md:19` says so outright: React, JSX, Vite and web
   rendering "are no longer part of the project". The header comment of `src/view.rs:1` says the
   geometry "mirror[s] the web UI's 1920x1080 / 16px-rem layout", which is why many constants are
   fractional (108.8 = 6.8rem, 154.4, 296.4, 18.4 ...): they are rem values from an earlier web
   version baked into Rust. So the "exact CSS values" the brief asks for exist as Rust constants,
   and the easing really is a CSS `cubic-bezier` evaluated in Rust (`src/motion.rs:32-62`).
   The only real CSS in the repo is the companion video player (`extras/player/app/player.css`).
   Consequence for Splendid: Luma's architecture is already the architecture Splendid wants. The
   draw-list design (`Draw` enum, `src/renderer.rs:182-198`) can be reproduced almost one to one.

2. **This fork does not replace LG Home.** Luma installs and runs as an ordinary app
   (`appinfo.json`, id `com.denisefremov.luma`, `type: native`). The scripts that used to bind-mount
   Luma over `com.webos.app.home` are shipped as stubs that print "system takeover and autostart are
   intentionally disabled" and exit 1 (`tv/home.sh:1-3`, `tv/home.cjs:1-2`, `tv/autostart.sh:1-3`).
   `development.md:343-378` still documents the old takeover in detail, but that text is inherited
   from the upstream project and no longer matches the shipped scripts. What the fork does instead,
   on rooted TVs only, is re-launch itself whenever the TV wakes (`tv/luma-wake.sh`).

3. **The default headline is profane.** `Preferences::default()` sets
   `greeting_style: GreetingStyle::Rude` (`src/model.rs:337`), so a fresh install greets the user with
   weather lines containing swear words, which the UI then highlights in the accent colour
   (`src/view.rs:1912-1946`). Every README screenshot shows this. Splendid needs its own decision
   here; "Classic" is the clean alternative already in the code.

---

## A. Licensing

### A.1 Luma's own licence

- File: `license` (lower-case, repo root), 21 lines, standard **MIT License** text.
- Copyright line, verbatim: `Copyright (c) 2026 Luma contributors` (`license:3`).
- Verbatim copy saved to `/home/claude/research/luma-LICENSE.txt`.
- Corroboration: `Cargo.toml:9` `license = "MIT"`, `package.json:6` `"license": "MIT"`,
  `vector-geometry/Cargo.toml` and `tools/vector-assets/Cargo.toml` both `license = "MIT"`,
  `README.md:234-236` "MIT. Original copyright (c) 2026 Luma contributors."
- Provenance: `README.md:226` says Luma "started as a fork of ecklf/lg-luma by ecklf and
  contributors". The copyright holder is the collective "Luma contributors", not Denis Efremov
  personally. I did not check the upstream repo's licence file; the fork's own licence is what binds
  a downstream user, but if Splendid copies code it is worth confirming upstream is MIT too.
- The shipped IPK carries `LICENSE`, `ASSETS.md` and a `licenses/` folder
  (`tools/package.mjs:103-104,139`).

**What MIT requires of Splendid.** Only if Splendid copies or adapts Luma source or original Luma
artwork: keep the copyright line and the permission notice in "all copies or substantial portions".
Reproducing a look (layout numbers, colours, timing values) from scratch does not by itself copy
protected expression, so a clean-room reimplementation of the design has no MIT obligation, though
crediting Luma is the decent thing to do and the README of Luma does the same for its upstream.
I am not a lawyer; this is a reading of the licence text, not legal advice.

### A.2 Third-party components bundled or referenced

Legend for "ships?": **IPK** = inside the installed package; **repo** = in git only; **net** =
fetched at runtime, nothing bundled.

#### Fonts (all SIL Open Font License 1.1) [code: `assets/fonts/*-OFL.txt` first lines; doc: `assets.md:18-24,116-135`]

| Component                                                                                                                   | Where used                                                                                       | Licence                                                                   | Notice obligation                                         |
| --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | --------------------------------------------------------- |
| **Nunito** (`nunito-catalog.ttf`)                                                                                           | Default heading font (`src/model.rs:326`); also bundled as `extras/player/app/fonts/heading.ttf` | OFL 1.1, "Copyright 2014 The Nunito Project Authors"                      | Ship the OFL text + copyright line with the font          |
| **Manrope** (`manrope.ttf`, `manrope-catalog.ttf`)                                                                          | Default text font (`src/model.rs:327`); player `body.ttf`                                        | OFL 1.1, "Copyright 2018 The Manrope Project Authors"                     | same                                                      |
| **Inter** (`inter.ttf`, `inter-catalog.ttf`, `inter-latin.woff2`)                                                           | Fallback face `font.ttf`; selectable heading/text                                                | OFL 1.1, "Copyright 2020 The Inter Project Authors" (`ofl.txt` says 2016) | same                                                      |
| **Archivo**                                                                                                                 | Selectable heading ("Archivo Expanded", wdth 112.5, wght 800)                                    | OFL 1.1, 2020 The Archivo Project Authors                                 | same                                                      |
| **Unbounded**, **Fraunces**                                                                                                 | Selectable headings                                                                              | OFL 1.1 (2022 Unbounded; 2018 Fraunces Project Authors)                   | same                                                      |
| Montserrat, Onest, Rubik, Exo 2, Raleway, Oswald, Russo One, Jost, Playfair Display, Prata, Space Grotesk, Syne, Bebas Neue | Selectable headings (`src/typography.rs:107-127`)                                                | OFL 1.1 each, own copyright line in `assets/fonts/<name>-catalog-OFL.txt` | same                                                      |
| Golos Text, IBM Plex Sans, Noto Sans, Source Sans 3, Roboto, PT Sans, Open Sans, Nunito Sans                                | Selectable text fonts (`src/typography.rs:222-238`)                                              | OFL 1.1 each                                                              | same                                                      |
| **Noto Sans SC**, **Noto Sans KR** (`noto-sans-sc.ttf` 17.8 MB, `noto-sans-kr.ttf` 10.4 MB)                                 | CJK/Hangul fallback, loaded on demand; subset and renamed "Luma CJK"/"Luma KR"                   | OFL 1.1, "Copyright 2014-2021 Adobe", Reserved Font Name 'Source'         | same; renaming the subset is what the RFN clause requires |

OFL points that matter in practice: the fonts may be bundled and embedded freely; they may not be
sold on their own; each font's copyright notice and the OFL text must travel with it; a **modified**
font (subsetting counts) must not use a Reserved Font Name. Several of these declare RFNs
("Plex", "Playfair Display", "Raleway", "Russo", "Source"). Luma subsets Latin/Latin-Ext/Cyrillic
with fontTools (`tools/font-pairs.py`, `tools/font-catalog.py`) and I did not check whether every
subset with an RFN is renamed; Splendid should either ship unmodified files or rename subsets.
Splendid needs only the fonts it actually offers. If it ships just the two defaults, that is
Nunito + Manrope (+ a CJK fallback if wanted).

#### Icons and logos

| Component                                                                                                                                                                                                                                                                    | Where used                                                      | Licence                                                                                         | Notice obligation                                                                                        |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| **Lucide** icons (65 SVGs in `assets/ui-icons/`, 12 in `extras/player/app/icons/`)                                                                                                                                                                                           | All interface icons, compiled to `.lvec` meshes                 | **ISC** (portions MIT from Feather, Cole Bemis 2013-2022); text at `assets/licenses/lucide.txt` | Keep the copyright + permission notice in distributions                                                  |
| PlayStation / Apple TV input glyphs (`input-playstation.svg`, `input-apple-tv.svg`)                                                                                                                                                                                          | Header input circles                                            | No licence: "supplied by the user; the brand marks belong to Sony/Apple" (`assets.md:26-27`)    | **Do not copy.** Trademarks, unknown source                                                              |
| **Simple Icons** paths (plex, paramount-plus, crunchyroll, twitch, dazn, itvx, channel-4, now-tv)                                                                                                                                                                            | Curated app cards                                               | **CC0 1.0** for the SVG paths; text at `assets/licenses/simple-icons.txt`                       | None for copyright; trademarks remain with owners                                                        |
| Wikimedia Commons brand logos (apple-tv, prime-video, disney-plus, netflix, youtube, arte, zdf, das-erste, spotify, hbo-max, peacock, hulu, rakuten-tv, apple-music, amazon-music, bbc-iplayer, rtl-plus, joyn, waipu-tv, zattoo, skyshowtime, tving, watcha, movistar-plus) | Curated app cards (`assets/logos/`, table at `assets.md:42-90`) | Labelled "public-domain logo artwork" by Luma (Commons "PD-textlogo" style claims)              | No copyright notice, but **trademark law still applies**; the PD claim is Commons' and varies by country |
| **Jellyfin** logo (`assets/logos/jellyfin.svg`)                                                                                                                                                                                                                              | Jellyfin app card                                               | **CC BY-SA 4.0**, Jellyfin contributors                                                         | Attribution + share-alike on the logo and derivatives                                                    |
| Coupang Play, Wavve, Filmin logos                                                                                                                                                                                                                                            | App cards                                                       | No licence; "brand artwork, used to identify the app"                                           | **Do not copy** without your own judgement on nominative use                                             |
| `live-tv.svg`, `browser.svg`, `mark.svg`, `app-icon.svg`, `moonlight-brand.svg`(see note)                                                                                                                                                                                    | Utility cards, Luma's own logo                                  | Original Luma artwork, MIT (`assets.md:3-4,97-103`)                                             | MIT notice if copied. Splendid must not reuse Luma's "folded-light L" mark as its own brand              |
| Installed-app icons                                                                                                                                                                                                                                                          | Read from the TV at runtime (`src/app_artwork.rs`)              | Belong to each app; never bundled                                                               | None                                                                                                     |

Note on `assets/moonlight-brand.svg`: `tools/assets.mjs:23` calls it "the genuine Moonlight logo".
Moonlight is GPL-3.0 software and its logo is its project's; `assets.md` does not list this file.
Treat as unlicensed for reuse.

#### Wallpapers, video and images

| Component                                                                                         | Where used                                                    | Licence                                                                   | Notice obligation                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `slate.svg`, `midnight.svg`, `prism.svg`                                                          | Gradient wallpapers                                           | Original Luma, MIT                                                        | MIT notice if copied                                                                                                                                                                                                            |
| `dunes.jpg`, `san-francisco.jpg`, `summit.jpg`, `forest.jpg`, `northern-lights.jpg`               | Photo wallpapers (default is `dunes`)                         | **Unsplash License** (photo IDs in `assets.md:5-17`)                      | No attribution required; may not be used to build a competing image service. Photographer names are not recorded                                                                                                                |
| `yosemite.jpg`                                                                                    | Photo wallpaper                                               | **CC BY-SA 3.0**, David Iliff (Diliff), Wikimedia Commons                 | **Attribution required** (author, licence and a link; take the exact credit line the author asks for from the Commons file page) and share-alike on derivatives (Luma shades and crops it, so the shipped JPEG is a derivative) |
| **Apple aerial videos** (139 clips, `sylvan.apple.com`)                                           | Live wallpaper, streamed                                      | **No licence.** Apple's tvOS screensaver assets                           | See A.4: real legal exposure                                                                                                                                                                                                    |
| **Amazon Fire TV screensaver videos** (112 clips, `aebcs-cdn-prod-na.services.firetv.amazon.dev`) | Live wallpaper, streamed                                      | **No licence.** Amazon's assets                                           | See A.4                                                                                                                                                                                                                         |
| "Aerial Community" (20 clips, `github.com/glouel/AerialCommunity` releases)                       | Live wallpaper                                                | Not stated in Luma; needs checking at source                              | Check upstream before use                                                                                                                                                                                                       |
| "RobinFrcd" AerialShots (18 clips, `github.com/RobinFrcd/AerialShots` releases)                   | Live wallpaper                                                | Not stated in Luma; needs checking at source                              | Check upstream before use                                                                                                                                                                                                       |
| `assets/video-stills/*.jpg` (289) and `assets/video-thumbnails/*.jpg` (289)                       | First-frame stills and gallery posters **bundled in the IPK** | Frames copied from the videos above; no licence for the Apple/Amazon ones | These are redistributed copies of Apple/Amazon footage                                                                                                                                                                          |
| Steam store artwork                                                                               | Game cards (`src/steam.rs`)                                   | Valve/publishers; fetched at runtime                                      | Not bundled                                                                                                                                                                                                                     |

#### Code and runtime libraries

| Component                                                                                                                                                                                                                                                                                                                                                         | Where used                                         | Licence                                                                                                                                                                                                                                                         | Notice obligation                                                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **SDL-webOS 2.30.12** (`libSDL2-2.0.so.0`, release `release-2.30.12-webos.5`)                                                                                                                                                                                                                                                                                     | Bundled in IPK `lib/`                              | **zlib**; notice at `assets/licenses/sdl2.txt`                                                                                                                                                                                                                  | Do not misrepresent origin; mark altered versions                                   |
| Rust crates (direct: `aes`, `gl`, `hex`, `image`, `libc`, `if-addrs`, `mdns-sd`, `owned_ttf_parser`, `rand`, `rcgen`, `rsa`, `rustls`, `rustls-pemfile`, `sdl2`, `serde`, `serde_json`, `sha2`, `signature`, `time`, `ureq`, `qrcode`, `tungstenite`, `url`, `x509-parser`, `base64`; transitive ~200 incl. `ring`, `aws-lc-rs`, `webpki-roots`, `lyon_*`, ICU4X) | Statically linked into `luma`                      | Mostly MIT OR Apache-2.0. Known exceptions from general knowledge, **not verified here**: `ring` and `aws-lc-sys` (ISC/OpenSSL/Apache mix), `webpki-roots` (CDLA-Permissive-2.0 or MPL-2.0 depending on version), ICU4X (Unicode-3.0), `usvg` (build-time only) | **Luma ships no notice file for these.** That is a gap in Luma, not a model to copy |
| `luma-vector-geometry`, `luma-vector-assets`                                                                                                                                                                                                                                                                                                                      | In-repo crates                                     | MIT (Luma)                                                                                                                                                                                                                                                      |                                                                                     |
| `native/smp/vendor/*` (`smp_api.cpp`, `smp_player.c`, `smp_payload.c`, `pacer.c`, `json_scan.c`, `strbuf.c`)                                                                                                                                                                                                                                                      | Starfish media pipeline bridge for video wallpaper | **No licence header and no provenance note.** Comments call them "samples", so they were lifted from someone's sample code                                                                                                                                      | Do not copy; rewrite against the platform API                                       |
| LG proprietary libs (`libplayerAPIs.so`/Starfish, `luna-service2`, `glib-2.0`, NDL)                                                                                                                                                                                                                                                                               | Dynamically linked on the TV, not bundled          | LG proprietary, present on device                                                                                                                                                                                                                               | None (not redistributed)                                                            |
| Build tools: pnpm, `sharp`, `@webos-tools/cli`, `@changesets/cli`, `oxlint`, `oxfmt`, fontTools, woff2                                                                                                                                                                                                                                                            | Build only                                         | Apache-2.0 / MIT etc.                                                                                                                                                                                                                                           | Not distributed, no obligation                                                      |

#### Data services (nothing bundled; terms apply to use)

| Service                                                                            | Where used                                       | Terms                                                                                                                                                                                                                                                   | Obligation                                                                                                                                                                                                         |
| ---------------------------------------------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Open-Meteo** forecast + geocoding                                                | Weather widget (`src/weather-service.rs`)        | Data under **CC BY 4.0**; the free endpoint is for **non-commercial use** only, limited to under 10,000 calls/day, 5,000/hour and 600/minute (their terms page, fetched 2026-12-04; "commercial" there includes apps with subscriptions or advertising) | **Attribution**: credit Open-Meteo with a link, visibly (an About/credits screen is the usual place). Luma credits it only in `assets.md:111` and `development.md:421`, i.e. not in the on-TV UI that I could find |
| Home Assistant WebSocket + REST                                                    | Smart Home                                       | User's own server; HA is Apache-2.0                                                                                                                                                                                                                     | None; do not imply affiliation                                                                                                                                                                                     |
| Jellyfin API                                                                       | Media stacks                                     | User's own server; Jellyfin is GPL-2.0 (API use does not trigger it)                                                                                                                                                                                    | None                                                                                                                                                                                                               |
| Plex (`plex.tv` PIN auth + server API)                                             | Media stacks                                     | Plex terms of service; third-party clients tolerated, not licensed                                                                                                                                                                                      | Review before shipping                                                                                                                                                                                             |
| Binance, Coinbase, Kraken, Bybit, OKX, Bitfinex, CoinGecko public market endpoints | Crypto widget (`src/widgets.rs:89-128, 621-788`) | Each provider's API terms                                                                                                                                                                                                                               | Review; Splendid can simply drop the widget                                                                                                                                                                        |
| Steam store (`store.steampowered.com`)                                             | Game cards                                       | Valve terms; unofficial endpoints                                                                                                                                                                                                                       | Goes away with Moonlight removal                                                                                                                                                                                   |
| Moonlight / Sunshine / Apollo GameStream protocol                                  | Game streaming                                   | Moonlight GPL-3.0; Luma only launches the separate app and re-implements pairing                                                                                                                                                                        | Goes away with Moonlight removal                                                                                                                                                                                   |

### A.3 Files Splendid must ship

Assuming Splendid reimplements the design in its own code and reuses **only** openly licensed assets:

1. `LICENSE` — Splendid's own licence.
2. `THIRD_PARTY_NOTICES.md` (name is convention, not law) containing, at minimum:
   - **Luma** — MIT notice and `Copyright (c) 2026 Luma contributors`, _if any Luma code, shader,
     SVG wallpaper or other original Luma artwork is copied or adapted_. Include it anyway as a
     design credit; it costs nothing.
   - **Lucide** — full ISC notice (copy `assets/licenses/lucide.txt`).
   - **Each bundled font** — its copyright line plus the OFL 1.1 text. One `OFL.txt` per font next
     to the font file is the form the OFL itself suggests.
   - **SDL / SDL-webOS** — zlib notice, if Splendid bundles SDL.
   - **Every Rust crate linked in** — generate with `cargo about` or `cargo-license`; Apache-2.0
     crates need their licence text (and any NOTICE file) reproduced, MIT crates their copyright line.
   - **Simple Icons** — CC0, no notice required; listing it is courteous.
   - **Jellyfin logo** — CC BY-SA 4.0 attribution, if the logo is used.
   - **Yosemite photo** — CC BY-SA 3.0 attribution to David Iliff, if used. Easier: drop it.
3. In-app **credits screen** (Settings > System > About) showing "Weather data by Open-Meteo.com
   (CC BY 4.0)" with the URL. Attribution buried in a repo file is weak compliance for CC BY.
4. A trademark disclaimer in the README, as Luma has (`README.md:222`): not affiliated with LG,
   Jellyfin, Home Assistant, etc.

A separate Apache-style `NOTICE` file is only required if Splendid itself is Apache-2.0 licensed or
redistributes an Apache-2.0 component that has one.

### A.4 Licensing risks to avoid inheriting

- **Apple and Amazon aerial footage.** 251 of 289 clips are streamed straight from Apple's and
  Amazon's CDNs, and a still plus a thumbnail of every clip is redistributed inside the IPK and the
  git repo (~67 MB in `assets/video-stills`). `assets.md` is silent on all of it. Neither company
  licenses these to third parties. This is the single largest legal exposure in Luma and the URLs
  can also be changed or blocked at any time. For Splendid: ship no Apple/Amazon URLs or stills by
  default; offer user-supplied folders / URLs, plus clips that are verifiably open (check the two
  community sets at source, or use CC0 footage).
- **Brand logos.** 30+ third-party logos are bundled. Using a logo to identify the app it launches
  is the classic nominative-use case, but it is a judgement call per jurisdiction, not a licence.
  The safer design, which Luma already has as its fallback, is to show the icon the app itself
  installed on the TV.
- **Unlicensed vendored C** in `native/smp/vendor/` and the user-supplied PlayStation/Apple TV glyphs.
- **Missing crate notices** in Luma's own IPK.
- **Profanity strings** (`src/weather_phrases.rs`) are MIT like the rest, but are content Splendid
  probably does not want to copy.

---

## B. Architecture

### B.1 Tech stack [code: `Cargo.toml`, `README.md:196-210`]

| Layer            | Implementation                                                                                                                                                                                                                  |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Language / build | Rust 2024, `rust-version = 1.88`; release profile `lto = "thin"`, `strip = true`, `codegen-units = 1` (`Cargo.toml:44-47`)                                                                                                      |
| Window / input   | SDL2 via the `sdl2` crate 0.38 (`use-pkgconfig`), runtime library SDL-webOS 2.30.12 loaded from `$ORIGIN/lib`                                                                                                                   |
| Graphics         | OpenGL ES 2.0 on TV, GL 3.2 core on desktop preview (`src/main.rs:2334-2341`); 3 shader pairs: `paint` (rounded-rect SDF quads, shadows, images), `vector` (icon/logo meshes), `text` (glyph outlines) in `src/shaders/`        |
| Text             | No glyph atlas. `owned_ttf_parser` reads outlines, `lyon_tessellation` triangulates them, whole text runs are cached as static GPU meshes (`development.md:209-224`)                                                            |
| Icons / logos    | SVG compiled at **build time** to `.lvec` triangle meshes (magic `LUMAVEC1`, 36 bytes/vertex) by `tools/vector-assets` using `usvg` + `lyon`; no SVG parser on the TV                                                           |
| Images           | `image` crate (PNG/JPEG/WebP), decoded on worker threads, 48 MiB texture cache                                                                                                                                                  |
| Network          | `ureq` 3 + `rustls` (embedded roots), `tungstenite` WebSocket, `mdns-sd`, UDP discovery                                                                                                                                         |
| TV services      | Direct LS2 calls through FFI to `libluna-service2` (`src/luna.rs`), one worker thread with its own GLib context, 6.5 s budget, 2 MiB reply cap                                                                                  |
| Video wallpaper  | C helpers in `native/smp` (Starfish media pipeline, `libluma_hwplayer.so`, `luma-demux`) and `native/cinema` (`libluma_cinema.so`); video goes to a hardware plane _under_ a transparent GL surface (`src/hw_wallpaper.rs:1-4`) |
| Companion apps   | `extras/player` — web app `com.denisefremov.luma.player` (HTML5 video + vanilla JS, v0.0.11); `extras/aerials` — web app `com.denisefremov.luma.aerials` (full-screen video library)                                            |
| Target           | `armv7-unknown-linux-gnueabi` (soft-float **calling convention**, hard-float codegen, NEON off for Rust): `tools/build-webos.sh:25`                                                                                             |

### B.2 Repository layout

```
appinfo.json                 webOS manifest of the native launcher
Cargo.toml / Cargo.lock      Rust workspace (luma + vector-geometry + tools/vector-assets)
src/main.rs        4132      SDL event loop, workers, timers, effects
src/state.rs       5194      All UI state, focus graph, key handling, navigation stack
src/view.rs        5041      Scene builder: geometry + styling for Home, Apps, Smart Home, overlays
src/renderer.rs    2900      GL renderer, caches, frost blur, text
src/motion.rs       157      Motion tokens, cubic-bezier, spring chase
src/typography.rs   296      Type scale + font catalogue
src/model.rs        584      Preferences schema, accent palettes, inventory types
src/tvos_settings_view.rs 2547   Settings (two-panel, tvOS-like)
src/widgets*.rs    ~4900     Widget model, grid packing, drawing, settings
src/weather*.rs    ~1900     Open-Meteo client, cache, sky animation, headline phrases
src/smart_home*.rs ~2100     Home Assistant: WebSocket, pairing, settings
src/jellyfin.rs, plex.rs, movie*.rs, library*.rs, album*.rs, music.rs, player*.rs   media
src/moonlight.rs, steam.rs, game*.rs, pad_watch.rs                                  games
src/hw_wallpaper.rs, aerial_video.rs, video_catalog.{rs,json}, video_durations.json wallpaper video
src/luna.rs, platform.rs, storage.rs, app_artwork.rs, branding.rs, i18n.rs
src/shaders/                 paint/vector/text GLSL
assets/                      fonts, ui-icons, logos, wallpapers, video stills/thumbnails, messages.json
native/                      C/C++ helpers for hardware video
extras/player, extras/aerials   companion web apps
tools/                       asset pipeline, packaging, Homebrew feed
tv/                          on-TV shell/node helpers (wake script, icon reader, disabled stubs)
tests/                       node smoke tests driving the desktop renderer
docs/screenshots/            23 JPEGs at 1920x1080 (the best visual reference available)
```

Data flow per frame [code]: `State` (pure data) -> `view::scene_with_pill()` builds a `Scene`
(`Vec<Draw>` + `Vec<Control>` hit rectangles) -> `Renderer::render()` batches quads. Input mutates
`State` and returns `Vec<Effect>` (`src/state.rs:335-394`) that `main.rs` executes on workers.
The scene is rebuilt only when `state.dirty`; the loop blocks in `wait_event_timeout` otherwise
(`src/main.rs:3995-4021`).

### B.3 Manifest [code: `appinfo.json`, complete]

```json
{
  "id": "com.denisefremov.luma",
  "version": "2.2.160",
  "vendor": "Luma",
  "type": "native",
  "main": "luma",
  "title": "Luma",
  "icon": "app-icon.png",
  "largeIcon": "app-icon-large.png",
  "appDescription": "A native, remote-first webOS launcher with customizable home screens, media, games, widgets, and wallpapers.",
  "resolution": "1920x1080",
  "appCategory": ["home"],
  "requiredACG": ["application.launcher", "application.query", "lunabus.query"],
  "handlesRelaunch": false,
  "iconColor": "#25272d",
  "splashBackground": "splash.png",
  "bgColor": "#000000"
}
```

Flags the brief asked about, and what is actually there:

- `handlesRelaunch`: **false**.
- `defaultWindowType`, `noSplashOnLaunch`, `trustLevel`, `spinnerOnLaunch`: **absent** from the
  launcher manifest. (`noSplashOnLaunch: true` and `spinnerOnLaunch: false` appear only in the
  aerials web app, `extras/aerials/appinfo.json`.)
- `splashBackground: splash.png` is a plain black 1920x1080 PNG (`tools/package.mjs:97`,
  `tools/assets.mjs:162-166`) so launch goes black -> first frame, never a flash of some wallpaper.
- `requiredACG` asks for `application.launcher` (launch apps), `application.query` (list apps),
  `lunabus.query`.
- Player manifest: `type: web`, `visible: false`, `handlesRelaunch: true`,
  `disableBackHistoryAPI: true`, `requiredACG: []`.

### B.4 Install

[doc: `README.md:156-174`]

- **Homebrew Channel**: add the repo URL
  `https://github.com/funnymataleao/luma-webos-launcher/releases/latest/download/repo.json`,
  install "Luma" and "Luma Player". The feed is generated by `tools/repository.mjs` with
  `rootRequired: false` for both packages.
- **Manual**: `com.denisefremov.luma_2.2.160_arm.ipk` via webOS Dev Manager or `ares-install`;
  plus `com.denisefremov.luma.player_0.0.11_all.ipk` for Jellyfin/Plex playback.
- Contradiction worth knowing: `assets/homebrew-description.html` (what Homebrew Channel shows)
  says "Requires a rooted TV and elevated Homebrew Channel", while the README says Luma "runs as a
  normal app without root". The code supports the README: every root call has a non-root fallback
  (see B.5). The description file is stale upstream text.

### B.5 Luna / system calls [code: `src/platform.rs`]

| Purpose                                 | Call                                                                                                                                | Line                 |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| Launch an app or HDMI input             | `luna://com.webos.applicationManager/launch` `{"id": "<appId>"}`                                                                    | 150-153              |
| Launch companion player                 | same, `{"id":"com.denisefremov.luma.player","params":{...}}`                                                                        | 106-109              |
| Launch Moonlight                        | same, `{"id":"com.limelight.webos","params":...}`                                                                                   | 129-130              |
| Close an app (best effort)              | `luna://com.webos.service.applicationmanager/closeByAppId` `{"id"}`                                                                 | 137-140              |
| List apps                               | `luna://com.webos.applicationManager/listApps` -> field `apps`                                                                      | 461-464              |
| List inputs                             | `luna://com.webos.service.eim/getAllInputStatus` -> field `devices`                                                                 | 465                  |
| HDMI picture present                    | `luna://com.webos.service.eim/getHDMISignalInfo` `{"id":"HDMI_1"}` -> `HDMI{n}.signal`                                              | 426-458              |
| Root exec                               | `luna://org.webosbrew.hbchannel.service/exec` `{"command": "<sh>"}` -> `stdoutString`/`stderrString`                                | 241-244              |
| Read/Write LG "Home Auto Launch" (root) | `luna://com.webos.settingsservice/getSystemSettings` / `setSystemSettings` `{"category":"general","settings":{"homeAutoLaunch":"on" | "off"}}`             | 373-376, 390 |
| Power state (wake script)               | `luna-send -i luna://com.webos.service.tvpower/power/getPowerState '{"subscribe":true}'`                                            | `tv/luma-wake.sh:39` |
| Foreground check (wake script)          | `luna://com.webos.applicationManager/getForegroundAppInfo`                                                                          | `tv/luma-wake.sh:27` |
| TV settings shortcut                    | launches app id `com.palm.app.settings`                                                                                             | `src/state.rs:4365`  |
| "Original LG Home" row                  | launches app id `com.webos.app.home`                                                                                                | `src/state.rs:4538`  |

Inventory strategy [code: `src/platform.rs:223-250`]: first try the list call **as root** through
Homebrew Channel's `exec` (`/usr/bin/luna-send -n 1 -w 4000 <uri> '{}'`), and if that fails call the
same URI directly as the app. So root gives a "full and more reliable" list, non-root still works.

App filtering [code: `src/platform.rs:501-542`]: drops Luma itself, `com.webos.app.home`,
`com.webos.app.hdmi*`, `com.webos.app.externalinput.*`, anything with `visible: false` (except Live
TV), and any `com.webos.*` / `com.palm.*` / `com.lge.*` app that is not explicitly `visible: true`.
Sorted by lower-cased title; capped at 1000 entries.

Input normalisation [code: `src/platform.rs:544-597`]: accepts only `appId == com.webos.app.hdmi<N>`
with consistent `id == HDMI_<N>` and `port`; title from `label`; `connected` prefers `hdmiPlugIn`
over `connected` because some firmware reports every port as connected.

Installed-app icons [code: `src/platform.rs:252-291`, `tv/read-app-icon.cjs`]: if the jailed app
cannot read an icon file itself, it runs an embedded Node 8-compatible script through the Homebrew
`exec` service and receives hex-encoded bytes (512 KiB/file, 2048x2048 source cap, decoded to at
most 256x256).

### B.6 Becoming "home", auto-start and revert

What ships in this fork [code]:

- **No home replacement.** `tv/home.sh`, `tv/home.cjs`, `tv/autostart.sh` are stubs that exit 1.
- **Open at power on (root only)**: Settings > System > Root features > "Open Luma at power on"
  writes `tv/luma-wake.sh` to `/var/lib/webosbrew/init.d/71-luma-wake`, `chmod 755`, removes the
  off-marker and starts it (`src/platform.rs:359-372`). The script daemonises, subscribes to
  `tvpower/power/getPowerState`, and on the first `"onOff":"on"` after an off it calls
  `applicationManager/launch {"id":"com.denisefremov.luma"}` up to 15 times, 1 s apart, until
  `getForegroundAppInfo` reports Luma on at least the third attempt (`tv/luma-wake.sh:19-33`).
  The reason given in the script: Quick Start+ resumes without booting, so an `init.d` autostart
  alone never fires after the power button.
- **Disable**: `touch /var/lib/webosbrew/luma-autostart-disabled` and kill the watcher
  (`src/platform.rs:372`, pid in `/tmp/luma-wake.pid`).
- **"LG Home Auto Launch"** row toggles LG's own `homeAutoLaunch` system setting so LG Home does
  not pop over Luma at power-on (`src/view.rs:3069-3074`, hint text: "Keep Off").
- **Back to stock**: Luma is just an app. Press the remote's Home key, or Settings > System >
  "Original LG Home" (launches `com.webos.app.home`), or Settings > System > Quit app, or
  uninstall. Back on the Home tab with focus on the navigation also quits (`src/state.rs:5033-5038`).
- The hardware **Home button still opens LG Home**. Nothing in the repo remaps it
  (`development.md:369`: the integration does not "install a remote-key filter").

What the inherited docs describe but the fork disabled [doc: `development.md:343-378`], useful as
prior art if Splendid wants true home replacement on webOS 10/25 and 11/26 with root:
stage a manifest with id `com.webos.app.home` plus symlinks under `/var/lib/luma-home/app`,
bind-mount it over `/usr/palm/applications/com.webos.app.home`, make SAM re-read that one app via
`blockSystemApp` then `releaseBlockSystemApp`, verify the manifest SAM reports before killing the
old Home process, re-apply from a boot hook `64-luma-home`, and restore by unmounting. Remnants in
code: `platform::redirect_to_home()` checks a marker file
`/usr/palm/applications/com.webos.app.home/.luma-home` (`src/platform.rs:14-32`) and `main.rs`
accepts SAM's `nid` to take the Home surface identity (`src/main.rs:93-105,1803-1818`).
The maintainer evidently judged this too risky to ship; that is a data point for Splendid.

### B.7 Persistence [code: `src/storage.rs`; doc: `development.md:393-408`]

- One JSON file, `preferences.json`, written atomically (temp file + rename).
- Location probed in order, first writable wins and an existing file takes precedence:
  `/media/developer/com.denisefremov.luma/`, `/media/developer/temp/com.denisefremov.luma/`,
  `/media/internal/.com.denisefremov.luma/` (internal first for `/media/cryptofs` store installs).
  Directory created `0700`, must be owned by the app user, write-probed before use.
- Sidecar `.weather.json` caches the forecast (Unix-second timestamps).
- **No localStorage, no db8.** Jellyfin and Plex sign-in data live in this same plain JSON
  (`model.rs:295-298`). Home Assistant tokens are kept apart in `ha-auth.json`, mode 0600
  (`smart_home.rs:645-691`).
- Desktop preview: `$XDG_CONFIG_HOME/luma-native/preferences.json`.

### B.8 Supported webOS versions [doc: `development.md:424-436`, `README.md`]

- Verified by the maintainers on rooted **webOS 26** (C5) and an **LG OLED C1 65"**.
- "External testing confirms compatibility with webOS 6 and newer."
- Hardware video wallpaper is commented as "rooted webOS 5+" (`src/hw_wallpaper.rs:1`).
- On webOS 26, `lunabus.query` needs elevated Homebrew Channel 0.8.0-rc1+.
- UI is authored at 1920x1080 logical; the surface can be requested at 1080p/1440p/4K
  (default preference is 1440p, `src/model.rs:334`). `development.md:247-304` documents that true
  4K GL output could not be made to work on a C5, which conflicts with the case-study page's
  "native 4K on an LG OLED C1" claim. Treat 4K UI as unproven.
- MSAA: requests 4x, falls back to 2x, then none; no MSAA at 4K ("too expensive on C1/Mali-G51",
  `src/main.rs:2366-2375`).

---

## C. UI/UX specification (1920x1080 logical canvas)

Everything in this section is **[code]** unless marked. All coordinates are logical pixels on a
fixed 1920x1080 canvas, origin top-left; the vertex shader maps them with
`x/960-1, 1-y/540` (`src/shaders/paint.vert:13`). The physical surface may be 1080p, 1440p or 4K;
layout never changes, only rasterisation density.

### C.0 Colour notation and the renderer's primitive set

`c(0xRRGGBB, a)` (`src/view.rs:521`) is straight (non-premultiplied) sRGB with alpha `a`.
`WHITE` is **not** pure white: `[0.96, 0.96, 0.96, 1]` = `#F5F5F5` (`src/renderer.rs:115`).

The whole UI is built from this draw list (`src/renderer.rs:182-198`). Splendid needs exactly these:

| Primitive                                                  | Meaning                                                                                                                                                                                          |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `Shape(rect, radius, border, color)`                       | Rounded-rect SDF. `border = 0` filled; `border > 0` an inside stroke of that width                                                                                                               |
| `RoundedGradient(rect, radius, top, bottom)`               | Vertical 2-stop gradient fill                                                                                                                                                                    |
| `DiagonalGradient(rect, radius, a, b)`                     | 135 degree gradient: colour = mix(a, b, (u+v)/2), i.e. top-left to bottom-right (`renderer.rs:237-242`)                                                                                          |
| `HGradient(rect, radius, left, right)`                     | Horizontal gradient                                                                                                                                                                              |
| `DiagonalGradientBorder(rect, radius, width, a, b)`        | Stroke with the diagonal gradient                                                                                                                                                                |
| `Shadow(rect, radius, blur, color)`                        | Quad inflated by `blur`; alpha = `1 - smoothstep(-blur, +blur, d)` on the rounded-rect distance `d` (`paint.frag:44-46`). Not a Gaussian; a smoothstep falloff 2x`blur` wide centred on the edge |
| `Sheen(card, radius, progress, peak)`                      | Diagonal light band clipped to the card (see D)                                                                                                                                                  |
| `Text(string, rect, style, color, centered)`               | Vector text                                                                                                                                                                                      |
| `Image` / `TintedImage(path, rect, radius, contain, tint)` | Texture, cover-cropped unless `contain`; path suffix `#frost` selects the blurred copy                                                                                                           |
| `AppImage(artwork, rect, tint)`                            | Decoded installed-app icon                                                                                                                                                                       |
| `Clip(rect)`, `RoundClip(rect, radius)`                    | Scissor / rounded mask                                                                                                                                                                           |
| `EdgeFade([y0, y1, y2, y3])`                               | Per-fragment vertical alpha mask: `smoothstep(y0,y1,y) * (1 - smoothstep(y2,y3,y))` (`paint.frag:20-25`)                                                                                         |

Shape anti-aliasing: `alpha = 1 - smoothstep(-u_aa, 0, d)`; rounded-rect distance is the standard
`length(max(q,0)) + min(max(q.x,q.y),0) - r` with `q = |p| - half + r`.

### C.1 Global metrics

| Token                        | Value                                                                                                                                                                                                                                        | Source                            |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| Side margin (content left)   | **84**                                                                                                                                                                                                                                       | `state.rs:48` `HOME_STRIP_LEFT`   |
| Content right edge           | **1836**                                                                                                                                                                                                                                     | `state.rs:49` `HOME_STRIP_RIGHT`  |
| Grid                         | **6 columns**, column width **270**, pitch **296.4** (gap 26.4)                                                                                                                                                                              | `state.rs:47,52,53`, `view.rs:46` |
| Column x positions           | 84, 380.4, 676.8, 973.2, 1269.6, 1566 (a 7th at 1862.4 peeks off-screen on Home)                                                                                                                                                             | derived                           |
| App tile                     | **270 x 154.4**, radius **26**                                                                                                                                                                                                               | `view.rs:45,1273`                 |
| Poster card (2:3)            | **270 x 405**, radius 26                                                                                                                                                                                                                     | `stacks.rs:38-44`                 |
| Square card                  | 270 x 270                                                                                                                                                                                                                                    | same                              |
| Wide card (16:9)             | 566.4 x 318.6, pitch 592.8                                                                                                                                                                                                                   | same                              |
| Widget block                 | height **322**, radius **28**; widths S 270 / M 566.4 / L 862.8                                                                                                                                                                              | `widgets.rs:16,18,303-327`        |
| Header band                  | nav top **44**, nav height **68**                                                                                                                                                                                                            | `view.rs:1164-1165`               |
| Content clip top (Apps etc.) | **108.8** (`MAIN_TOP`)                                                                                                                                                                                                                       | `view.rs:44`                      |
| Spacing scale (Settings)     | 8 / 16 / 24 / 32 / 48 / 64                                                                                                                                                                                                                   | `tvos_settings_view.rs:7-12`      |
| Radii in use                 | 12 (media thumbs), 16 (settings cells), 26 (tiles/posters), 28 (widgets, settings panels, smart tiles, empty-state), 32 (options popup), 36 (smart empty card), 40 (weather/crypto full page), 44 (device detail), height/2 (pills, circles) | various                           |
| Nested radius rule           | inner = max(outer - padding, 4) ("concentric corners")                                                                                                                                                                                       | `widgets.rs:24-26`                |

### C.2 Typography

**Families (defaults).** Heading/display: **Nunito** (rendered with the 800 face; 900 if a style
asks for weight >= 850). Text: **Manrope** (faces 400/500/600 only; requested weight >= 550 maps
to 600, >= 450 to 500, else 400) (`src/renderer.rs:2642-2690`, `src/model.rs:326-327`).
CJK falls back to Noto Sans SC, Hangul to Noto Sans KR. No shaping, no hinting, no LCD AA.

**Effective pixel size.** The size written in a style is multiplied twice (`renderer.rs:860-865`):

```
effective_px = style.size * font.scale() * size_pct / 100
  heading: Nunito scale 1.0320, default heading_size_pct 130  => x 1.3416
  text:    Manrope scale 1.0109, default text_size_pct   90   => x 0.9098
```

`font.scale()` is a per-family optical correction (`typography.rs:174-196, 277-295`) so swapping
fonts keeps the same visual size. `heading_fixed(assets, N, w)` (`view.rs:1582`) divides by the
heading percentage first, so it renders at exactly `N x font.scale` regardless of the user's slider
(N x 1.032 for Nunito). Only the Home headline follows the heading slider.

**Semantic scale** (`typography.rs:18-58`):

| Role     | size | weight | line-height | tracking (em) |
| -------- | ---- | ------ | ----------- | ------------- |
| Hero     | 108  | 800    | 1.05        | -0.025        |
| Title    | 52   | 700    | 1.18        | -0.02         |
| Headline | 38   | 700    | 1.22        | -0.015        |
| Body     | 31   | 500    | 1.45        | 0             |
| Callout  | 29   | 500    | 1.40        | 0             |
| Caption  | 25   | 600    | 1.40        | +0.005        |

The helper `text(size, weight, _tracking)` (`view.rs:531-564`) **snaps** a requested size to a role
and **ignores its tracking argument** (the parameter is literally named `_tracking`):
size >= 80 Hero, >= 42 Title, >= 33 Headline, >= 30 Body, >= 27 Callout; below 27 it keeps the
requested size (floored at **18**), forces weight to 500 or 600, tracking +0.005, line-height 1.4.
All `text()` styles are body font with tabular digits. So `text(27., 500, -0.02)` is really
29 px/500/0 tracking. Styles built with `TextStyle::new(n)` are literal (default weight 400,
line-height 1.2, tracking 0). Tracking is CSS-style em (`renderer.rs:124`).
Tabular digits: every digit advances by the widest digit (`view.rs:168-181`), so the clock does
not jitter.

**Resolved sizes for the default fonts** (style -> effective px):

| Element                           | Style in code                                                                                      | Effective                                                                |
| --------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Clock                             | `heading_fixed(64, 700).tracking(-0.03)`                                                           | Nunito 800, **66.0 px**, tracking -0.03em                                |
| Date                              | `text(27, 500)` -> Callout 29/500                                                                  | Manrope 500, **26.4 px**, UPPERCASE in English                           |
| Nav tab label                     | `text(20.8, 550)` -> 20.8/500, +0.005                                                              | Manrope 500, **18.9 px**                                                 |
| Home headline                     | `TextStyle::new(78 x title%).weight(800).tracking(-0.04).display(true).leading(1.03)`              | Nunito 800, **104.6 px**, shrinks in 2 px steps to fit 2 lines, floor 42 |
| Headline subtitle                 | `TextStyle::new(33 x subtitle%).weight(600).tracking(-0.012).leading(1.13)`, subtitle% default 130 | Manrope 600, **39.0 px**                                                 |
| Classic greeting                  | `text(90.4, 500).display(true).leading(1.05)` -> Hero 108 display                                  | Nunito 800, 144.9 px (this path looks unmaintained; see C.5)             |
| Section title ("Favorite apps")   | `heading_fixed(31, 700).tracking(-0.01)`                                                           | Nunito 800, **32.0 px**                                                  |
| Stack source ("· Jellyfin")       | `heading_fixed(31, 500).tracking(-0.01)`                                                           | Nunito 800, 32.0 px, white 0.5                                           |
| Video caption                     | `TextStyle::new(25).weight(550).tracking(-0.01).leading(1.3)`                                      | Manrope 600, **22.7 px**                                                 |
| App caption under tile            | `text(17.6, 550/450).leading(1.4)` -> 18 floor                                                     | Manrope 500, 16.4 px                                                     |
| Settings row label                | `text(31, 500)` Body                                                                               | Manrope 500, **28.2 px**, lh 1.45                                        |
| Settings row value                | `text(29, 500)` Callout                                                                            | Manrope 500, **26.4 px**                                                 |
| Settings description / group caps | `text(25, 500 or 600)`                                                                             | Manrope 500/600, **22.7 px**                                             |
| Widget text                       | `weather_type(size, weight)` = `size / text%`                                                      | exactly `size x 1.0109` (e.g. 22 -> 22.2 px), tracking -0.015, lh 1.16   |
| Widget big temperature            | `td(72)` display 700                                                                               | Nunito 800, 74.3 px                                                      |

TV legibility floor enforced in code: no text under 18 px anywhere; inside Settings every text
draw is clamped to >= 25 px (pre-multiplier) and weight >= 500 (`view.rs:767-777`).

**User-adjustable type** (Settings > Appearance): heading font (19 choices), text font (15),
heading size 85-170 % (default 130), text size 90-150 % (default 90), headline size 70-150 %
(default 100), subtitle size 70-150 % (default 130) (`model.rs:144-145,328-331,443-448`).

### C.3 Colour system

**Neutrals actually used** (hex, alpha):

| Use                                                    | Value                                                                                                                                |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Primary ink                                            | `#F5F5F5` 1.0 (`WHITE`)                                                                                                              |
| Secondary ink                                          | `#FFFFFF` 0.62-0.74 (settings values/descriptions 0.62, hints 0.68-0.74)                                                             |
| Tertiary / group caps                                  | `#FFFFFF` 0.55                                                                                                                       |
| Inactive nav label                                     | `#EEEEEE` 0.73                                                                                                                       |
| Date                                                   | `#F0F3F6` 0.82                                                                                                                       |
| Headline subtitle                                      | `#F5F5F8` 0.85                                                                                                                       |
| Dark ink on accent                                     | `#121519` (auto) / `#15171B` (white focus)                                                                                           |
| Glass tint                                             | `#181A1E` at **0.34** over frost, **0.66** when nothing to blur (`view.rs:1951-1953`)                                                |
| Glass edge                                             | 1 px `#FFFFFF` 0.08                                                                                                                  |
| Settings cell rest                                     | `#FFFFFF` 0.07                                                                                                                       |
| Group plate                                            | `#FFFFFF` 0.035                                                                                                                      |
| Inner plates on widgets                                | `#FFFFFF` 0.13-0.14, edge `#FFFFFF` 0.10                                                                                             |
| Tile hairline                                          | 1 px `#FFFFFF` 0.063 (tiles), 0.06 (posters)                                                                                         |
| Loading skeleton tile                                  | `#FFFFFF` 0.06, radius 19.2                                                                                                          |
| Poster placeholder                                     | `#3A3D44` / `#34373E` alternating                                                                                                    |
| Legacy pill (keyboard keys, toast close, options rows) | rest `#171C20` 0.72, selected `#303438`, edge `#FFFFFF` 0.07, focus fill gradient `#FAFAFA` -> `#E5E5E5`                             |
| Modal scrim                                            | `#080B12` 0.70 (options/keyboard), `#000000` 0.60 (device detail), `#050608` 0.62 (widget detail), `#000000` 0.50 (widget edit mode) |
| Video wallpaper scrim                                  | `#04090F` 0.23 full screen                                                                                                           |
| Home floor gradient                                    | rect (0,300,1920,780): `#000000` 0 at top -> 0.60 at bottom                                                                          |
| Status green                                           | `#30D158` ("Connected" in Inputs)                                                                                                    |
| Trend up / down                                        | `#8FE3A8` / `#FFA98F`                                                                                                                |
| LIVE dot                                               | `#FF6B5E`                                                                                                                            |
| Splash / window clear                                  | `#000000`; app icon panel `#25272D`                                                                                                  |

Palette on the case-study page [page]: `E8E46C`, `A9DE96`, `090C10`, `1E252E`, `2F6FD6`, `EEF2F5`,
described as graphite plus one citrus gradient. These are presentation swatches; they do not match
the code constants one for one (the code's Citrus is `#FFE94A -> #3FD3FF`).

**Accent system** (`src/model.rs:113-193`). One accent at a time, either a solid or a 2-stop
gradient. Stored as `{kind: "solid"|"gradient", id: "<Name>", use_focus, use_nav, use_headline}`.
Default: gradient **Citrus**, all three "use" flags on. An invalid saved accent normalises to Aurora.

| Solid  | Hex       |     | Gradient             | From      | To        |
| ------ | --------- | --- | -------------------- | --------- | --------- |
| Blue   | `#4D9DF7` |     | Aurora               | `#A978FF` | `#3FA2FF` |
| Indigo | `#7F7DE8` |     | Sunset               | `#F95B7D` | `#FAB942` |
| Purple | `#C77FEA` |     | Mint                 | `#46E5AF` | `#42ADF1` |
| Pink   | `#F2677F` |     | Flamingo             | `#F760A8` | `#FCBB97` |
| Orange | `#F5B04A` |     | **Citrus** (default) | `#FFE94A` | `#3FD3FF` |
| Green  | `#5CCB79` |     | Ruby                 | `#EC447B` | `#8E54DC` |
| Teal   | `#7FCDEB` |     | Gold                 | `#FAD750` | `#F79445` |
| White  | `#F2F2F5` |     | Silver               | `#F7F8FA` | `#9EABBA` |

Rules:

- Gradients are always drawn at 135 degrees (top-left = first colour).
- **Ink on accent** is chosen by contrast: relative luminance (sRGB-linearised, 0.2126/0.7152/0.0722)
  averaged over both stops; if mean > 0.21 use `#121519`, else `WHITE` (`view.rs:1035-1049`).
- Changing accent cross-fades both stops per channel over **0.200 s** (`state.rs:1356-1372`).
- `use_nav` off: the selected nav pill becomes a white gradient `#FAFAFA -> #E5E5E5` with ink `#15171B`.
- `use_focus` off: Settings focus fill becomes solid white with `#15171B` ink (`tvos_settings_view.rs:120-137`).
- `use_headline` off: highlighted headline words use a weather-category colour instead
  (cold `#7DB9FF`, hot `#FFB651`, rain/snow/thunder `#9BDBFA`, cloudy/fog `#C4C7D3`,
  clear-nice `#FF859D`, default `#FFA66C`) (`view.rs:1749-1762`).
- **The one-filled-element rule** (stated in comments at `view.rs:2221-2223, 2249-2250`,
  `widgets_view.rs:1621-1623`): on any screen only the _focused_ element is filled with the accent.
  A _chosen but unfocused_ element (selected tab, device that is on, checked row) gets a **2.5 px
  accent outline** inset by 1.25 px, never a fill. The top navigation pill is the deliberate
  exception: it is always filled.

How the user picks it: Settings > Appearance shows a row of 8 solid swatches under "COLOR" and 8
gradient swatches under "GRADIENT" (72 px circles, see C.9), then three On/Off rows under
"USE ACCENT FOR": Focus ring, Navigation, Headline word. A live miniature on the left updates.

### C.4 Glass, blur and shadows

**The glass plate** (`Scene::glass`, `view.rs:280-308`) is the single dark surface of the UI
(navigation, header circles, Apps filter bar, settings panels, popups, toast):

1. the frosted background image under the rect,
2. fill `#181A1E` at 0.34 (0.66 if there is no frost source),
3. 1 px inside edge `#FFFFFF` 0.08.

**Frost is not a live blur** (`renderer.rs:1420-1500, 2776-2790`). Once per wallpaper the full
screen image is: resized to **240 x 135** (triangle filter) -> Gaussian blur **sigma 3** at that
size -> saturation boosted **x1.7** around Rec.709 luma. That 240x135 texture is stretched back to
full screen with bilinear filtering and sampled with screen-space UVs
(`u = x/1920, v = y/1080`), so every plate shows the correct part of the blurred wallpaper.
Equivalent full-resolution blur is roughly sigma 24 px (3 x 8). For speed the plate fill is then
baked into a second 240x135 texture (`frost*tint*(1-a) + fill*a`) so a plate is a single textured
quad. For **video** wallpaper the GL layer cannot read the hardware video plane, so frost samples
the clip's bundled first-frame **still**, tinted to 0.6 brightness (`view.rs:693-708`). Glass over
moving video therefore shows a static blurred frame. On a popup over a scrim the frost is dimmed
by `keep = 0.3` (`view.rs:3921, 4005`).

**Shadows** (`out.shadow(rect, radius, blur, y_offset, alpha)`, always black):

| Element                                | blur     | y                 | alpha        |
| -------------------------------------- | -------- | ----------------- | ------------ |
| Nav bar, Apps filter bar, pills        | 18       | 4                 | 0.06         |
| Header circle (rest -> focus)          | 8 -> 24  | 2 -> 10           | 0.06 -> 0.30 |
| App tile (rest -> focus)               | 26 -> 40 | 8 -> 12           | 0.14 -> 0.24 |
| Poster card (rest -> focus)            | 26 -> 40 | 8 -> 12           | 0.16 -> 0.26 |
| Focus "lift" pool under a focused card | 90       | 16 (rect inset 8) | 0.30 x level |
| Widget plate                           | 24       | 8                 | 0.16         |
| Settings panel                         | 24       | 8                 | 0.20         |
| Settings focused cell                  | 24       | 8                 | 0.30 x level |
| Accent swatch                          | 14       | 4                 | 0.26         |
| Toast, reorder hint                    | 40       | 8                 | 0.33 / 0.30  |
| Options popup                          | 120      | 25                | 0.47         |
| Keyboard panel                         | 90       | 20                | 0.45         |
| Device detail panel                    | 60       | 24                | 0.45         |
| Widget full-page panel                 | 80       | 30                | 0.50         |
| Dragged widget                         | 80       | 34                | 0.60         |

Design note from the code (`view.rs:382-384`): the focus halo is deliberately a neutral black
shadow; "colored glows looked cheap". On the Apps grid resting tiles skip their shadow entirely to
keep frame time down while a sheen animates (`view.rs:1337-1347`).

### C.5 Screen: Home

Regions at rest (page scroll 0). Home content is drawn 40 px lower than its nominal grid
(`HOME_DROP`, `view.rs:1949`), which the numbers below already include. All verified against
`docs/screenshots/home.jpg` [shot].

```
y=44..112    header: clock (left), navigation pill (centre), round buttons (right)
y=250..294   widget text line (right of headline), items 22 px
y=308..      headline (1-2 lines) + subtitle, x=84, wrap width up to 1140
             video caption 34 px under the subtitle, 48 high
y=310..632   widget blocks, right-aligned to x=1836
y=672..710   "Favorite apps" title (38 high), 20 gap
y=730..884.4 favourites strip, tiles 270x154.4 at x = 84 + i*296.4
y=931.4      first stack title; cards start at 989.4 (poster 405 high, so cut by the screen edge)
```

- **Background floor**: vertical black gradient from y=300 (alpha 0) to y=1080 (alpha 0.6) under
  the rows so cards read on any wallpaper (`view.rs:709-719`).
- **Top fade**: scrolled content dissolves between y=150 and y=206 (`EdgeFade([150,206,2000,2001])`),
  so rows never collide with the clock; the bottom is open and posters run off the screen edge.
- **Clock**: rect (84, 49.5, 760, 78). 12-hour `h:mm AM/PM` by default (`hour_24: false`,
  `show_seconds: false`); 24-hour is `HH:MM` in English, `H:MM` in other languages; seconds
  optional (`i18n.rs:223-258`). Chinese 12-hour uses the prefix form.
- **Date**: at y = 44+8+52+14 - 0.41x27 = 106.9, `"MONDAY, OCTOBER 26"` (English upper-cased
  "Weekday, Month D"; German "Montag, 26. Oktober", etc.), colour `#F0F3F6` 0.82.
- **Headline** (`draw_rude_phrase`, `view.rs:1707-1874`): x=84, top 308; wraps at
  `clamp(zone_left - 44 - 84, 520, 1140)` so it stops 44 px before the widgets; max two lines;
  line step = size x 1.03. Words are placed one by one; highlighted words (every swear word, or one
  weather keyword from a fixed list: oven, fridge, grey, snow, sun, rain, wind, cold, fog, hot,
  night, thunder) take the accent, **letter by letter**: letter i of n gets
  `mix(from, to, 0.55 * i/(n-1))`, i.e. only the first 55 % of the gradient per word.
  Subtitle sits at `last_line_bottom - 4`, up to 2 lines, wrap 1250 (or the headline wrap if
  narrower), soft white `#F5F5F8` 0.85.
  When the phrase changes, old and new cross-fade over **0.42 s**.
- **Classic greeting** (alternative style): "Good morning." / "Good afternoon." / "Good evening."
  / "One more moment." (00-04 h), with optional ", {name}" (`i18n.rs:85-98`). Note a quirk: the
  code asks for 90.4 px but the `text()` snapping turns it into the 108 px Hero token in a 95 px
  box, so this path is probably visually untested. Splendid should size it like the headline.
- **Video caption** (`view.rs:1605-1698`): the current clip's name ("Windy Mountain Top") at x=84,
  34 px under the subtitle, 48 high, white at 0.72. It is focusable. Focused, it grows into a
  capsule (radius 24) filled with the accent, with a chevron at each end (22 px icons in 44 px
  slots, 18 px side padding); Left/Right switch clips; **OK hides the whole interface** (see C.11).
  Names wider than the slot marquee: pause 1.6 s, scroll at 40 px/s, pause 1.6 s, restart.
- **Widget zone**: 3 columns ending at x=1836: column lefts 973.2 / 1269.6 / 1566. Blocks pack
  left to right but the group is right-aligned (`widgets.rs:301-327`). Above the blocks a single
  text line of up to 3 items at y=250 (see E).
- **Favourites title**: "Favorite apps", x=84. It rests at y=672 and is pushed down only by a
  taller headline: offset = max(caption_bottom + 36 - 548, 84, 0) (`view.rs:2074-2077`).
- **Favourites strip**: one horizontal row, never wraps. Default favourites when the user has none:
  the first installed of Netflix, YouTube, Apple TV, Disney+, Prime Video, Live TV, padded to six
  with the first apps alphabetically (`model.rs:360-385`). App names under tiles are **off** on
  Home by default. Horizontal scroll snaps to whole tiles.
- **Stacks**: each visible stack is a title row (`name` + grey "· Source") and one horizontal row
  of up to **20** cards plus a final glass "View Library" card (`stacks.rs:59`). Row pitch
  vertically = 38 + 20 + card height + 48.
- **Empty favourites**: glass card (84, y-11, 1752, 258.7), radius 28, 40 px heart icon, title
  "Make room for your favorites." (30/600), hint "Find an app you love. Hold OK to pin it here."
  (22/400, white 0.72), and a 64 px-high pill button "Explore apps".
- **Loading**: six skeleton rects 270x154.4 radius 19.2, `#FFFFFF` 0.06.
- **Mini music player**: while Jellyfin music plays, a glass capsule 780x80 at y=160,
  right-aligned to x=1836 (under the header circles): 60 px round cover, scrolling title,
  artist · album, progress, and five 56 px round buttons (shuffle, previous, play/pause, next,
  repeat) (`mini_view.rs:1-60`).

### C.6 Header (all pages)

- **Navigation bar** (`view.rs:582-618, 1090-1135`): glass capsule, top 44, height 68, radius 34,
  horizontally centred. Inner padding 8 on every side; tabs 52 high, radius 26, gap 4; each tab
  width = label width + 2x28, minimum 104. Tabs: Home, Apps, [Smart Home], Settings. Smart Home
  appears only when a server is configured and "Show Smart Home tab" is on.
  [shot] with all four tabs the bar spans about x=691..1229.
- **Selected pill**: one accent-filled capsule that **slides** between tabs (position and width are
  eased, see D). Label colour is blended per tab by how much of the tab the pill currently covers:
  `mix(#EEEEEE@0.73, ink, overlap/tab_width)`, which gives a smooth ink change while the pill
  travels (`view.rs:1127-1131`). No outline, no separate focus ring: "the fill itself is the
  selection and focus cue".
- **Round header buttons** (`view.rs:1185-1270`): 68 px circles at y=44, right-aligned to x=1836,
  gap 16, laid out right to left: slot 0 = TV settings (opens LG's `com.palm.app.settings`,
  "sliders" icon), then one per visible HDMI input (icon by device name: playstation, apple-tv,
  usb, console, computer, streamer, else generic hdmi; `view.rs:3788-3817`). Icon 30 px (38 for the
  Apple TV mark), ink white 0.92. Rest: glass. Focus: grows 2.7 px each side, glass cross-fades to
  the accent fill, ink flips to accent ink, shadow deepens, and (D-pad only) a caption appears
  12 px below: 20 px/600, white 0.95, e.g. "PlayStation 5 · HDMI 1", clamped to stay 24 px inside
  the right screen edge.
- Input visibility per input: Auto (shown when it sends a picture, or is plugged in if signal is
  unknown), On, Off (`model.rs:387-395`).

### C.7 Focus behaviour (the core of the look)

There are three focus treatments. All are driven by one eased value per target, `level` in 0..1
(`state.rs:999-1070`), plus a spring `pop` for cards.

**1. Cards (app tiles, posters)** (`view.rs:1281-1478`, `stacks_view.rs:78-131`):

- scale: `1 + 0.07 * pop` for app tiles, `1 + 0.06 * pop` for posters, about the centre.
  `pop` is a damped spring that overshoots about 20 % and settles at 1 (formula in D).
- ring: **3 px** accent stroke drawn _outside_ the card (`rect.inset(-3)`, radius + 3), diagonal
  gradient for gradient accents, alpha = level (`view.rs:361-381`).
- shadow grows (table in C.4) plus the 90-blur black "lift" pool.
- **sheen**: one diagonal light sweep across the card, starting 40 ms after focus, 0.4 s long,
  peak `#FFFFFF` 0.14 (D).
- pressed (OK held down): whole tile multiplied to 0.85 brightness.
- caption (when names are shown): weight 450 -> 550, colour `#ECECEC` 0.66 -> `#FFFFFF`.
- no outline-only state; comment: "App tiles show focus by zoom, sheen and lift".
- [shot] a focused 270-wide tile measures about 292 px including the ring.

**2. Fill-on-focus controls** (settings rows, pills, round buttons, smart-home tiles and buttons,
header circles, close buttons): rest = glass or `#FFFFFF` 0.07; focus = accent fill at alpha
`level` over the resting surface, ink blended `mix(white, accent_ink, level)`. Settings rows do
**not** scale (scale is hard-coded to 1 at `tvos_settings_view.rs:100`). Smart-home tiles scale
`1 + 0.035 * level`.

**3. Outline-on-focus** for things whose content must stay visible: widget blocks and tiles inside
widgets use the same 3 px outside ring without scaling; camera tiles and the brightness slider use
a 1.5 px accent hairline (`accent_ring`, `view.rs:346-360`); accent swatches get a 5 px gap ring in
`#181A1E` plus a 4 px accent ring at 10 px out, and scale `1 + 0.12 * level`.

Initial focus: on launch the first favourite tile (`state.rs:1659`); on entering Settings the
navigation tab keeps focus and "the row lights up only on Down" (`state.rs:1450`).

### C.8 Screen: Apps

[shot `apps.jpg`]

- **Filter bar** (`view.rs:2318-2358`): glass capsule at (84, 184), height 56, inner padding 4,
  tab height 48, tab width = label + 48, gap 4. Tabs: All, Streaming, Music, Gaming, Utilities,
  and Hidden (only when something is hidden). Focused tab = accent fill; selected-but-unfocused =
  2.5 px accent outline; others `#EEEEEE` 0.73. With the D-pad, **moving onto a tab selects it**
  (no OK needed); pointer hover does not (`state.rs:1028-1037`).
- **Search field**: (1532, 184, 304, 56), radius 48 (i.e. a capsule), glass; 20 px search icon at
  x+21; placeholder "Find an app" `#EEEEEE` 0.73. Focused: fill `#303438`, 1 px white 0.70 edge
  plus a 3 px `#FFFFFF` 0.063 halo. A 26.4 px clear button appears when there is a query.
  OK opens the keyboard (system keyboard on TV).
- **Grid**: 6 columns, first row at y=290, tiles 270x154.4. Row pitch = 154.4 + 38.4 = 192.8
  without names, or 154.4 + 18.4 + caption (>= 49.28) + 38.4 with names (names are **on** in Apps
  by default). Favourites are listed first in favourite order, then alphabetical
  (`state.rs:1479-1488`). Favourited tiles carry a 16 px filled heart at (right-27.2, top+11.2),
  white 0.9.
- **Top fade** between y=108.8 and y=152.8; bottom open.
- **Categories** come from a curated allow-list of 38 exact app ids (`src/branding.rs`); everything
  else is "Utilities", with word-boundary keyword fallbacks for kodi / moonlight / game / hbchannel
  (`model.rs:46-71`).
- **Tile faces**, three kinds (`view.rs:1349-1410`):
  1. curated brand: a pre-rendered gradient surface PNG (540x309, per-brand two-stop diagonal
     gradient plus a faint white sheen, colours listed in `tools/assets.mjs:172-216`) with the
     vector logo centred at a per-brand width ratio and height;
  2. other apps: flat card filled with a colour **sampled from the app's own icon** (always opaque),
     icon drawn at 68 % of the tile, inset 16 % each side;
  3. no icon: gradient `#4E5C6B -> #243C4E` with a 41.6 px generic glyph and the title (18.4 px).
- Empty states: glass card (84, 259.2, 1752, 304) with a grid icon; titles such as "noMatches",
  "noHidden", "findingApps" from `assets/messages.json`.

### C.9 Screen: Settings

[shots `settings-general.jpg`, `settings-appearance.jpg`, `appearance-colors.jpg`,
`settings-stacks.jpg`, `settings-inputs.jpg`, `settings-system.jpg`, `settings-smart-home.jpg`,
`wallpaper-sources.jpg`, `wallpapers.jpg`]

**Frame** (`tvos_settings_view.rs:13-55`): two glass panels, both top **184**, radius **28**,
shadow 24/8/0.20:

- left "preview" panel: x=84, width **700**;
- right "list" panel: x=**832**, width **1004**;
- shared height: clamp(content, **568**, **808**); root level = 2x32 + 8x80 + 7x12 = **788**.
  The panels never move, slide or fade. When the page changes only their **height** eases
  (0.220 s) and the content inside cross-fades and cascades (D).

**Rows** ("cells", `tvos_settings_view.rs:186-302`): x=864, width 940, height **80** (104 with a
description), vertical step **92**, radius **16**, rest fill `#FFFFFF` 0.07.

- label at x+32, 31/500, vertically centred (or y+17 with description);
- value right-aligned, 29/500, white 0.62, ending 83 px from the right edge when followed by a
  chevron/check, else 29 px;
- description 25/500 white 0.62 at y+61 (or y+47 for rows <= 90 high);
- chevron: the character "›" at 37 px in a 31x48 box, 51 px from the right, white 0.45;
- check mark: 36 px circle, accent outline with white tick; on the focused row a dark 3 px ring;
- focused: accent fill (alpha = level) + shadow 24/8/0.3, ink flips to accent ink;
- checked but unfocused: 2.5 px accent outline around the row.
- Group headings: caps, 25/600, white 0.55, e.g. "COLOR", "GRADIENT", "USE ACCENT FOR",
  "CONNECTED", "NOT CONNECTED", "ROOT FEATURES".

**Left panel**: an animated illustration per section (`src/settings_art.rs`, 1132 lines of
procedural vector art: a clock card with language chips and a motion toggle for General, HDMI
ports with a cable for Inputs, a chip labelled with the SoC for System, device tiles for Smart
Home, poster rows for Stacks, a font specimen and swatches for Appearance), then a centred title
(31/600) at `panel_bottom - 154` and a one-line hint (25/500, white 0.68) 52 px below.
On sub-levels a **56 px round Back button** sits 24 px inside the panel's top-left.
The page has no title bar and no breadcrumbs: "the permanent navigation and preview identify the page".

**Structure and every option** (root order is `SECTION_ORDER = [0,1,6,7,2,3,4,5]`,
`state.rs:46`; root rows show a value on the right):

| #   | Root row (value shown)          | Contents                                                                                                                                                                                                                                                                                                                                                                                                                               | Defaults                                                                                                                                                    |
| --- | ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | **General**                     | App names > _Show on Home_ / _Show on Apps_; Clock > _Clock format_ (12-hour / 24-hour), _Time format_ (HH:MM / HH:MM:SS); _Reduced motion_ (On/Off toggle row); Language (English, Deutsch, Simplified Chinese, Espanol, Portugues (Brasil)); Greeting > _Greeting style_ (Classic / Rude), _Name_ (keyboard), _Clear name_                                                                                                           | names Home **off**, Apps **on**; **12-hour**; **HH:MM**; reduced motion **off**; **English**; style **Rude**; name empty                                    |
| 2   | **Wallpaper** ("Video"/"Photo") | _Type_ (Photo / Video); _Videos_ "N of 289" > sources (Apple, Amazon, Aerial Community, RobinFrcd), each with category rows with a thumbnail and "17 of 20", tri-state check on the source; a category opens a 4-column clip grid with per-clip check marks and "Select All"; _Shuffle_ On/Off; _Play Next Clip_. Photos: 9 stills (Slate, Midnight, Prism, Monument Valley, San Francisco, Summit, Forest, Yosemite, Northern lights) | background **`dunes`** photo; all sources enabled; shuffle **on**. (Note: the code default is a photo, the README screenshots all show video.)              |
| 3   | **Appearance** (accent name)    | COLOR 8 swatches; GRADIENT 8 swatches; USE ACCENT FOR: Focus ring, Navigation, Headline word; UI resolution (Auto / 4K / 1440p / 1080p); Heading font; Text font; Heading size; Text size; Headline size; Subtitle size; Navigation sounds; Screensaver (Off, 5, 10, 15, 20, 30 min)                                                                                                                                                   | **Citrus**; all three **On**; **1440p**; **Nunito**; **Manrope**; **130 %**; **90 %**; **100 %**; **130 %**; sounds **On**; screensaver **10 min**          |
| 4   | **Stacks**                      | List of stacks (name -> source), "Add Stack" > source (Moonlight / Jellyfin / Plex) > sign-in page with QR; per stack: Row/Category or Collection, Card shape (Poster 2:3, Square, Wide 16:9), Show on Home, Move up, Move down, Sign out / Unpair, Remove                                                                                                                                                                             | none                                                                                                                                                        |
| 5   | **Widgets** ("3 on Home")       | Edit layout on Home; Text line (which of Weather / Crypto / Smart Home, max 3); Add widget (kind + size S/M/L/Text, "Add to Home"); Weather (show, location search, unit); Crypto (Exchange, Coins, Main coin, Quote currency USD/EUR/USDT, Change period 1 hour/24 hours/7 days/1 year, Refresh 15/30/60/300 s); HDMI input (Input on M widget, Hide inputs without signal, Names and logos); Smart Home (Camera, Devices, Sensor)    | text line: Weather, Crypto, Smart; blocks: Weather **M** + Crypto **S**; Binance; BTC/ETH/SOL; USD; 24H; **30 s**; weather **on**, no location, **Celsius** |
| 6   | **Inputs**                      | Per HDMI input: mode On / Off / Auto (with "Always", "Never", "When connected" descriptions), Rename, Clear name; grouped CONNECTED / NOT CONNECTED; "Refresh inputs"                                                                                                                                                                                                                                                                  | **Auto**                                                                                                                                                    |
| 7   | **Smart Home**                  | Not connected: Connect (QR pairing). Connected: status card, _Show Smart Home tab_, Devices "17 shown", Cameras "2 shown", Scenes "5 shown" (each a picker with Recommended / All / None shortcuts), Sign out                                                                                                                                                                                                                          | tab off until paired; pairing turns it **on** automatically (`state.rs:923-925`)                                                                            |
| 8   | **System** (version)            | Refresh apps & inputs; Quit app; Original LG Home; Video library full screen (launches the aerials app); with root: ROOT FEATURES > _Open Luma at power on_ ("Instead of the last input or LG Home"), _LG Home Auto Launch_ ("Keep Off ...")                                                                                                                                                                                           | n/a                                                                                                                                                         |

Hidden preference without UI found: `luma_player: true` ("Play opens Luma's own player"),
`video_shuffle_seed`, `auto_ui_cap`.

**Appearance page geometry** (`tvos_settings_view.rs:1020-1498`): swatches are **72 px** circles,
8 per row spread so the row spans the list width exactly (step = (940-72)/7 = 124), first row at
y+58 under its heading, 44 px between a swatch row and the next heading; selected swatch shows a
check icon (dark on White/bright gradients). The left panel shows a 636x357.75 miniature of Home
(radius 18, darkened by black 0.35) with a mini nav bar at 0.7 scale, a headline whose second part
takes the accent, and four mini tiles, the first with the focus ring; below it the accent name
(31/600) and "Gradient · focus ring, navigation, headline" (25/500, white 0.67).

**Wallpaper clip grid** [shot `wallpapers.jpg`]: one full-width panel (84..1836), header with the
round Back button, "23 of 31 selected", and a "Select All" button on the right; 4 columns of
16:9 thumbnails about 408x230, radius 12, clip name below (about 24 px), a 32 px check circle in
each thumbnail's top-right corner; focused thumbnail gets the accent ring. Hold OK on a clip sets
it as the current wallpaper (`state.rs:3220-3236`); hold OK on a category toggles the whole
category (`state.rs:3186-3207`).

### C.10 Popups

- **App options** (`view.rs:3908-3998`): centred glass panel **600** wide, radius 32, on a
  `#080B12` 0.70 scrim. Title = app name (38/600, up to 440 wide), category below (22/400, white
  0.64), 56 px round close button top-right, then two rows 72 high, 16 apart, full pill radius:
  "Add to favorites"/"Remove from favorites" (heart icon) and "Hide app"/"Show app" (eye icon),
  26 px icons at x+28, label at x+72 (24/500). Rows use the legacy pill style (white focus fill,
  not accent). A toast confirms the action.
- **On-screen keyboard** (desktop fallback; the TV uses LG's system keyboard through SDL text
  input): panel (350, 290, 1220, 530), radius 27.2; 40 keys in a 10x4 grid, key 101.6x60, pitch
  115.6 x 74, starting (389, 474): A-Z, 0-9, Space, Delete, Clear, Done (`state.rs:417-421`).
- **Toast** (`view.rs:4073-4151`): glass capsule centred, bottom edge 56 px above the screen
  bottom, min height 80, width clamp(text + 192, 360, 1600), radius min(40, h/2); 28 px sparkles
  icon at x+32, text 22/500 lh 1.4, 48 px round close at right-24. Lives **5 s**, enters and
  leaves with a 12 px vertical slide + fade (0.28 s).
- **Reorder hint** (only while moving a favourite): glass capsule 64 high at bottom-56, text
  "← → Move OK Done" (22/500, white 0.86). There are otherwise **no key-hint legends**
  anywhere; the code comments call this out as deliberate.

### C.11 Navigation model

**Keys** (`src/main.rs:3128-3232`, `development.md:81-98`):

| Input                                                   | Action                                                                               |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Arrows                                                  | Move focus; auto-repeat allowed along rows; on the top navigation one press per page |
| Up/Down held in long lists (Settings, Smart Home)       | 1 row per repeat, 2 after 1.2 s, 4 after 2.5 s                                       |
| OK / Enter                                              | Activates on **release**                                                             |
| OK held **600 ms**                                      | Context action (below)                                                               |
| Back (webOS key 461, SDL webOS back, Escape, Backspace) | One level out                                                                        |
| Menu / M / right-click                                  | App options for the focused app                                                      |
| F5                                                      | Reload inventory (desktop)                                                           |

**Spatial focus search** (`state.rs:3078-3163`): among all controls on screen, score each
candidate in the pressed direction as `primary_distance + 2 * cross_distance`, plus a 10000 penalty
when the cross-axis offset is at least half the combined size (no overlap); pick the minimum;
candidates must be more than 1 px away along the primary axis. Header controls (y < 150) never
take an Up move except the current page's own tab. Special cases layered on top: the nav row
(Left/Right change **page** immediately, the leftmost tab is a wall, Down enters content);
the Apps grid uses index arithmetic (+-6) so off-screen rows are reachable; Left at the left edge
of a Settings sub-level goes Back.

**Scroll-into-view** (`state.rs:1825-1970`): after every D-pad move the page scroll target is
adjusted so the focused control sits between a top line (Home 272, Apps 164.8, Smart Home 186,
Settings lists 208) and a bottom line (screen bottom - 64 on Home/Apps/Smart Home; 936 in
Settings lists). Horizontal rows advance by whole cards so the leftmost visible card always
aligns to x=84. Leaving a row sends it gliding back to its first card. Returning to Favourites
or the caption resets the page scroll to 0. Pointer hover never scrolls.

**Back ladder** (`state.rs:4831-5039`), each press does exactly one thing:
wake from clean-wallpaper mode -> cancel reorder -> close screenshot viewer / game / album /
player panel / movie card -> close popup or keyboard (keyboard commits its text) -> close library
-> close camera menu / camera / device detail -> leave a Settings sub-page -> pop one Settings
level -> from page content, focus that page's own tab -> from a non-Home tab, go to Home ->
on Home with focus on the nav, **quit Luma** (`Effect::Quit`).

**Hold OK (600 ms)** (`state.rs:3182-3247`):

- Home, on a favourite: enter **reorder mode**. The moving tile shows a small dark capsule
  (75.2x24, `#101318` 0.79) with left/right arrows at its bottom centre; all other tiles fade to
  0.48; Left/Right swap it with its neighbour (saved on every move); OK or Back finishes without
  launching.
- Apps, on an app: open the options popup (favourite / hide).
- Smart Home device: open the detail panel (brightness). Camera: menu with Hide/Show.
- Home widget: enter widget edit mode.
- Wallpaper category / clip: see C.9.

**Hiding apps**: via the options popup; hidden apps disappear from Home and from every filter
except "Hidden", where the same popup shows "Show app".

**Clean-wallpaper ("ambient") mode** (`state.rs:5085-5194`): pressing OK on the video caption,
or the screensaver timeout on an idle Home, makes the whole interface fly off screen in a
staggered order, leaving only the wallpaper and the clip name bottom-left (24 px/500, white 0.82
with a black 0.35 copy offset 1.5 px, at x=84, y=976). Any key or click brings it back; Left/Right
change clip without waking the UI.

**Pointer (Magic Remote)** (`main.rs:2870-2910, 3240-3470, 4069-4132`):

- Pointer coordinates are letterbox-mapped to the 1920x1080 canvas.
- Hover focuses the control under the cursor (top-most control wins; scrollable content is only
  hit below y=108.8). Hover never moves or scrolls anything.
- Click activates on release if still over the pressed control; a click outside a modal closes it.
- Drag: after **12 px** it becomes a scroll; direction locks horizontal (row) or vertical (page);
  past the ends it rubber-bands at 0.35x, limited to 120 px; release throws with inertia
  (velocity clamped to +-3500 px/s, x0.92 per frame decay, -0.17 bounce at an end) and rows settle
  on a whole card (throw distance = velocity x 0.22).
- Wheel: vertical wheel scrolls the page; a sideways wheel slides the row under the cursor by
  whole cards; at an end the row "bounces" (D).
- **Edge auto-scroll**: holding the cursor within **140 px** of the left/right screen edge over a
  Home row scrolls that row at `1500 * push^1.5` px/s, where push is 0..1 towards the edge.
- While the pointer is in use, the header circle captions are hidden and D-pad reveal logic is off;
  the first key press switches back to D-pad mode.
- The clip caption's left and right halves act as previous / next when clicked.

### C.12 Wallpaper

- **Photos** (`tools/assets.mjs:79-130`): each source image is cover-cropped to 1920x1080 at a
  per-image vertical focus (0.40-0.45), optionally desaturated (0.7-0.8) and darkened (0.8-0.82),
  then **baked** with: base `#17191C`, photo at opacity 0.92, a left-to-right gradient
  `#111417` 0.42 -> 0 at 75 %, and a top-to-bottom gradient with stops
  0: `#0D1013` 0.24, 0.19: `#0E1115` 0.08, 0.35: `#0F1114` 0.35, 0.63: `#111317` 0.86,
  0.85: `#17191D` 0.92, 1: `#17191D` 0.96. JPEG quality 96. So the lower 40 % of a photo
  wallpaper is nearly black by design. Changing photo cross-fades over **0.4 s**.
- **Video** (`src/hw_wallpaper.rs`, `src/aerial_video.rs`): clips are streamed, not bundled.
  A helper process demuxes the remote H.264/HEVC file and feeds the TV's hardware decoder
  (Starfish media pipeline); the picture is on a **hardware video plane underneath a transparent
  GL surface**, so the CPU never touches pixels. Luma pre-opens the next clip. Handoff: the
  bundled first-frame still of the next clip is drawn in GL, then faded out over **350 ms** once
  the first real frame is presented (`state.rs:27-30`), under a constant `#04090F` 0.23 scrim so
  there is no brightness jump. Playlist: all selected clips, shuffled with a seeded xorshift so the
  same clip never plays twice in a row (`video_catalog.rs:111-141`).
- There is **no vignette shader**; dimming is the scrim (video) or the baked gradients (photo),
  plus the Home floor gradient.

---

## D. Motion ("calm animations")

### D.1 What the case-study page says [page]

The page has a "Design decisions" block headed "Calm is a feature" with six cards: TV-first
layout, frosted glass, one accent, type for distance, **calm motion**, native rendering. The motion
card says, in substance: easing is soft, cards lift when they take focus, scrolling brings content
into view instead of jumping, and it was profiled on the real TV so that nothing drops frames
(one phrase from it: "Profiled on the TV so nothing drops frames."). A neighbouring card adds that
Back "always steps exactly one level out". **The page gives no durations, curves or
reduced-motion rules**; I asked for them specifically and the fetch reported none. Everything
numeric below comes from the code.

### D.2 The philosophy as the code implements it (my summary)

1. **One curve, short times.** Every tween uses the same ease-out,
   `cubic-bezier(0.23, 1, 0.32, 1)` (a quint-style ease-out: fast start, long soft landing), with
   durations between 0.16 s and 0.42 s. Nothing eases in; the UI always answers the remote at once.
2. **Fade and rise, never slide sideways.** Pages cross-fade in place. The code sets the
   horizontal page offset to literally `0.` and discards the direction (`view.rs:864-866,875-876`).
   Content entering rises 12-25 px while fading in.
3. **Surfaces are steady, content moves.** Glass panels never move, fade or scale; only their
   height eases. Card surfaces appear before the bright logos on them, and leave after them, so
   there is never a white logo floating on a see-through square (`view.rs:1469-1477, 878-890`).
4. **One expressive moment, then restraint.** The first Home after launch gets a 1.18 s
   orchestrated entrance; every later tab switch is capped at 0.2 s and 16 px.
5. **Physical feedback only where the hand is.** The focused card gets a small spring overshoot
   and one light sweep; rows bounce softly at their ends and glide home when left.
6. **Everything is interruptible.** Focus tweens restart from their current value; a page change
   mid-transition re-targets from the visible frame.
7. **Idle is free.** No frame is drawn unless something is animating (`main.rs:3995-4021`).

### D.3 Tokens (`src/motion.rs:3-23`)

| Token                             | Value                                                                    | Meaning                                           |
| --------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------- |
| `FOCUS_IN` / `FOCUS_OUT`          | 0.160 s                                                                  | focus level 0<->1                                 |
| `FOCUS_POP`                       | 0.55 s                                                                   | card zoom spring                                  |
| `FOCUS_SHEEN`                     | 0.40 s                                                                   | light sweep                                       |
| `PANEL_IN` / `PANEL_OUT`          | 0.280 s                                                                  | popups, toast, widget pages, settings content out |
| `PAGE_IN` / `PAGE_OUT`            | 0.200 s                                                                  | tab change cross-fade                             |
| `STAGGER`                         | 0.040 s                                                                  | generic block stagger                             |
| `SCROLL`                          | 0.180 s                                                                  | scroll chase time constant ("96 % settled")       |
| `CARD_IN`                         | 0.340 s                                                                  | one card's entrance                               |
| `CARD_STAGGER`                    | 0.052 s                                                                  | delay per visible card, max 8 beats               |
| `CARD_RISE`                       | 25 px                                                                    | entrance rise                                     |
| `CARD_CASCADE_END`                | 0.704 s                                                                  | 0.34 + 7 x 0.052                                  |
| `ROW_STAGGER` / `ROW_CASCADE_END` | 0.048 s / 0.58 s                                                         | settings entrance bookkeeping                     |
| `FIRST_HOME_END`                  | 1.18 s                                                                   | first-launch Home entrance                        |
| `ease_out(x)`                     | `cubic-bezier(0.23, 1, 0.32, 1)`                                         | solved with 6 Newton steps + 12 bisections        |
| `progress(elapsed, d)`            | `ease_out(clamp(elapsed/d, 0, 1))`                                       |                                                   |
| `chase(cur, target, dt)`          | `cur + (target-cur) * (1 - exp(-(3.22/0.18) * dt))`, snap within 0.35 px | critically-damped style follow, no overshoot      |

### D.4 Every animation

| #   | What                            | Trigger                                | Property                                                                                                                                                                             | Duration               | Curve                                                                                                                             | Delay / stagger                                                                                                                                                                                                                      | Source                                                                                  |
| --- | ------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| 1   | Focus level                     | focus moves                            | 0->1 on new, current->0 on old; drives fills, ring alpha, shadow, ink                                                                                                                | 0.16 s                 | ease_out                                                                                                                          | none                                                                                                                                                                                                                                 | `state.rs:1021-1070`                                                                    |
| 2   | Card zoom                       | card gains focus (D-pad or hover)      | scale 1 -> 1.07 (tiles) / 1.06 (posters), overshoot                                                                                                                                  | 0.55 s                 | spring `1 - e^(-5k) * cos(10k)`, k = t/0.55; peaks about 1.21 at k=0.31, ends about 1.006                                         | none                                                                                                                                                                                                                                 | `state.rs:1010-1020`                                                                    |
| 3   | Sheen                           | same                                   | diagonal band crosses the card once; band half-width 0.22 x w, slant 0.55 x h, travel = w + 2 x half + slant, peak white 0.14, edges 0                                               | 0.40 s                 | linear                                                                                                                            | starts 0.04 s after focus                                                                                                                                                                                                            | `renderer.rs:792-846`                                                                   |
| 4   | Nav pill                        | page changes                           | pill x and width                                                                                                                                                                     | about 0.15 s to settle | exponential, rate 20/s: `p += (t-p)(1-e^(-20dt))`, snap < 0.2 px                                                                  | none                                                                                                                                                                                                                                 | `main.rs:3778-3788`                                                                     |
| 5   | Nav label ink                   | with 4                                 | colour by pill overlap                                                                                                                                                               | follows 4              |                                                                                                                                   |                                                                                                                                                                                                                                      | `view.rs:1127-1131`                                                                     |
| 6   | Page change, incoming           | tab switch                             | body alpha 0->1, no movement                                                                                                                                                         | 0.20 s                 | ease_out                                                                                                                          | none                                                                                                                                                                                                                                 | `view.rs:858-870`                                                                       |
| 7   | Page change, outgoing           | tab switch                             | frozen snapshot: text/images alpha (1-t)^2, surfaces alpha min(1, 2.2(1-t))                                                                                                          | 0.20 s                 | ease_out                                                                                                                          | none                                                                                                                                                                                                                                 | `view.rs:871-891`                                                                       |
| 8   | Tile cascade                    | every tab entry                        | per visible card: rise 25->0 px; surface alpha min(1, 2.2e); logo/caption alpha e^2                                                                                                  | 0.34 s each            | ease_out                                                                                                                          | rank x 0.052 s, rank capped at 7. Home: left to right. Apps: rank = visible row + column (diagonal wave)                                                                                                                             | `view.rs:1311-1323, 1469-1477, 2451-2486`                                               |
| 9   | First Home entrance             | first frame after launch               | fade + rise per block                                                                                                                                                                | 0.36 s each            | ease_out                                                                                                                          | headline 0.13 s / 32 px; clip caption 0.18 / 22; widget text line 0.21 / 29; widget blocks 0.21 + 0.04 x n / 29; "Favorite apps" 0.30 / 22; stack titles 0.36 + 0.12 x row / 22; stack cards 0.43 + 0.052 x (index + 2 x row), 25 px | `view.rs:430-478, 2051-2104`, `widgets_view.rs:124,136`, `stacks_view.rs:59,131`        |
| 10  | Later Home entrances            | returning to Home                      | same blocks                                                                                                                                                                          | 0.20 s - delay         | ease_out                                                                                                                          | delay capped at 0.12 s, rise capped at 16 px                                                                                                                                                                                         | `view.rs:436-454`                                                                       |
| 11  | Vertical page scroll            | focus reveal / wheel                   | scroll offset                                                                                                                                                                        | about 0.18 s           | `chase`                                                                                                                           |                                                                                                                                                                                                                                      | `state.rs:1186-1227`                                                                    |
| 12  | Settings list scroll            | same, in Settings                      | scroll offset                                                                                                                                                                        | about 0.22 s           | `chase` with dt scaled by 0.180/0.220                                                                                             |                                                                                                                                                                                                                                      | `state.rs:1188-1192`                                                                    |
| 13  | Row scroll (favourites, stacks) | focus passes the edge                  | whole-card steps                                                                                                                                                                     | about 0.18 s           | `chase`                                                                                                                           |                                                                                                                                                                                                                                      | same                                                                                    |
| 14  | Row glide home                  | focus leaves a scrolled row            | row offset -> 0                                                                                                                                                                      | 0.04 s pause + 0.40 s  | back-out with one overshoot of min(4 %, 40 px)                                                                                    |                                                                                                                                                                                                                                      | `state.rs:5042-5083`                                                                    |
| 15  | Edge bounce                     | wheel/scroll past an end               | offset = +-70 px x e^(-7t) x sin(13t)                                                                                                                                                | 0.70 s                 | damped sine                                                                                                                       | re-trigger ignored for 0.18 s                                                                                                                                                                                                        | `state.rs:1516-1544`                                                                    |
| 16  | Kinetic throw                   | pointer drag released                  | velocity x 0.92 per 1/60 s; reverses x -0.17 at an end                                                                                                                               | until < 3 px/s         |                                                                                                                                   |                                                                                                                                                                                                                                      | `state.rs:1158-1185`                                                                    |
| 17  | Rubber band                     | pointer drag past an end               | movement x 0.35, max 120 px                                                                                                                                                          | live                   |                                                                                                                                   |                                                                                                                                                                                                                                      | `state.rs:397-406`                                                                      |
| 18  | Settings content in             | entering a section / level             | fade + rise 12 px per element; rank 0 = left preview, 1 = right list block, 2+ = row index                                                                                           | 0.34 s                 | ease_out                                                                                                                          | rank x 0.052 s (max 7)                                                                                                                                                                                                               | `view.rs:780-857`                                                                       |
| 19  | Settings content out            | same                                   | old content alpha 1->0 in place                                                                                                                                                      | 0.28 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:892-902`                                                                       |
| 20  | Settings panel height           | page with a different height           | glass height only                                                                                                                                                                    | 0.22 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:789-812`                                                                       |
| 21  | Settings preview swap           | focus moves to another root row        | old illustration alpha 1->0 over the new one                                                                                                                                         | 0.16 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:903-917`                                                                       |
| 22  | Popup in (options, keyboard)    | open                                   | alpha 0->1, y +12 -> 0                                                                                                                                                               | 0.28 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:997-1016`                                                                      |
| 23  | Popup out                       | close                                  | alpha 1->0, y 0 -> +12                                                                                                                                                               | 0.28 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:1018-1028`                                                                     |
| 24  | Toast                           | notice                                 | in: fade + 12 px rise 0.28 s; hold to 5 s; out: fade + 12 px drop 0.28 s                                                                                                             |                        | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:4116-4150`                                                                     |
| 25  | Widget full page                | OK on a widget                         | alpha 0->1, y +16 -> 0                                                                                                                                                               | 0.28 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `widgets_view.rs:1614-1619`                                                             |
| 26  | Weather hour strip              | Home entry                             | each of 6 cells alpha 0->1                                                                                                                                                           | 0.40 s                 | ease_out                                                                                                                          | 0.10 + 0.05 x i s                                                                                                                                                                                                                    | `widgets_view.rs:482-487`                                                               |
| 27  | Sun glow                        | clear/partly sky                       | glow sprite scale 1 + 0.06 x sin(1.2 t)                                                                                                                                              | continuous             | sine                                                                                                                              |                                                                                                                                                                                                                                      | `widgets_view.rs:301-316`                                                               |
| 28  | Weather sky                     | Home visible                           | clouds, rain, snow, stars drift; baked sprites                                                                                                                                       | <= 30 updates/s        | linear drifts                                                                                                                     |                                                                                                                                                                                                                                      | `weather_sky.rs:1-2`                                                                    |
| 29  | Photo wallpaper change          | pick another photo                     | new image alpha 0->1 over old                                                                                                                                                        | 0.40 s                 | **linear**                                                                                                                        |                                                                                                                                                                                                                                      | `view.rs:670-684`                                                                       |
| 30  | Video clip handoff              | first frame of next clip               | still alpha 1->0 over the live plane                                                                                                                                                 | 0.35 s                 | **linear**                                                                                                                        |                                                                                                                                                                                                                                      | `view.rs:641-659`, `state.rs:30`                                                        |
| 31  | Accent change                   | pick a swatch                          | both stops, per RGB channel                                                                                                                                                          | 0.20 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `state.rs:1356-1372`                                                                    |
| 32  | Headline change                 | weather phrase changes                 | old alpha 1->0, new 0->1, in place                                                                                                                                                   | 0.42 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `view.rs:1968-2004`                                                                     |
| 33  | Clip-name marquee               | name wider than slot                   | x offset                                                                                                                                                                             | 40 px/s                | linear                                                                                                                            | 1.6 s pause at each end                                                                                                                                                                                                              | `view.rs:1669-1689`                                                                     |
| 34  | Header circle focus             | focus                                  | grow 2.7 px, glass -> accent, caption fades in                                                                                                                                       | 0.16 s                 | via level                                                                                                                         |                                                                                                                                                                                                                                      | `view.rs:1223-1270`                                                                     |
| 35  | Accent swatch focus             | focus                                  | scale 1 -> 1.12, ring appears                                                                                                                                                        | 0.16 s                 | via level                                                                                                                         |                                                                                                                                                                                                                                      | `tvos_settings_view.rs:1047-1066`                                                       |
| 36  | Smart-home tile focus           | focus                                  | scale 1 -> 1.035, fill                                                                                                                                                               | 0.16 s                 | via level                                                                                                                         |                                                                                                                                                                                                                                      | `view.rs:4197-4212`                                                                     |
| 37  | Smart Home page entrance        | tab entry                              | each tile fade + rise 25 px                                                                                                                                                          | 0.34 s                 | ease_out                                                                                                                          | delay = clamp((y-108.8)/1080, 0, 1) x 0.36 + x/1920 x 0.12 s (top-left to bottom-right wave)                                                                                                                                         | `view.rs:4162-4175`                                                                     |
| 38  | Scene "done" mark               | scene fired                            | icon becomes a check, accent outline                                                                                                                                                 | 2 s hold               | step                                                                                                                              |                                                                                                                                                                                                                                      | `state.rs:38`                                                                           |
| 39  | Pressed state                   | OK down                                | tile brightness x 0.85                                                                                                                                                               | immediate              | step                                                                                                                              |                                                                                                                                                                                                                                      | `view.rs:1445-1447`                                                                     |
| 40  | Reorder mode                    | hold OK                                | other tiles alpha 0.48                                                                                                                                                               | immediate              | step                                                                                                                              |                                                                                                                                                                                                                                      | `view.rs:1466-1468`                                                                     |
| 41  | Ambient: caption press          | OK on clip caption                     | caption scale 1 - 0.06 x sin(pi x p)                                                                                                                                                 | 0.16 s                 | sine                                                                                                                              | then 42                                                                                                                                                                                                                              | `state.rs:5087, 5115-5123`                                                              |
| 42  | Ambient: fly-away               | after 41 or screensaver                | each element translates off and fades (alpha = 1 - k). Header up 260 px; caption and headline left 1100 px; widgets right 1100 px; favourites down 900 px; stack rows down >= 400 px | 0.32 s each            | leaving: back-in `t^2((S+1)t - S)`, S = 0.6 (2-3 % wind-up). Returning: `1 - back_out(t, 1)` (about 4 % overshoot), reverse order | 0.02 s x order; orders: header 0..2 by x, caption 1, headline lines 2..5 from the bottom line up, widgets 1.. (rightmost first), favourites 4..7 by x, stack rows 6 + 1.5 x row + x/1920; last order 12                              | `state.rs:5085-5194`, `view.rs:927-955, 2057-2096, 2206-2208`, `stacks_view.rs:135-141` |
| 43  | Title card open                 | OK on a poster                         | scrim + panel alpha 0->1, y +24 -> 0                                                                                                                                                 | 0.42 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `movie.rs:22`, `movie_view.rs:452-466`                                                  |
| 44  | Title card close                | Back                                   | alpha 1->0, y -> +12                                                                                                                                                                 | 0.22 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `movie.rs:27`                                                                           |
| 45  | Title card content              | details arrive (or after 0.5 s wait)   | blocks fade + rise 22 px, one after another                                                                                                                                          | 0.38 s each            | ease_out                                                                                                                          | 0.05 s per block; bottom-row cards enter from 160 px right, starting 0.18 s, 0.045 s apart                                                                                                                                           | `movie.rs:32-40`, `movie_view.rs:399-400`                                               |
| 46  | Title card backdrop             | image decoded                          | alpha 0->1                                                                                                                                                                           | 0.35 s                 | ease_out                                                                                                                          |                                                                                                                                                                                                                                      | `movie.rs:40`                                                                           |
| 47  | Title card side panel           | open audio/subtitles/quality           | panel transition (exact transform not read)                                                                                                                                          | 0.32 s                 |                                                                                                                                   |                                                                                                                                                                                                                                      | `movie.rs:28`                                                                           |
| 48  | Decoded picture fade            | a title-card picture finishes decoding | alpha 0->1                                                                                                                                                                           | 0.30 s                 |                                                                                                                                   |                                                                                                                                                                                                                                      | `renderer.rs:2578-2579`                                                                 |
| 49  | Library page                    | open / close                           | page transition (exact transform not read)                                                                                                                                           | 0.32 s / 0.24 s        |                                                                                                                                   | tab change waits 350 ms to settle                                                                                                                                                                                                    | `library.rs:30-32`                                                                      |
| 50  | Held Up/Down acceleration       | key repeat in long lists               | 1, then 2 (after 1.2 s), then 4 (after 2.5 s) rows per repeat                                                                                                                        |                        | step                                                                                                                              |                                                                                                                                                                                                                                      | `main.rs:3150-3156`                                                                     |
| 51  | Player controls (web)           | any key / 4 s idle                     | controls opacity; caption `bottom` 110 <-> 310 px                                                                                                                                    | 0.25 s                 | CSS `ease`                                                                                                                        | auto-hide after 4000 ms                                                                                                                                                                                                              | `player.css:97,111`, `player.js:20`                                                     |
| 52  | Player thumb (web)              | bar focused                            | 28 -> 34 px                                                                                                                                                                          | 0.12 s                 | CSS default ease                                                                                                                  |                                                                                                                                                                                                                                      | `player.css:298-306`                                                                    |
| 53  | UI sounds                       | focus or page change by key; OK        | synthesised "tock": 2100 Hz + 420 Hz, 9 ms decay, gain 0.10 (move); 1500 Hz + 300 Hz, 14 ms, gain 0.13 (select); 1 ms attack; restarting clears the queue                            |                        |                                                                                                                                   |                                                                                                                                                                                                                                      | `ui_sound.rs`                                                                           |

### D.5 Reduced motion (`preferences.reduced_motion`, Settings > General, default off)

- Focus level is binary (0 or 1); no zoom, no sheen, no spring (`state.rs:999-1019`).
- No entrance of any kind on Home/Apps/Smart Home: `enter`, `input_cascade`, tile cascade and
  `smart_enter` return immediately; rise is 0.
- Settings content still **fades** over 0.12 s, with no rise (`view.rs:849-851`).
- Scroll jumps to its target (`chase` returns target; `reveal_focus` copies goal to position).
- No rubber band, no kinetic throw, no edge bounce, no row glide (it snaps).
- Nav pill jumps. Popups open with no animation (`panel_started` is not set). Toast appears and
  disappears without animation. Title card opens at full opacity.
- Wallpaper cross-fade and video handoff end immediately.
- Marquee stays at offset 0; sun pulse off; weather sky layers hold still.
- Clean-wallpaper fly-away becomes an instant show/hide.
- There is no OS-level reduced-motion query; it is only this app setting.

---

## E. Widgets

### E.1 Widget system (`src/widgets.rs`, `src/widgets_view.rs`, `src/widgets_state.rs`)

- Four kinds: **Weather**, **Crypto**, **HDMI input**, **Smart Home**.
- Four sizes: **Text** (an item in the one-line strip above the blocks), **S** (1 column, 270 wide),
  **M** (2 columns, 566.4), **L** (3 columns, 862.8). HDMI has only M and L. All blocks are 322 high,
  radius 28. Blocks together may use at most 3 columns; the text line holds at most 3 items and
  never HDMI.
- Defaults: text line = Weather, Crypto, Smart; blocks = Weather M, Crypto S.
- A kind is only drawn when available: Weather needs "show weather" on; HDMI needs at least one
  input; Smart needs a paired server.
- OK on a Weather or Crypto block opens a **full-screen detail page**. Hold OK enters **edit
  mode**: the page dims by black 0.5, each widget gets a round "-" remove button on its top-left
  corner (44 px on blocks, 36 px on text items), an "Add widget" pill and a glass hint appear under
  the blocks, arrows move the focused block, the pointer can pick a block up (it scales to 1.03
  with a 80/34/0.6 shadow and leaves a landing placeholder where it will drop: white 0.05 fill with a 3 px white
  0.45 border), Back finishes.
- Text line geometry: items start at the zone's left edge, y = blocks_top - 60, 44 high, 40 px
  apart; icon or coin disc 26 px then 10 px gap; text 22/500 with a soft shadow copy
  (`#071325` 0.3, +2 px). Focus = 3 px accent ring on a capsule 14 px wider and 8 px taller each side.

### E.2 Weather

**Data source: Open-Meteo, no API key.** Two independent request paths.

(1) _Compact reading_ for the headline, sky mood, S/M widget (`src/weather-service.rs:113-132`):

```
GET https://api.open-meteo.com/v1/forecast
    ?latitude=<lat>&longitude=<lon>
    &current=temperature_2m,is_day,weather_code,wind_speed_10m
    &hourly=temperature_2m,weather_code,is_day
    &past_hours=24&forecast_hours=6
    &temperature_unit=celsius&timezone=auto
Headers: Accept: application/json, User-Agent: LumaNative
```

Fields read from the response (`src/weather.rs:147-236`):

```json
{
  "current": {
    "time": "2026-10-25T13:00",
    "temperature_2m": 22.1,
    "is_day": 1,
    "weather_code": 2,
    "wind_speed_10m": 4.2
  },
  "hourly": {
    "time": ["2026-10-24T13:00", "..."],
    "temperature_2m": [21.0, "..."],
    "weather_code": [1, "..."],
    "is_day": [1, "..."]
  }
}
```

Parsed into `Reading { temperature, code, is_day, wind_speed, temperature_3h_ago, hours[5] }`:
the next five hourly values after the current hour, and the temperature three hours back (used
by the headline phrases, e.g. "9° → 23°"). Valid only if temperature is within -100..70 and code
0..99.

(2) _Extended forecast_ for the L widget and the detail page (`src/widgets.rs:817-831`):

```
GET https://api.open-meteo.com/v1/forecast
    ?latitude=<lat>&longitude=<lon>
    &current=temperature_2m,apparent_temperature,relative_humidity_2m,dew_point_2m,is_day,
             weather_code,wind_speed_10m,wind_gusts_10m,wind_direction_10m,surface_pressure,
             uv_index,visibility
    &hourly=temperature_2m,weather_code,is_day,precipitation_probability
    &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,
           precipitation_sum,precipitation_probability_max
    &forecast_days=10&wind_speed_unit=ms&timezone=auto
```

Parsed into `Forecast { temperature, feels_like, code, is_day, humidity, dew_point, wind_ms,
gust_ms, wind_dir, pressure, uv, visibility_km, sunrise "HH:MM", sunset, hours[<=48], days[<=10] }`
with `Hour { day 0|1, hour, temperature, code, is_day, rain_chance }` and
`Day { weekday 0=Mon, code, max, min, rain_mm, rain_chance }`.

(3) _Location search_ (`src/weather-service.rs:98-112`), only when the user presses Search:

```
GET https://geocoding-api.open-meteo.com/v1/search?name=<query>&count=6&language=<en|de|zh|es|pt>&format=json
-> { "results": [ { "name": "...", "latitude": 48.2085, "longitude": 16.3721,
                    "admin1": "...", "country": "..." } ] }
```

Query must be at least 2 characters; up to 6 unique places are shown as rows (name + "region,
country"). The chosen `Location { name, region, country, latitude, longitude }` is saved in
preferences; cache key is `"{lat:.4},{lon:.4}"`. **No IP geolocation, ever.**

**Scheduling** (`src/weather.rs:9-11, 403-470`, `src/widgets.rs:570-590`):

- fetch only while Home is visible, weather is shown and a city is set;
- refresh every **15 min**; a cached reading younger than 15 min is reused without a request;
- cache valid up to **6 h** (kept in `.weather.json` beside preferences so a cold start shows
  the last reading at once); failure retries after **5 min** (60 s for the extended forecast while
  it has none);
- 8 s timeout (10 s for widgets), no redirects on the compact path, no proxy, reply capped at
  256 KiB (512 KiB widgets); search, forecast and cache-write run on separate workers and each
  job carries a generation id so a stale reply can never overwrite newer state.
- Worst case this is about 2 x 4 = 8 requests per hour while Home is on screen, far inside
  Open-Meteo's free-tier limits (10,000/day, 5,000/hour, 600/minute, non-commercial use only,
  per their terms page as fetched 2026-12-04).

**Units**: always requested in Celsius and kept unrounded; Fahrenheit is a display conversion
(`c * 9/5 + 32`), rounded half-up like JavaScript `Math.round`; formats "24°C" (hero) and "24°"
(compact). Wind in the detail page is m/s; pressure hPa; visibility km. Note the compact
reading's wind is Open-Meteo's default km/h (the text line divides it by 3.6).

**WMO code mapping** (`src/weather.rs:270-285`, icons from Lucide in `assets/ui-icons/`):

| Codes                          | Label key                | Icon                    |
| ------------------------------ | ------------------------ | ----------------------- |
| 0 (day)                        | clearSkies "Clear skies" | `weather-sun`           |
| 0 (night)                      | clearNight               | `weather-moon`          |
| 1                              | mostlyClear              | `weather-partly-cloudy` |
| 2                              | partlyCloudy             | `weather-partly-cloudy` |
| 3                              | overcast                 | `weather-cloud`         |
| 45, 48                         | fog                      | `weather-fog`           |
| 51, 53, 55, 56, 57             | drizzle                  | `weather-drizzle`       |
| 61, 63, 65, 66, 67, 80, 81, 82 | rain                     | `weather-rain`          |
| 71, 73, 75, 77, 85, 86         | snow                     | `weather-snow`          |
| 95, 96, 99                     | thunderstorms            | `weather-storm`         |
| other                          | currentWeather           | `weather-cloud`         |

**Sky "mood"** (`src/weather_sky.rs:56-90`) picks the card's background: Storm (95/96/99),
Snow, Rain (drizzle+rain codes), Fog, Wind (wind >= 35), Clear (0, day), Partly (1-2, day),
Night (0, night), NightCloudy (other, night), Cloudy. Each is a vertical 2-stop gradient at
**0.90 opacity** over the frost (values are 0..1 RGB as written in code):

| Mood        | Top              | Bottom           |
| ----------- | ---------------- | ---------------- |
| Clear       | 0.12, 0.40, 0.84 | 0.30, 0.58, 0.92 |
| Partly      | 0.14, 0.38, 0.78 | 0.34, 0.56, 0.86 |
| Cloudy      | 0.28, 0.36, 0.48 | 0.45, 0.53, 0.64 |
| Fog         | 0.32, 0.36, 0.42 | 0.52, 0.56, 0.62 |
| Wind        | 0.08, 0.34, 0.44 | 0.22, 0.54, 0.62 |
| Rain        | 0.17, 0.23, 0.33 | 0.30, 0.37, 0.48 |
| Storm       | 0.11, 0.09, 0.22 | 0.27, 0.22, 0.42 |
| Snow        | 0.36, 0.48, 0.64 | 0.58, 0.68, 0.80 |
| Night       | 0.05, 0.08, 0.24 | 0.18, 0.20, 0.45 |
| NightCloudy | 0.06, 0.08, 0.18 | 0.20, 0.23, 0.36 |

On top: pre-rendered soft PNG sprites generated by `tools/weather-sky-assets.mjs` (blur and
glow are baked in, never computed per frame), animated at most 30 times a second. Edge 1 px white 0.14,
shadow 24/8/0.16.

**Layouts** (all positions relative to the block rect `r`; text via `ts(size, weight)` = body font,
`td(size)` = heading font):

- **S (270x322)**: city line (18 px pin icon + name) at (22, 20); temperature `td(68)` at (22, 49);
  condition icon 84 px centred at (r.right-66, r.top+186) with a pulsing glow on clear days;
  bottom-left stack: condition `ts(20,500)`, then "H 25° L 7°" `ts(18,500)` white 0.85, 20 px
  above the bottom.
- **M (566.4x322)** [shot `home.jpg`]: city line at (20, 22); temperature `td(72)` at (20, 50);
  to its right (16 px gap) condition `ts(22,500)` at y+63 and H/L `ts(18,500)` at y+95; icon
  108 px centred at (r.right-92, r.top+92); a **six-hour strip** inset 20 from left/right/bottom,
  76 high, radius 8, fill white 0.14, six equal cells: label ("Now", "13:00"...) `ts(18,500)`
  white 0.85 at +10, value `ts(22,600)` at +36.
- **L (862.8x322)**: left column 330 wide at (26, 22): city, `td(72)` temperature, condition, H/L,
  and at the bottom "Wind 3 m/s · Humidity 45% · UV 4"; right: a panel inset 16 (radius 12, white
  0.14) with **five day rows**: label ("Today", "Tue"), 28 px icon, low (white 0.72), a 6 px range
  bar (track white 0.18, segment gradient `#9FE3F5 -> #FFD36B` positioned by the 5-day min/max),
  high.
- **Text line**: icon + "24°C · Wind 3 m/s".
- **No data**: centred `ts(22,600)` "Choose a city in Settings" / "Updating forecast" /
  "Forecast unavailable".
- **Detail page** [shot `weather.jpg`] (`widgets_view.rs:1740-2085`): panel (48, 48, 1824, 984),
  radius 40, sky background with a dark `#0A0E18` 0 -> 0.55 gradient over the lower 70 %; close
  button 64 px at (1744, 112); city at (112, 104); temperature `td(150)` at (112, 140); condition
  34/500 at y=305; "H 25° L 7° · Feels like 20°C" 22/500 at y=357; tabs Today / Tomorrow /
  10 days at (112, 420), 64 high pills, 16 apart; hourly plate (712, 196, 1096, 292) with 12
  columns (label, icon, optional rain %, temperature; the "Now" column highlighted); a "7-DAY
  FORECAST" plate on the left below the tabs; and a 3x2 grid of tiles (WIND with gusts and compass
  direction, HUMIDITY with dew point, UV INDEX with a coloured scale and Low/Moderate/High/Very
  high/Extreme, SUNSET with sunrise, RAIN mm with chance, PRESSURE hPa with visibility). Plates:
  white 0.13 fill, 1 px white 0.10 edge, radius 28; tile headers 18/500 caps, tracking 0.03,
  white 0.72, with a 20 px icon.

### E.3 Home Assistant

**Scope in Luma**: a "Smart Home" top-level tab, the Smart widget (text/S/M/L), and
Settings > Smart Home. Code: `src/smart_home.rs`, `smart_home_ws.rs`, `smart_home_pairing.rs`,
`phone_link.rs`, `smart_home_settings_view.rs`, `view.rs:4153-4930`.

**Auth: OAuth 2 authorization-code with PKCE, done on the phone; long-lived token as fallback.**
Nothing is typed on the TV.

1. Server discovery: mDNS browse of `_home-assistant._tcp.local.`, reading TXT `location_name`,
   `internal_url` (else `base_url`), `version` (`smart_home.rs:187-219`). A manual address can
   also be entered.
2. The TV opens a temporary HTTP listener on its LAN address (`http://<tv-ip>:<port>/`), alive
   only while the Connect screen is open, max **300 s** (`smart_home_pairing.rs:150-200`).
3. It shows a QR encoding
   `{server}/auth/authorize?response_type=code&client_id=http://<tv-ip>:<port>/&redirect_uri=http://<tv-ip>:<port>/auth/callback&state=<random>&code_challenge=<base64url(sha256(verifier))>&code_challenge_method=S256`.
4. The user signs in to Home Assistant on the phone; HA redirects the phone's browser to the TV's
   `/auth/callback?code=...&state=...`; state is compared in constant time.
5. The TV exchanges the code: `POST {server}/auth/token`, form body
   `grant_type=authorization_code&code=...&client_id=...&code_verifier=...`, and expects
   `{ "access_token", "refresh_token", "expires_in" }` (default 1800 s).
6. **Fallback QR** ("token paste"): opens a form served by the TV at `/token` where the user enters
   the server address and a **long-lived access token**; validated with
   `GET {server}/api/` + `Authorization: Bearer <token>`.
7. Credentials are stored in **`ha-auth.json`** next to the preferences file, mode 0600, written
   atomically, never in `preferences.json` and never logged
   (`smart_home.rs:645-691`): `{ access_token, refresh_token?, client_id?, expires_at }`.
8. Refresh: when within 90 s of expiry, `POST {server}/auth/token` with
   `grant_type=refresh_token&refresh_token=...&client_id=...`; if unreachable retry with backoff
   2 s -> 60 s (the network comes up late after TV wake); if rejected (HTTP 400-403) wait 300 s and
   show "Home Assistant session expired. Sign in again."
9. Sign out: `POST {server}/auth/revoke` with `token=<refresh_token>`, then delete the file.
   (Long-lived tokens cannot be revoked this way; the code just forgets them.)
   On success the app sets `server_url`, turns **Show Smart Home tab** on, and focuses that row.

**Transport: WebSocket for live state and service calls, REST as fallback and for cameras.**

WebSocket (`smart_home_ws.rs`), `ws(s)://<host>/api/websocket`:

```
<- {"type":"auth_required"}
-> {"type":"auth","access_token":"..."}
<- {"type":"auth_ok"}
-> {"id":1,"type":"subscribe_entities"}
-> {"id":2,"type":"get_states"}
-> {"id":3,"type":"config/area_registry/list"}
-> {"id":4,"type":"config/device_registry/list"}
-> {"id":5,"type":"config/entity_registry/list"}
-> {"id":N,"type":"ping"}                      every 25 s; reconnect if silent for 75 s
-> {"id":N,"type":"call_service","domain":"light","service":"turn_on",
    "target":{"entity_id":"light.desk"},"service_data":{"entity_id":"light.desk","brightness_pct":60}}
```

Reconnect backoff 1 s doubling to 10 s. Registries give each entity its room name
(entity area, else its device's area) and a hidden flag (any `entity_category`, `hidden_by` or
`disabled_by`).

REST:

- `GET {server}/api/states` with Bearer token (poll every 7 s only while the socket is down;
  backoff 1 s -> 10 s on failure);
- `POST {server}/api/services/{domain}/{service}` with JSON body, when the socket cannot send;
- `GET {server}/api/camera_proxy/{entity_id}` -> a JPEG (max 4 MB, must start `FF D8 FF`),
  every **8 s** for up to 4 tiles while the tab is visible, every **0.9 s** for the full-screen
  camera; written to `ha-camera-cache/`, keeping the last 4 frames. "Live cameras" are therefore
  refreshed stills, not a video stream.

**Possible bug to avoid copying [inferred].** `update_entities` (`smart_home_ws.rs:176-222`)
reads a change event as `{"c": {"<id>": {"s": "...", "a": {"+": {...}, "-": [...]}}}}`, and its
unit test feeds exactly that shape. From my recollection of Home Assistant's
`websocket_api/messages.py`, the real `subscribe_entities` diff is
`{"c": {"<id>": {"+": {"s": "...", "a": {...}}, "-": {"a": ["key"]}}}}` with `+`/`-` at the
entity level. If that is right, Luma ignores live state changes on the socket and re-broadcasts
its cached state. I could not confirm the format from a primary source in this session (the
community thread I fetched has no example). Splendid should implement the parser from Home
Assistant's source or a captured session, not from Luma.

**Entities** (`smart_home.rs:515-577`). Kept domains: `light, switch, fan, cover, lock, climate,
sensor, binary_sensor, camera, scene, script, alarm_control_panel` (max 2000). Per entity:
`{ id, name (friendly_name), state, domain, area, brightness (0-100 from 0-255), unit
(unit_of_measurement), hidden, device_class }`.

- "Useful" (shown by default): not hidden; not unavailable/unknown (cameras excepted); name does
  not contain maintenance words (battery, indicator, config, firmware, signal, rssi, linkquality,
  uptime, voltage, update, restart, identify); and one of: camera (main stream only; `_sd_stream`,
  `_sub`, `_low`... twins are dropped), light/switch/fan/cover/lock/climate/scene/script,
  temperature or humidity sensor, door/window/garage/opening/motion/occupancy binary sensor.
- **Actionable** (toggle with OK): `light, switch, fan, cover` only. Locks, climate and alarm are
  read-only; the code enforces this again in the worker with an allow-list.
- "On" means state in `on, open, opening, unlocked`.

**Service calls** (allow-list at `smart_home.rs:330-345`):

| Action                            | Call                                                                                         |
| --------------------------------- | -------------------------------------------------------------------------------------------- |
| OK on light/switch/fan            | `<domain>.turn_on` / `turn_off`, data `{"entity_id": id}`; UI flips optimistically           |
| OK on cover                       | `cover.open_cover` / `close_cover`                                                           |
| OK on scene or script             | `scene.turn_on` / `script.turn_on`                                                           |
| Up/Down in a light's detail panel | `light.turn_on` with `{"entity_id": id, "brightness_pct": v}`, v stepped by 10 within 1..100 |
| OK in a light's detail panel      | toggle                                                                                       |

**Configuring what is shown**: Settings > Smart Home > Devices / Cameras / Scenes, each a check
list of entities with three shortcuts (Recommended, All, None). An empty saved selection means
"recommended" (`selection_version: 1`). Cameras can additionally be **hidden**: their tile shows
only a heavily blurred frame (downscaled to 48x27, blur 1.5, upscaled to 480x270, blur 8, done
before the file is written) with a "Hidden" label; long-press a camera for the Hide/Show menu.

**Smart Home tab layout** [shot `smart-home.jpg`] (`view.rs:4268-4627`), x from 84, width 1752:

- **Status chips** at y=192: glass capsules 84 high, 16 apart, width = text + 116; a 56 px disc
  (white 0.16) with a 32 px icon at +14; title 22/600 at +14; value 18/500 white 0.62 at +44.
  Chips appear only when relevant: Home Assistant "Reconnecting…", Climate (first temperature
  sensor), Alarm (Disarmed / Armed · Home / Away / Night / Vacation / Arming… / Pending… /
  Triggered), Lights "N on", Security Locked/Unlocked, Doors "All closed"/"N open".
- **Scenes** row 40 px below: glass capsules 76 high, sparkles icon 24 px at +30, label 25/600 at
  +72 (max 360 wide, ellipsised), 16 apart; focus = accent fill + shadow 40/16/0.4; just-fired =
  check icon + accent outline for 2 s.
- **Cameras**: heading 28/600, then 2 columns, gap 24, each 864x486 (16:9), radius 28; states:
  picture; "Connecting…"; "Camera offline" (last picture dimmed by black 0.55 + alert icon);
  "Hidden". Focus = zoom 1.035 + accent hairline. OK opens it full screen.
- **Devices**: heading, then 4 columns, gap 24, tiles 420x132, radius 28: 60 px icon disc at +24
  (ink at 0.14), name 25/600 at x+104, y+30, value 21/500 at y+70 at 0.72 opacity ("On", "Off",
  "62%", "21.5 °C", "Unavailable"). **Focus = accent fill; on-but-unfocused = accent hairline.**
  Icons by domain: light, lock, fan, cover (door), sensor/climate (thermometer), binary_sensor
  (eye), else power.
- Empty/error card (560, 330, 800, 380): "Loading your home…", "Can't reach Home Assistant",
  or "Nothing to show yet", with an "Open Settings" button.
- **Device detail** (hold OK): centred glass panel 720 wide, radius 44; 112 px badge (accent when
  on); name 40/600; room 24/500; for dimmable lights a **vertical slider 150x320**, radius 40,
  track white 0.14, filled from the bottom with the accent, value "60%" at 56/700, hint
  "▲▼ Brightness · OK On/Off · Back Close".

**Smart widget**: Text = "Living Room Temperature 20.5° · 74 lights on"; S = one device (64 px
disc, room, name, value); M = one camera picture with a "LIVE" chip (red dot `#FF6B5E`) and name
over a bottom gradient; L = camera 400 wide + a 2x2 grid of device tiles.

---

## F. Media, player, games

### F.1 Does Luma have its own Jellyfin client and player?

Yes to both, in two parts.

**Jellyfin/Plex browsing is native** (`src/jellyfin.rs` 1528 lines, `src/plex.rs` 945,
`src/library*.rs`, `src/movie*.rs`, `src/album*.rs`, `src/music.rs`). Sign-in: Jellyfin
**Quick Connect** (`POST /QuickConnect/Initiate`, poll `GET /QuickConnect/Connect?secret=`,
then `POST /Users/AuthenticateWithQuickConnect`; the code is shown on TV with a QR; servers are
found by a UDP broadcast "who is JellyfinServer?" on port 7359 and checked with
`GET /System/Info/Public`; a phone form served by the TV accepts a typed address;
`jellyfin.rs:231-270, 399-446`); Plex **plex.tv PIN** link.
Content appears as Home stacks (up to 20 cards + "View Library"), a full library grid page (6
columns of 270x405 posters, tabs, search), and "title cards" for movies, series, albums.

**Playback on the TV is a separate web app** (`extras/player/app`, id
`com.denisefremov.luma.player`, HTML5 `<video>`, vanilla JS, 33 KB): on webOS the launcher calls
`applicationManager/launch` with all stream data in `params` (`main.rs:1460-1558`). Launch
parameters, useful as an interface sketch for a Splendid player add-on:

```json
{
  "url": "<stream url>",
  "title": "...",
  "source": "movie|series|youtube|local",
  "episodeLine": "S1 E2 · Title",
  "resumeMs": 0,
  "durationMs": 0,
  "audio": ["English 5.1"],
  "subtitles": [{ "name": "...", "url": "..." }],
  "subtitle": -1,
  "qualities": [{ "name": "1080p", "url": "..." }],
  "quality": 0,
  "id": 123,
  "prev": { "season": 1, "number": 1 },
  "next": { "season": 1, "number": 3 },
  "report": {
    "service": "jellyfin|plex",
    "base": "...",
    "token": "...",
    "deviceId": "...",
    "version": "2.2.160",
    "item": "...",
    "source": "...",
    "session": "...",
    "episodes": [{ "season": 1, "number": 2, "item": "...", "url": "...", "line": "..." }]
  },
  "music": {
    "album": "...",
    "artist": "...",
    "year": 2011,
    "cover": "...",
    "start": 0,
    "shuffle": false,
    "songs": [{ "title": "...", "artist": "...", "url": "...", "item": "...", "ms": 0 }]
  },
  "accentA": "#ffe94a",
  "accentB": "#3fd3ff",
  "accentKind": "gradient",
  "accentInk": "#121519"
}
```

Note the token and signed URLs are passed through launch params to another app; fine on a TV the
user owns, but it is a design choice Splendid should make consciously.

Progress sync (`player.js:505-555`): Jellyfin `POST {base}/Sessions/Playing`,
`/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped` with
`{ItemId, MediaSourceId, PlaySessionId, EventName:"TimeUpdate", PositionTicks: ms*10000,
IsPaused, CanSeek:true}` and header
`Authorization: MediaBrowser Client="Luma", Device="LG TV", DeviceId="...", Version="...", Token="..."`;
Plex `GET {base}/:/timeline?ratingKey=..&state=playing|paused|stopped&time=..&duration=..`.
Progress is marked every **30 s**, on pause and on exit.

There is also a **native OSD implementation** (`src/player_view.rs`, `src/player.rs`,
`src/player_backend.rs`, `native/cinema/`) with the same design; on webOS `open_player` always
takes the web-app path, so the native one is effectively the desktop preview / an earlier path.
The two are pixel-matched, which makes `player.css` the single best source of exact values.

### F.2 Player OSD design (`extras/player/app/player.css`, `src/player_view.rs`)

Canvas 1920x1080, **one padding of 88 px on every side**; right edge 1832; content width 1744.
Fonts: heading (Nunito) for titles, body (Manrope) for everything else.

```
y=72   kicker "MOVIE • JELLYFIN"                                   clock "21:07" (right)
y=105  Title (52/800 heading; 42 if too long)                      y=134 "Ends at 23:26"
y=170  episode line (25/600, white 0.8)                            y=170 close button (60 px)
...
y=846  progress bar (10 px high, full width 88..1832)
y=874  elapsed (left)                                              -remaining (right, white 0.7)
y=928  [Audio] [Subtitles] [Quality] [Chapters]            [Episode 1] [Episode 3] or [From start]
```

| Element               | Spec                                                                                                                                                                                                                                                                                                                                                               |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Top scrim             | 281 px high, black 0.55 -> 0                                                                                                                                                                                                                                                                                                                                       |
| Bottom scrim          | 519 px high (48 %), black 0 -> 0.85 (taller, from 22 %, when chapters are open)                                                                                                                                                                                                                                                                                    |
| Kicker                | 18/600, letter-spacing 0.08em, upper case; kind in the accent midpoint colour, a 5 px dot (white 0.5), service in white 0.6                                                                                                                                                                                                                                        |
| Title                 | heading 800, 52 px / 1.05, one line, ellipsis; 42 px variant                                                                                                                                                                                                                                                                                                       |
| Clock                 | 44/700 right-aligned; "Ends at H:MM" 22/500 white 0.7                                                                                                                                                                                                                                                                                                              |
| Buttons               | height 84, radius 42, padding 0 40, icon 26 + 12 gap, label 25/600; rest `rgba(255,255,255,0.09)` + 1 px `rgba(255,255,255,0.11)`; **focus = accent gradient 135°, ink = accent ink, shadow 0 16px 40px rgba(0,0,0,0.4)**; 14 px between buttons                                                                                                                   |
| Round button          | 60x60 (close), icon 24                                                                                                                                                                                                                                                                                                                                             |
| Track                 | 10 px, radius 5, `rgba(255,255,255,0.25)`; buffered `rgba(255,255,255,0.4)`; played = horizontal gradient accent A -> accent mid; with chapters the bar is split into segments with 3 px gaps                                                                                                                                                                      |
| Thumb                 | 28 px circle in the accent midpoint (mix of A and B at 0.55), ring `0 0 0 6px rgba(255,255,255,0.18)`, shadow `0 6px 18px rgba(0,0,0,0.5)`; 34 px when the bar is focused                                                                                                                                                                                          |
| Seek chip             | 38 high, radius 12, black 0.7, 23/700, centred over the hovered/seeking point; chapter name 23/700 above it                                                                                                                                                                                                                                                        |
| Times                 | 25/600; remaining prefixed with a minus sign                                                                                                                                                                                                                                                                                                                       |
| Subtitles             | centred, max 1380 wide, 38/700 line 1.25, box black 0.6, radius 20, padding 14x28; sits 110 px from the bottom, moves to 310 px when controls are visible                                                                                                                                                                                                          |
| Tracks panel          | dim black 0.45; panel (400, 96, 1120, 760), radius 44, `rgba(17,19,24,0.88)`, 1 px white 0.1, shadow `0 40px 120px rgba(0,0,0,0.6)`; title 44/800; two columns "AUDIO · N" / "SUBTITLES · N" (18/600 caps, 0.08em, white 0.55); option rows 68 high, radius 18, 26/500 white 0.9; focused row = accent fill, 700 weight; chosen row shows an accent check at right |
| "keeps playing" badge | while the panel is open: capsule 84 high at bottom 88, play/pause icon + time + "keeps playing"                                                                                                                                                                                                                                                                    |
| Loading / error       | full-screen `rgba(7,9,14,0.6)` / 0.75, heading 44/800, sub 25/500 white 0.7                                                                                                                                                                                                                                                                                        |

Behaviour: controls fade as one layer in 0.25 s and auto-hide after **4 s** without input;
the first key press only reveals them (Left/Right also seek); Left/Right = +-10 s, applied
450 ms after the last press so repeated presses accumulate; media keys: Play 415, Pause 19,
FF 417 (+30 s), Rewind 412 (-30 s), Stop 413, Back 461. Focus rows: close button / bar / bottom
buttons. Only one highlighted control at a time.

**Music "now playing"** [shot `music.jpg`]: full-screen; the cover blurred 60 px, saturated 1.2,
at 0.55 opacity under a `rgba(10,11,14,0.6)` veil; cover 520x520 radius 26 at (140, 110); kicker
"NOW PLAYING • JELLYFIN" at y=668; song title heading 52/800; artist 27/600 white 0.8; 600 px
bar (8 px track, 24 px thumb); four 84 px round buttons (previous, play/pause, next, shuffle; a
toggled-on button gets a 2 px accent border); right column "SONGS · 13" with rows 70 high,
radius 18, number (white 0.45), title 25/500, duration; the playing row is accent-filled.

**Title card** [shots `movie.jpg`, `series.jpg`] (`src/movie_view.rs`): scrim black 0.82; panel
(72, 64, 1776, 952), radius 44, shadow 140/50/0.65; backdrop image fills the panel under a
left-to-right shade `#090A0D` (0.97 at 0, about 0.9 at 40 %, 0.35 at 72 %, 0.55 at 100 %) and a
bottom shade; padding 88; kicker; heading title; meta line "1999 · 2h 19m · Drama, Thriller ·
Germany" at 26/400 white 0.75; small outlined badges (e.g. "5.1"); 3-line synopsis; "Director" / "Starring" rows;
buttons 84 high (primary "Play" accent-filled when focused, then subtitle/quality pills with a
chevron); poster 360x540 radius 30, 140 px from the panel's right edge; "More like this" row of
270x405 posters (the page lifts by 420 px when that row is focused); series get a season pill row
and episode stills 352 wide, 28 apart, four visible, with "1 · Title" and duration below.
Close = 64 px round button top-right. Rule stated in the code: every control has two states,
grey at rest and the accent gradient with focus, and "focus changes the fill, never the size".

Useful ideas to borrow: the single 88 px margin; the kicker/title/clock header; "Ends at";
two-state buttons that never resize; chapter-segmented bar; the accumulate-then-apply seek;
keeping playback running under the tracks panel with a visible badge; the first key press only
revealing controls.

### F.3 Games / Moonlight (brief; Splendid will defer this)

`src/moonlight.rs` (1910 lines) re-implements GameStream pairing against a PC running Sunshine or
Apollo (PIN pairing with a self-signed client certificate via `rcgen`/`rsa`/AES), lists the PC's
apps, and fetches artwork and metadata from the Steam store (`src/steam.rs`). Games show as a
Home stack of posters and a title card like a movie's (score badge, HDR / controller chips,
trailer, screenshots, favourite). "Play on <PC>" just **launches the separate Moonlight app**
(`com.limelight.webos`) with launch parameters; Luma does not stream itself. With root, a small
watcher (`src/pad_watch.rs`) lets a double Start+Select on the gamepad quit the stream.
Everything Moonlight-specific is in `moonlight.rs`, `steam.rs`, `game*.rs`, `pad_watch.rs` and
the Stacks settings pages, so it separates cleanly.

---

## G. Other notable findings

### G.1 Performance techniques worth copying

- **Draw-on-demand loop**: block in `wait_event_timeout`; timeout 0 only while animating, 8-33 ms
  for decode/sky ticks, 100 ms idle, 250 ms when hidden (`main.rs:3995-4021`).
- **No per-glyph draw calls**: glyph outlines tessellated lazily, whole text runs cached as static
  GPU meshes keyed by string+style; budgets 8 MiB glyph geometry (4096 entries), 32 MiB text runs
  (512 entries), 48 MiB textures, LRU by frame (`renderer.rs:116-118`, `development.md:209-224`).
- **Icons as meshes, not textures**: SVG -> triangles at build time with analytic half-pixel edge
  fringes, so they are sharp at any density with no sampling.
- **Batching** by texture/clip; outline shapes rasterise only four edge bands instead of the whole
  quad; fully transparent quads are skipped; interior fragments of fills take a fast path with no
  `length()`/`smoothstep` (`paint.frag:35-41`); there is occlusion handling (`opaque_covers`, `subtract_holes`, `renderer.rs:2439-2553`) that,
  as far as I read it, cuts quads hidden under opaque full covers.
- **Frost baked once** at 240x135 instead of a live blur (C.4).
- **Shadows are analytic** SDF quads, no blur passes.
- **Decode off the render thread**; decoded pictures fade in over 0.3 s; the focused poster's
  banner is pre-warmed by drawing it at alpha 0 (`movie_view.rs:429-449`); details are prefetched
  after focus dwells 0.3 s on a card.
- **MSAA policy**: 4x -> 2x -> none; none at 4K. Default UI surface 1440p.
- **Installed icons**: worker-thread discovery, 16 MiB / 256-entry CPU cache keyed by app id +
  version + icon path, failures cached until refresh.
- Startup: prior build measured 399 ms to first frame on the dev TV (`development.md:330`).
- Black splash, so there is no wallpaper flash before the video plane starts.

### G.2 i18n

- `assets/messages.json`: 159 keys, languages **en, de, es, zh, pt** (Brazilian); fallback to
  English, then to the key itself (`i18n.rs:55-61`). Dates and clock are formatted in code per
  language. Weather location search passes the language code.
- **Many strings are hard-coded English** and bypass the catalogue: all of Settings root names and
  hints, Appearance, Wallpaper, Widgets, Stacks, Smart Home, weather detail labels, player.
  So the app is only partly localised. No RTL, no complex shaping. Issue #3 offers a Russian patch.

### G.3 Persistence

`preferences.json` (atomic write) + `.weather.json` + `ha-auth.json` (0600) + caches
(`ha-camera-cache/`, poster cache). Schema = `Preferences` in `src/model.rs:240-307`; unknown or
invalid values are sanitised on load (`model.rs:439-485`). No localStorage, no db8.
Jellyfin and Plex tokens live inside `preferences.json` in plain text.

### G.4 Inconsistencies and caveats found in the repo itself

- `development.md` and `assets/homebrew-description.html` describe a rooted-only launcher with a
  Home takeover; the shipped scripts disable takeover and the README says root is optional.
- `CHANGELOG.md` stops at 2.2.2 while the app is 2.2.160; `.changeset/` holds one pending note.
  The 160 builds since are undocumented.
- Case study says native 4K on a C1; `development.md` documents failed 4K GL output on a C5.
- `README.md:170` names `com.denisefremov.luma.player_0.0.11_all.ipk`; consistent with
  `extras/player/app/appinfo.json`.
- Code comments mention sources that are not in the public build ("kino.pub collections",
  a `"media"` source label, YouTube wide cards); `Preferences::sanitize` strips every stack source
  except moonlight/jellyfin/plex. The `game.jpg` screenshot shows a "Popular Movies · Kinopub" row
  in the maintainer's own build. Not relevant to Splendid beyond knowing the public tree is a
  trimmed one.
- No `TODO`/`FIXME` markers anywhere in the tree (searched).
- Tests: `src/tests.rs` (3462 lines) plus node smoke tests that drive the real renderer under
  Xvfb with `--script` and `--screenshot`. The scripted-input + offscreen-capture harness
  (`main.rs:113`) is a good pattern for Splendid's own visual regression tests.

### G.5 Open GitHub issues (as listed 2026-12-04; 7 open)

| #   | Title (as shown)                                                              | Opened     |
| --- | ----------------------------------------------------------------------------- | ---------- |
| 9   | Auto Open Luma when the TV turns on doesn't work, OLED65C9PUA 05.50.00 webOS  | 2026-11-09 |
| 8   | Live TV behind Luma (overlay window), and video wallpapers on webOS 4         | 2026-11-09 |
| 6   | pad-watch keeps Homebrew Channel sockets open, so the service stops answering | 2026-11-09 |
| 4   | Feature request: open Jellyfin items in an external client                    | 2026-11-08 |
| 3   | Add Russian interface language, patch included                                | 2026-11-07 |
| 2   | Choose Picture Wallpaper?                                                     | 2026-11-05 |
| 1   | `repo.json` in the source                                                     | 2026-10-27 |

I could read only #8 in full (GitHub rate-limited the others; their titles are from the list page).
Issue #8, from a C8 on webOS 4.4.3, is directly useful to Splendid:

- Luma can run as a **transparent overlay over live TV** like LG Home if the background is not
  drawn, the GL clear colour has alpha 0, video start-up is skipped, the SDL hint
  `SDL_WEBOS_WINDOW_TYPE` is set to the overlay window type before the window is created, and
  `noSplashOnLaunch: true` (plus `spinnerOnLaunch: false`, which hides a spinner lasting about
  1.3 s on that TV) is set in `appinfo.json`. Related upstream work is cited as ecklf/lg-luma
  #217/#221 and webosbrew/SDL-webOS #19. I have not verified any of this.
- Video wallpaper fails on webOS 4 because the helper needs NDL DirectMedia API 2
  (`NDL_DirectMediaLoad` and others); the reporter wrote an API-1 H.264-only replacement.
- No maintainer reply at the time.
  Issue #9 (title only) suggests the wake-watcher approach does not work on a webOS 4.x C9; issue #6
  (title only) says the gamepad watcher exhausts Homebrew Channel's sockets. Both point at fragility
  in "run a root helper through Homebrew exec".

### G.6 What I could not do

- View four case-study screenshots that are not in the repo (`more-like-this-s.webp`,
  `settings-widgets-s.webp`, `appearance-fonts-s.webp`, `settings-s.webp`): direct image download
  was blocked by the network proxy (HTTP 403). Their alt texts and captions are listed in the
  appendix. The 23 screenshots in the repo were all inspected.
- Read the case-study page verbatim: the fetch tool returns a model summary, so wording there is
  second-hand. Numbers and names (hex values, fonts, counts) came through consistently across
  three separate fetches.
- Read issues #1-#6, #9 in full (rate limit).
- Query the GitHub API for stars, forks and the upstream repo's licence.
- Run or build anything from the repo, by instruction. All values are from reading source.
- Verify the Home Assistant change-event format against a primary source (E.3).
