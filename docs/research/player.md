# Splendid — Jellyfin add-on, player and live-wallpaper research

Research date: 2026-12-04. Scope: implementation-ready notes for Splendid's Jellyfin browsing +
player add-on (based on JellyRust), Intro Skipper and MDBList ratings "the way Litefin does it",
and the native video path for both playback and live video wallpapers. No project code was
written. Nothing from the cloned repositories was built or executed.

Evidence tags used throughout:

- **[src]** read directly in the cloned source at the commit listed in section 1.
- **[doc]** stated by that project's own documentation (author's claim, not re-verified here).
- **[web]** summarised from a web page (link given).
- **[inf]** my inference; treat as a hypothesis until tested on a television.

---

## 0. Decisions and headline findings

1. **JellyRust is GPL-3.0-or-later** and is not a pure-Rust webOS app: it is a C boot shim + C
   Starfish/ACB seam + a very large Rust static library (about 456k lines in 616 `.rs` files,
   tests included). It is an application, not a library. Anything "based on JellyRust" is a
   derivative work and must be GPL-3.0-or-later; if it is linked into the Splendid process the
   whole launcher binary is GPL-3.0-or-later. See 2.1 and 6.1.
2. **JellyRust's video path is the right one for Splendid's player**: LG's in-process
   `StarfishMediaAPIs` (`libplayerAPIs.so.1`) in `BUFFERSTREAM` buffer-feed mode, with the app
   demuxing (bundled LGPL FFmpeg, demux only) and feeding elementary-stream access units with
   explicit PTS; the decoded picture goes to the hardware video plane via `libAcbAPI` on
   webOS <= 4.x and via a Wayland _exported window_ (`option.windowId`) on webOS >= 5. Not NDL,
   not ss4s, not GStreamer, not software decode. See 2.6 and 5.
3. **Video is a separate hardware plane underneath the graphics plane.** The UI surface must be
   32-bit RGBA with alpha 0 where video should show; the compositor multiplies the UI by its own
   alpha. Live video wallpapers behind a translucent GL UI are therefore feasible with the same
   mechanism, with real constraints (one decoder, no access to decoded frames, HDR side effects).
   See 5.1 and 5.7.
4. **Intro skip in JellyRust already exists** (native Media Segments API only, Intro + Outro).
   Litefin does more: legacy intro-skipper endpoints, chapter-name fallback, four segment types,
   per-type None / AskToSkip / Skip actions. Section 3.2 gives the exact behaviour; section 4 the
   endpoint specs.
5. **Litefin's MDBList ratings do not call mdblist.com.** They read a Jellyfin _server plugin_
   (Druidblack `Jellyfin.Plugin.MDBList_Ratings`, route prefix `/Plugins/MdbListRatings`) which
   holds the API key and a cache. JellyRust has no MDBList support at all. Section 3.3 / 4.3.
6. **Accent colour in JellyRust is a compile-time constant** (`ui/theme.rs`, 329 `pub const`s; the
   violet `#6b6ede` family). Following the launcher's accent needs a runtime token layer; the
   derivation rules Litefin uses are in 6.6.

---

## 1. Sources inspected

| Source                                                                 | Commit (HEAD of shallow clone) | Date       | Licence                                |
| ---------------------------------------------------------------------- | ------------------------------ | ---------- | -------------------------------------- |
| `mac-lucky/jellyrust`                                                  | `4fa5bad57aa7`                 | 2026-12-01 | GPL-3.0-or-later                       |
| `MoazSalem/litefin` (branch `development`)                             | `5e86ef1d6e27`                 | 2026-12-03 | MPL-2.0 per `LICENSE` (see 3.1 caveat) |
| `intro-skipper/intro-skipper` (`12.0`, plus `10.10`, `10.11` branches) | `a6e8fbadae11`                 | 2026-11-30 | GPL-3.0 (file headers: GPL-3.0-only)   |
| `Druidblack/Jellyfin.Plugin.MDBList_Ratings`                           | `5642d047aa9c`                 | 2026-11-15 | GPL-3.0                                |
| `mariotaku/ss4s`                                                       | `dfba721b8542`                 | 2026-08-18 | LGPL-3.0                               |
| `mariotaku/moonlight-tv`                                               | `358227275e8a`                 | 2026-11-21 | GPL-3.0                                |
| `webosose/webos-wayland-extensions` `protocol/webos-foreign.xml`       | master                         | —          | Apache-2.0                             |

Local clones: `/home/claude/research/src/{jellyrust,litefin,intro-skipper,mdblist-plugin,ss4s,moonlight-tv}/repo`.
JellyRust licence copied verbatim to `/home/claude/research/jellyrust-LICENSE.txt`
(sha256 `fb981668c18a279e285fc4d83fba1e836cc84dd4daa73c9697d3cfd2d8aca6e0`, identical to the repo file).

Web pages used: webosbrew developer guides
([Media](https://www.webosbrew.org/develop/guides/native/media),
[Media Basics](https://www.webosbrew.org/develop/guides/media-basics/),
[Wayland](https://www.webosbrew.org/develop/guides/wayland/),
[Can I Use dataset](https://www.webosbrew.org/develop/caniuse/data/all.json)),
[Jellyfin media-segments docs](https://jellyfin.org/docs/general/server/metadata/media-segments),
[webOS OSE `com.webos.media` reference](https://www.webosose.org/docs/reference/ls2-api/com-webos-media/),
[Moonfin Playback and Codecs wiki](https://github.com/Moonfin-Client/Smart-TV/wiki/Playback-and-Codecs),
[LG developer forum thread on alpha over video](https://forum.webostv.developer.lge.com/t/alpha-blending-of-canvas-on-top-of-video-looks-wrong/28222),
[Kodi webOS forum thread](https://forum.kodi.tv/showthread.php?tid=377052).

Jellyfin server version naming: the current server line is **12.x** (JellyRust pins
`docs/jf-api/jellyfin-openapi-12.0.json`, `x-jellyfin-version 12.0.0`; intro-skipper's `12.0`
branch requires 12.4.0+; the MDBList plugin's newest builds target ABI 12.0) [src]. The lines
before it are 10.10 and 10.11.

webOS version naming used below: internal 4.x = 2018/2019 sets, 5.x = 2020, 6.x = 2021,
7.x = "webOS 22", 8.x = "webOS 23", 9.x = "webOS 24", 10.x = "webOS 25". "webOS 4–24" in the
brief therefore means internal 4.0 – 9.x; upgraded sets also run 10.x/11.x.

---

## 2. JellyRust

### 2.1 Identity, lineage, licence

- App id `com.macluckylab.jellyrust`, version 0.12.0, `"type": "native"`, `"main": "nativejelly"`,
  `"transparent": true`, `requiredMemory: 160`, permissions `database.operation`,
  `securitykey.operation` (`pkg/appinfo.json`) [src].
- Lineage: JellyRust (macluckylab) <- Native Jelly (sostk) <- PlxNative (Gleb Linnik, a Plex
  client). The data layer still speaks Plex-shaped DTOs (`ratingKey`, `MediaContainer`) in
  `catalog/`, with live Jellyfin traffic in `jf/` [src: `AGENTS.md`, `LICENSING.md`].
- `LICENSE` is the unmodified GPLv3 text (SPDX plain-text layout, 232 lines, 34,674 bytes;
  sections 0–17, "END OF TERMS AND CONDITIONS" and the "How to Apply" appendix all present).
  `LICENSING.md` elects **GPL-3.0-or-later** for the whole work; `Cargo.toml` declares the same
  [src]. I could not diff against gnu.org (blocked by the egress proxy), so "unmodified" rests on
  structure plus the project's own statement in `TRADEMARKS.md`.
- Earlier PlxNative versions were MIT; that grant is preserved in
  `licenses/PlxNative-historical-MIT.txt` and applies only to the versions originally offered
  under it [src]. It does not make current JellyRust code MIT.
- The name, icon and splash are reserved by trademark guidance (`TRADEMARKS.md`): a fork must
  ship under its own name and artwork [src].
- LG runtime libraries (Starfish, ACB, libpf, Mali GLES, LG's SDL/Wayland/Luna forks) are treated
  as System Libraries under GPL section 1 and are never redistributed [src: `LICENSING.md`].
- Release duty the project imposes on itself: every binary release carries its complete source
  bundle, FFmpeg's source and the build script next to the `.ipk` [src].

**Implications for Splendid**

- A fork or any code reuse => that component is GPL-3.0-or-later, with source + build scripts +
  installation information published per release (GPLv3 section 6; a TV is a "User Product").
- Linking that component into the launcher process makes the launcher GPL-3.0-or-later too.
  Keeping the launcher under another licence requires the Jellyfin add-on to be a genuinely
  separate program (own executable/app id, arm's-length IPC or launch parameters). See 6.1.
- The Litefin _look_ reproduced by JellyRust was rebuilt from measurements; JellyRust states it
  uses no Litefin code [src: `README.md`, `docs/litefin-look.md`].
- Bundled third parties (all redistributable, notices in `THIRD-PARTY-NOTICES.md`): FFmpeg 9.0.2
  shared, LGPL-2.1-or-later, built without `--enable-gpl`; libass 0.17.5 (ISC); FreeType 2.15.0
  (FTL); FriBidi 1.0.18 (LGPL-2.1-or-later); HarfBuzz 15.0.0 (Old MIT); nanosvg; Poppins/Inter/Noto
  fonts (OFL) [src].
- This is a licence reading by an engineer, not legal advice.

### 2.2 Repository and crate structure [src]

```
Makefile                  149 KB; owns the whole cross-build, deploy, ipk, test tiers
src/main.c                137 lines  boot shim -> Rust nj_run()
src/starfish.c            869 lines  StarfishMediaAPIs (C++ via mangled __asm__ names) + ACB + exported window
src/crashtrace.c          async-signal-safe crash tracer
src/svg.c + vendor/nanosvg  SVG rasteriser
src/ass.c                 libass glue
rust-modules/             cargo workspace, root package nativejelly-modules (staticlib for ARM)
  base/     nj_base      event log + scrubber, paths, task/thread discipline, dynlib! (dlopen binder)
  machine/  nj_machine   state machines/effects, present gate, idle wake, motion
  net/      nj_net       libcurl (dlopen) HTTPS, raw-socket HTTP/1.1 stream
  platform/ nj_platform  webOS identity, key stores, codec table (devcaps), i18n catalog, tv::sink::VideoSink trait
  gfx/      nj_gfx       GLES2 renderer, EGL probe, text, images, icon rasteriser FFI
  storage/  nativejelly-storage  separate helper binary (DB8-backed storage)
  src/                   the application
    app/        boot, frame loop (run.rs), input decode, lifecycle, bridge
    ui/         retained UI toolkit: theme tokens, focus engine, widgets, layout
    appkit/     player HUD, track menu, chapters, up_next, skip_pill, scrub preview
    screens/    home, library, detail/{hero,episodes,season,cast,related,extras,trailer}, search,
                person, collection, favorites, player, settings/preferences, jf_login, jf_users, onboard
    jf/         Jellyfin client: api, auth, models, playback (PlaybackInfo, DeviceProfile, reports),
                url (auth header), ticks, trickplay, images, blurhash, favorites, preferences, store, seat
    catalog/    Plex-shaped DTO facade over jf/, capabilities, session registry (several servers/users)
    route/      play request -> plan (direct play vs transcode, tracks, quality), decision, recovery
    player/     buffer-feed engine: engine, pump, threads, release, lifecycle, shared, vp9_hdr,
                ass/ (libass worker), text_ass, sidecar, sub_charset, ffi (TV) / ffi_host (simulator)
    ff.rs       demuxer over the BUNDLED libavformat with custom AVIO; ff_audio_convert.rs (-> AC-3)
    aq.rs       access-unit FIFO with byte-cap back-pressure
    hls.rs, abr/ HLS acquisition and adaptive bitrate
    stores/     browse / hubs / metadata / person / search / viewstate stores
ci/, tools/, tests/      gates (module layers, ELF/DT_NEEDED, firmware compat), device harness, mock servers
docs/                    ~90 design/measurement documents
```

`rust-modules/README.md` and `AGENTS.md` describe the Rust crate as the whole app; C remains only
for boot, crash tracing, nanosvg and the Starfish C++ interop.

### 2.3 Target platform and toolchain [src]

- **It is a webOS TV native app** (ipk, `type: native`), 32-bit ARM. Not aarch64.
- Rust target triple: **`arm-unknown-linux-gnueabi`** (soft-float EABI), nightly, with
  `-Z build-std=std,panic_unwind`, `-C target-cpu=cortex-a9`, `-C target-feature=-neon`,
  `-C force-frame-pointers=yes` (`rust-modules/.cargo/config.toml`). Reason given: the default
  ARMv6 code generation emits a CP15 memory barrier that raises SIGILL on the TV SoC; cortex-a9
  emits `dmb` [doc].
- C side and final link: **webosbrew native toolchain** (`arm-webos-linux-gnueabi_sdk-buildroot`,
  GCC 12) from `github.com/webosbrew/native-toolchain` releases, with its sysroot
  (`$WEBOS_SDK/arm-webos-linux-gnueabi/sysroot`). Build hosts: macOS or arm64 Linux only (no
  x86_64 Linux NDK) [src: `Makefile`, `docs/building.md`].
- Final ELF `DT_NEEDED` (`ci/expected-dt-needed.txt`): `libGLESv2.so.2`, `libSDL2-2.0.so.0`,
  `libSDL2_ttf-2.0.so.0`, `libglib-2.0.so.0`, `libluna-service2.so.3`, `libpf-1.0.so.1`,
  `libplayerAPIs.so.1`, `libwayland-client.so.0`, plus libc/libm/libdl/libpthread/librt/libgcc_s.
- Libraries deliberately **not** linked but `dlopen`ed: libcurl (SONAME `.so.4` vs `.so.5`),
  `libAcbAPI.so.1` (deleted at webOS 5), the bundled FFmpeg (opened by absolute path,
  `libav*-plx.so.*`), and the SDL exported-window symbols (looked up with `dlsym`).
- Portability tool: `tools/fwcompat.py` grades the ELF against webosbrew's firmware symbol
  inventories for 14 firmwares; result claimed OK on webOS 4.4.2 – 11.2.0 (start-up only) [doc].
- Simulator: a `hostsim` feature builds a macOS/Linux desktop binary with a fake `VideoSink`.
- Device-verified playback [doc]: webOS 4.10 (dev set), 6.5.2 (webosbrew reviewer), LG C1 6.5.3 and
  LG C5 10.3.1 (README). Everything else is "passes static compatibility check".
- No root needed to install/run (Homebrew Channel or dev-manager-desktop) [doc]. Exception:
  Realtek `k5lp`/`k3lp` chassis where the dev-mode jail hides `/dev/rtkmem`; native playback is
  refused there until a root-assisted "Repair" (`docs/native-video-sandbox.md`).

### 2.4 Rust dependencies and licences [src: `Cargo.toml`s, `THIRD-PARTY-NOTICES.md`]

Direct runtime dependencies are deliberately few:

| Crate                                                                                          | Use                                           | Licence                                                 |
| ---------------------------------------------------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------- |
| `serde`, `serde_json`                                                                          | Jellyfin DTOs                                 | MIT OR Apache-2.0                                       |
| `image` (jpeg, png only; pulls `zune-jpeg`, `png`, `flate2`, `miniz_oxide`)                    | artwork decode                                | MIT OR Apache-2.0 (zune-*: + Zlib)                      |
| `libc`                                                                                         | sockets, pthreads, FFI                        | MIT OR Apache-2.0                                       |
| `dolby_vision` =3.4.0 (quietvoid)                                                              | DV RPU parse, P7 -> P8.1 conversion           | MIT                                                     |
| `encoding_rs`, `chardetng`                                                                     | legacy subtitle charsets                      | (Apache-2.0 OR MIT) AND BSD-3-Clause; Apache-2.0 OR MIT |
| `qrcodegen` =1.8.0                                                                             | Quick Connect / sign-in QR                    | MIT                                                     |
| `icu_locale`, `icu_plurals`, `icu_decimal`, `icu_datetime`, `icu_calendar`, `icu_provider` 2.1 | i18n                                          | Unicode-3.0                                             |
| `rustls`, `rcgen`                                                                              | **test fixtures only** (optional in `nj_net`) | Apache-2.0 OR ISC OR MIT; MIT OR Apache-2.0             |

No async runtime, no HTTP crate, no GUI crate, no SDL crate: HTTP is the TV's libcurl through a
`dynlib!` table, the UI is hand-written GLES2, SDL/GL/Wayland are declared as raw `extern "C"`.

### 2.5 Windowing, renderer, input [src + doc]

- **Windowing: LG's SDL2 fork** from the TV (`libSDL2-2.0.so.0`; 2.0.5 on webOS 4.x, 2.0.10 on
  5/6, 2.0.14 on 7+) creating a Wayland window + GLES2 context. `wayland-client` is used directly
  for one thing: `wl_surface.set_opaque_region(NULL)` so the UI plane is non-opaque
  (`rust-modules/src/system.rs`). The handshake must pass the real SDL version to
  `SDL_GetWindowWMInfo` or the surface pointer comes back null and video stays hidden.
- **Renderer: custom GLES2** (`nj_gfx`): an SDF rounded-rect/shape shader, a text shader over
  SDL2_ttf glyph textures, image textures, FBO-based backdrop blur. 1920x1080 authoring canvas;
  rendering at panel 4K is deliberately avoided (compositor upscale is free) [doc].
- Blend state matters for the video plane: colour `SRC_ALPHA, ONE_MINUS_SRC_ALPHA`, **alpha
  `ONE, ONE_MINUS_SRC_ALPHA`** (`glBlendFuncSeparate`). With a single blend func the surface alpha
  dropped below 1 under translucent draws and the compositor showed black through; measured on
  the panel [doc, `gfx.rs` comment].
- **Input**: SDL key events decoded by raw byte offset because LG's fork inserts a field in
  `SDL_KeyboardEvent` (state at +16, scancode "wcode" at +20, keycode "sym" at +24). BACK only
  arrives if `SDL_WEBOS_ACCESS_POLICY_KEYS_BACK` is set before `SDL_Init`. Key map
  (`docs/remote-keys.md`):

| Key                         | Match                                       | Notes                    |
| --------------------------- | ------------------------------------------- | ------------------------ |
| Up/Down/Left/Right          | sym `82/81/80/79 \| 1<<30`                  | in player: HUD / scrub   |
| OK                          | sym `13` (also keypad enter)                |                          |
| BACK                        | wcode `482` (also 461 defensively, ESC)     |                          |
| Play / Pause / PlayPause    | wcode `450` / `72` / `261`                  |                          |
| FF / RW                     | `451` / `452`                               | tap = jump, hold = scrub |
| Stop                        | wcode `120`, `260`                          |                          |
| EXIT                        | `505`                                       | terminates the app       |
| CH up/down                  | wcode `300` / `301`                         | page the library grid    |
| Magic Remote pointer hidden | wcode `484`                                 | swallowed                |
| Colour keys                 | measured on device; table offset unreliable | see doc section 9        |

### 2.6 Video decode and presentation [src + doc]

Pipeline (all in-process):

```
HTTP(S) GET (raw socket for http, libcurl-multi for https)
  -> custom AVIO -> bundled libavformat (matroska, mov, mpegts, h264, hevc demuxers; file protocol only)
  -> bitstream filters (h264/hevc mp4toannexb, extract_extradata), optional DV RPU rewrite
  -> two access-unit queues (video, audio) with byte caps
  -> main-thread pump: StarfishMediaAPIs::Feed('{"bufferAddr":"%p","bufferSize":N,"pts":NS,"esData":1|2}')
  -> LG pipeline (libpf, GStreamer appsrc -> hardware decoder -> video sink)
  -> hardware video plane, bound by ACB (webOS <= 4.x) or exported window id (webOS >= 5)
```

- **API**: `StarfishMediaAPIs` C++ class in `libplayerAPIs.so.1`, called from C through
  mangled-name `__asm__` externs (ctor `_ZN17StarfishMediaAPIsC1EPKc`, `Load`, `Feed`, `Play`,
  `Pause`, `Unload`, `Seek(const char*)`, `flush`, `pushEOS`, `isLoadCompleted`,
  `notifyForeground`, `setTimeToDecode`). The object is constructed in place in a 64 KB aligned
  buffer because its size is unknown. `Feed` returns a `std::string` by hidden sret; the reply is
  `"Ok"`, `"BufferFull"` or an error. The pre-C++11 mangling of `Feed` (webOS 3.x) is resolved at
  runtime.
- **Load payload** (`player/engine.rs`, audio+video template):

```json
{
  "args": [
    {
      "mediaTransportType": "BUFFERSTREAM",
      "option": {
        "appId": "<app id>",
        "externalStreamingInfo": {
          "contents": {
            "codec": { "video": "H264", "audio": "AC3" },
            "esInfo": { "pauseAtDecodeTime": false, "ptsToDecode": 0, "seperatedPTS": true },
            "format": "RAW",
            "provider": "nativejelly"
          },
          "streamQualityInfo": true,
          "streamQualityInfoNonFlushable": true,
          "audioSync": true,
          "restartStreaming": false,
          "bufferingCtrInfo": {
            "bufferMaxLevel": 0,
            "bufferMinLevel": 0,
            "preBufferByte": 0,
            "qBufferLevelAudio": 0,
            "qBufferLevelVideo": 0,
            "srcBufferLevelAudio": { "minimum": 1, "maximum": 1048576 },
            "srcBufferLevelVideo": { "minimum": 1, "maximum": 8388608 }
          }
        },
        "needAudio": true,
        "queryPosition": false,
        "lowDelayMode": false,
        "transmission": { "contentsType": "LIVE" },
        "adaptiveStreaming": {
          "audioOnly": false,
          "maxWidth": 1920,
          "maxHeight": 1080,
          "maxFrameRate": 30
        }
      }
    }
  ]
}
```

A video-only variant exists (`codec` has only `video`, `"needAudio":false`,
`"lowDelayMode":true`, audio source buffer maximum 32768) and an H.265 variant. Spliced per
session: codec names — video `H264`, `H265`, `VP9`, `AV1`; audio `AC3`, **`AC3 PLUS`** (LG's
name for E-AC-3; sending `EAC3` leaves audio unconfigured and stalls video), `AAC`, `DTS`,
staged `OPUS` — plus `esInfo.videoFps`, the `adaptiveStreaming` ceiling,
`"windowId":"_Window_Id_<n>"` next to `appId` on webOS 5+, `contents.DolbyHdrInfo` and
`contents.immersive`. `pauseAtDecodeTime` must stay `false` unless Kodi's decode-time trigger
machinery is also used; with `true` alone the decoder never started on the dev set [doc].

- **`adaptiveStreaming` is a resource declaration**, not a hint: on webOS 10.3.1 a 4K60
  declaration with `"H264"` was refused (`Resource Allocation Error`, 601) while 1080p H.264 loaded
  in 117 ms; declared frame rate also changes presentation cadence (24p under a 60 declaration
  presented at 13 fps) [doc, `player/CLAUDE.md`].
- **Constructor/registration traps** [doc]: construct with `uid = NULL`; do not `LSRegister` a
  separate `com.webos.media` client in buffer-feed mode (collides with the pipeline's own
  uMediaServer connection).
- **Video plane, webOS <= 4.x (ACB)**: `AcbAPI_create/initialize` -> `setSinkType(MAIN)` ->
  `setMediaId(getMediaID())` -> `setState(LOADED)` -> wait for decoded frames ->
  `setMediaVideoData(<sourceInfo envelope captured from the pipeline callback>)` ->
  `setDisplayWindow(x,y,w,h)` -> `setState(PLAYING)`. The three-argument ABI with a `long *taskId`
  out-parameter is mandatory. Never give ACB an audio sink.
- **Video plane, webOS >= 5 (exported window)**: `SDL_webOSCreateExportedWindow(0)` (type 0 =
  video; LG's header misspells the constant `EXPORED`) returns `_Window_Id_<n>`; it goes into the
  Load payload as `option.windowId`; after load `SDL_webOSSetExportedWindow(id, &src, &dst)` places
  and scales; `SDL_webOSDestroyExportedWindow(id)` at the end. No ACB calls at all.
  `vp_mode()` picks ACB or exported window once, by `dlopen`/`dlsym`.
- **Callback numbering** shifts by 2 for types above 0x1c between webOS 4 and 5 [doc].
- **Threading**: main thread owns all Starfish/ACB control and `Feed`; `Load` runs on a media
  worker; a real stop's `Unload` runs on an `sf-unload` worker (it blocked a frame for 61–81 ms);
  demux thread owns the `AVFormatContext`; a reporter thread posts playback progress. The rule is
  compiler-enforced with a `!Send` `MainThread` token on the `VideoSink` trait
  (`nj_platform::tv::sink`).
- **Seek**, three modes chosen per session: `Segment` (webOS 4.x; flush + private-offset
  `setTimeToDecode`/`sendSegmentEvent`, Kodi-style), `NativeSeek` (webOS 5+; public
  `StarfishMediaAPIs::Seek("<ms>")`, which flushes itself; feed content-time PTS afterwards and
  never `flush()` after it), `Reload` (fresh `Load` per seek; fallback and old ABI). Transcoded
  streams seek by restarting the server encode at the offset.
- **App switch**: background suspends the session and reports paused; foreground reloads at the
  saved clock.
- **Dead-end that was tried**: URI mode (`com.webos.media/load` with `type:"media"`) runs the
  pipeline out of process and ACB would not bind its video plane on webOS 4.5
  (`docs/buffer-feed-plan.md`) [doc].

### 2.7 Audio, passthrough, Atmos [src + doc]

- Compressed audio is fed to the TV pipeline as elementary frames: AC-3, E-AC-3 (declared as
  `AC3 PLUS`), ADTS AAC, DTS core, where the device's codec table lists a decoder. The Load
  payload's codec must match the _delivered_ stream (transcode output), not the source file; for
  HE-AAC use the core sample rate.
- TrueHD, FLAC, ALAC, Vorbis, LPCM are **converted to AC-3 on the TV** with the bundled FFmpeg
  (`--enable-encoder=ac3`, decoders for those codecs) and declared as `AC3`
  (`ff_audio_convert.rs`).
- **Passthrough is not controllable or readable by the app**: it is the television's Digital
  Sound Output setting; the capability line logs `passthrough=unknown` [doc].
- **Atmos (E-AC-3 JOC)**: add `"immersive":"ATMOS"` to `contents` in the Load payload, and on
  webOS 4 forward `{"audio":{"immersive":"ATMOS"},"context":"<mediaId>"}` through
  `AcbAPI_setMediaAudioData`; the set then shows its own Dolby Atmos read-out [doc,
  `docs/dolby-vision.md`]. Whether a track is Atmos comes from the stream profile string, not
  from channel layout.
- Opus feed is staged, not shipping.

### 2.8 HDR10 / HLG / Dolby Vision [doc]

- HDR10/HLG: signalled in the HEVC bitstream; the pipeline detects it. On webOS 4 the
  `sourceInfo` envelope handed to `setMediaVideoData` carries the HDR keys; a PQ VP9 stream needs
  `hdrType`/`mediaVui`/`mediaSei` injected because VP9 cannot carry the transfer function. On
  webOS 5+ nothing is sent (`StarfishMediaAPIs::setHdrInfo` exists from 5.3.1 but is unused).
- Panel capability comes from configd: `tv.model.supportHDR`, and
  `tv.config.supportDolbyHDRContents` must be exactly `true` before any DV declaration.
- **Dolby Vision**: add
  `"DolbyHdrInfo":{"trackType":"single","encryptionType":"clear","profileId":<int>}` to
  `contents`; the codec string stays `"H265"`. Policy: P8 (compat ids 1/2/4) and P5 direct play;
  HEVC **P7 is converted to single-layer P8.1 on the feed path** with the `dolby_vision` crate
  (RPU NAL 62 rewritten, enhancement-layer NAL 63 dropped); AV1 P10 declared where an AV1 decoder
  exists; other dual-layer shapes transcode. A P5 stutter was fixed by a one-tick PTS nudge.
- Server-side this maps to `VideoRangeType` conditions in the DeviceProfile (2.10).

### 2.9 Subtitles [doc + src]

- Client-rendered, because the TV's hardware subtitle engine is reachable only in URI mode.
- Text (ASS/SSA with fonts, SRT, WebVTT, mov_text): pinned **libass** worker, composited as GL
  textures; legacy encodings detected with `chardetng`/`encoding_rs`; bundled Inter + per-script
  Noto faces.
- Image (PGS, VobSub, DVB): decoded by bundled FFmpeg decoders, scaled from the authoring canvas
  into the video rectangle.
- With a transcode the server's `DeliveryMethod` decides: `External` (sidecar fetched from
  `/Videos/{id}/{source}/Subtitles/{index}/0/Stream.{fmt}`), `Embed` (bitmap muxed as the only
  subtitle stream), `Encode` (burned in), `Drop`.

### 2.10 Jellyfin API usage [src: `jf/`, `docs/jellyfin-playback.md`]

**Auth**

- Header on every request:
  `Authorization: MediaBrowser Client="…", Device="…", DeviceId="…", Version="…"[, Token="…"]`
  with percent-encoded values. Legacy `X-Emby-*` headers are not used (the doc notes they answer
  401 on current servers).
- A per-(installation, user) `DeviceId`, so each signed-in user is its own server session.
- Sign-in: **Quick Connect** (`GET /QuickConnect/Enabled`, `POST /QuickConnect/Initiate`,
  `GET /QuickConnect/Connect?secret=…`, `POST /Users/AuthenticateWithQuickConnect`); password
  sign-in endpoint exists in code (`POST /Users/AuthenticateByName`) but the README warns against
  typing passwords (dev builds log keys). Also `GET /Users/Public`, `GET /Users/Me`,
  `POST /Sessions/Logout`, `GET /System/Info/Public` for server probing.

**Browsing endpoints seen in code**

`/UserViews`, `/Items` (+ `/Items/{id}`, `/Items/Filters2`, `/Items/{id}/Similar`,
`/Items/{id}/SpecialFeatures`, `/Items/{id}/LocalTrailers`, `/Items/{id}/Collections`),
`/UserItems/Resume`, `/Shows/NextUp`, `/Shows/{id}/Seasons`, `/Shows/{id}/Episodes`, `/Persons`,
`/UserFavoriteItems/{id}`, `/UserPlayedItems/{id}`, `/UserItems/{id}/UserData`,
`/Users/Configuration`, `/Localization/Cultures`, images `/Items/{id}/Images/{Primary|Backdrop|Logo|Chapter/{n}}`,
trickplay `/Videos/{id}/Trickplay/{width}/{sheet}.jpg`, `/MediaSegments/{id}`,
`/Playback/BitrateTest`, `/Videos/ActiveEncodings` (stop a transcode).

**Playback negotiation**

- `POST /Items/{id}/PlaybackInfo` with `UserId`, `MaxStreamingBitrate`, `MaxAudioChannels`,
  `StartTimeTicks`, `MediaSourceId`, `AudioStreamIndex`, `SubtitleStreamIndex` (-1 = off),
  `DeviceProfile`, `EnableDirectPlay`, `EnableDirectStream`, `EnableTranscoding`,
  `AllowVideoStreamCopy`, `AllowAudioStreamCopy`, `AutoOpenLiveStream:false`,
  `AlwaysBurnInSubtitleWhenTranscoding`. `MediaSourceId` is required or track picks are ignored.
- Decision: answer has `ErrorCode` -> refused; chosen source `SupportsDirectPlay` and direct play
  was asked -> `GET /Videos/{id}/stream.{ext}?static=true&MediaSourceId=…&PlaySessionId=…&ApiKey=…`;
  else `TranscodingUrl` -> transcode (progressive MKV over HTTP, or HLS `master.m3u8` with TS
  segments for adaptive rungs); else refused.
- **DeviceProfile**: direct-play containers `mkv,mp4,m4v,mov`; video = codecs the SoC decodes
  (H.264, HEVC, plus VP9/AV1 where the device table lists them); audio = device-table codecs plus
  the client-converted set, each bounded to 8 channels; transcoding target progressive `mkv`/`http`
  with video `h264,hevc` and surround audio then AAC; `CodecProfiles` for width/height, bit depth
  <= 10, audio channels; `VideoRangeType` `EqualsAny` list built from measured HDR10/HLG/DV support;
  `SubtitleProfiles` `Embed`/`External`; bitrates unbounded (200 Mbit/s) unless the user caps
  quality.
- Device capability table: `nj_platform::devcaps` reads the TV's codec table (per-codec max
  raster/frame rate), not a hard-coded list.

**Playback reporting**

- `POST /Sessions/Playing` at the first presented picture, `POST /Sessions/Playing/Progress`
  every 10 s and immediately on pause/resume/seek/track change,
  `POST /Sessions/Playing/Stopped` with the real position.
- Body (`PlaybackReport`, PascalCase): `ItemId`, `MediaSourceId`, `PlaySessionId`,
  `PositionTicks`, `IsPaused`, `CanSeek`, `AudioStreamIndex?`, `SubtitleStreamIndex?`,
  `PlayMethod` (`DirectPlay|DirectStream|Transcode`), `PlaybackStartTimeTicks?`,
  `PlaybackOrder?`, `RepeatMode?`, `PlaylistItemId?`, `IsMuted?`, `VolumeLevel?`, `Failed?`.
  Unset optionals are omitted, never sent as 0 or "".

### 2.11 UI screens [src]

Who's watching / users, Quick Connect login, onboarding, Home (left rail, hero, My Media,
Continue Watching, rows), Library (grid, toolbar, filters, genres, A–Z rail), Favorites, Search,
Collection, Person + filmography, Detail (hero with stream badges, version picker, track choice,
overview, cast, related, extras, trailer), Season/episodes, Player (HUD with chapter marks,
trickplay scrub preview, track menu, more menu, info panel, Up Next card, Skip pill, subtitle
timing capsule), Settings/Preferences, About/Legal/Privacy. Movies and series only (no music,
photos, live TV). Languages: en, pl, es, ru, be.

### 2.12 Accent colour: current state [src]

- `ui/theme.rs` (1,811 lines) defines primitives and roles as `pub const [f32; 4]`. The Litefin
  accent family is five private primitives: `VIOLET_500 #6b6ede` (accent), `VIOLET_400 #9597e7`
  (hover), `VIOLET_600 #4145d5` (active), `VIOLET_200 #d4d5f7` (ink on accent),
  `VIOLET_950 rgb(17,18,34)` (tinted panels).
- Roles derived from them: `BRAND_FILL`, `BRAND_FILL_HOVER`, `BRAND_FILL_ACTIVE`, `BRAND_INK`,
  `BRAND_TINT` (accent @ .20), `BRAND_ROW_FOCUS` (accent @ .15), `BRAND_PANEL` /
  `BRAND_PANEL_FOCUS` (dark @ .65 / .85), `SELECTED_FILL`, `SELECTED_INK`, `BRAND_ACTIVE_INK`,
  `FOCUS_RING` (3 px card ring), `RESUME_FILL` / `RESUME_FILL_END` (progress gradient), plus the
  `sidebar` and `osd` sub-modules. A separate near-white `ACCENT` role is _not_ the brand colour.
- Because they are `const`, a runtime accent means replacing these roles with values read from a
  theme struct (6.6). 37 references to `BRAND_FILL` / `FOCUS_RING` / `VIOLET_*` exist outside
  `theme.rs`; other brand roles add more.

### 2.13 Skip intro and ratings in JellyRust today [src]

- **Skip**: `GET /MediaSegments/{itemId}` (no query parameters) for `Movie | Episode | Video`.
  `Intro` -> intro marker, `Outro` -> credits marker; everything else dropped. A credits marker
  is flagged _final_ when its end, extended through adjoining `Preview` segments with 2 % slack,
  reaches >= 98 % of the runtime. Button ("Skip Intro" / "Skip Credits") shows while the playhead
  is inside the marker, anchored 6 % from the left with its foot at 72 % of the height (Litefin's
  position), takes over the control row, and the HUD is raised once with focus parked on it so a
  bare OK skips. Action: seek to the marker end, or for a final credits marker **finish the item**
  (end-of-playback path: next episode / Up Next) instead of seeking. No legacy endpoints, no
  chapter fallback, no Recap/Preview buttons, no auto-skip setting.
- **Ratings**: only Jellyfin's own `CommunityRating`, `CriticRating`, `OfficialRating`. No
  MDBList code anywhere in the tree (the only mention is in `docs/litefin-look.md`).

### 2.14 Quality and maturity

- Engineering discipline is unusually high: warnings are errors, a module-layer gate, firmware
  compatibility grading, ~3,600 host unit tests claimed, a device harness with mock Jellyfin
  server, documented measurement-backed decisions, deliberate treatment of every FFI hazard.
- Maturity caveats: version 0.12.0; one maintainer per fork level; playback verified on a handful
  of firmwares; heavy reliance on reverse-engineered private offsets on webOS 4.x seek (guarded);
  a very large single crate still mid-way through being split into layers; documentation and
  identifiers carry three generations of names (`plx`, `nativejelly`, `jellyrust`); Plex-shaped
  DTO facade is historical baggage.
- Process-global state is pervasive (`player::sink()`, `route::PLAYER_CONTROL`, shared statics,
  one `MainThread` token, own frame loop), so it cannot be dropped into another app as a widget.

### 2.15 Reuse map

| Part                                                                                       | Reuse verdict                                                                            |
| ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| `src/starfish.c` + `nj_platform::tv::sink::VideoSink`                                      | Reuse as is (GPL). The hardest-won piece; also the right seam for a wallpaper engine.    |
| `player/` engine, pump, release/lifecycle machines, `aq.rs`                                | Reuse with extraction work; depends on `route`, `shared` statics and the app frame loop. |
| `ff.rs` + bundled FFmpeg build (`ci/build-ffmpeg.sh`), `ff_audio_convert.rs`               | Reuse. Keep the pinned-major, absolute-path `dlopen` design.                             |
| DV handling (`dolby_vision` use, payload nodes), `vp9_hdr.rs`                              | Reuse.                                                                                   |
| Subtitles (`player/ass*`, `text_ass`, `sidecar`, `sub_charset`, `src/ass.c`, libass build) | Reuse; compositing must be re-hosted on Splendid's renderer.                             |
| `nj_net` (curl via `dlopen`, raw-socket stream, `curlio`) and `nj_base::dynlib`            | Reuse.                                                                                   |
| `jf/` (models, auth header, PlaybackInfo, DeviceProfile, reports, trickplay, ticks)        | Reuse; cleanly Jellyfin-shaped.                                                          |
| `route/plan.rs`, `route/decision.rs`                                                       | Reuse the logic; untangle from Plex-era types.                                           |
| `catalog/` facade, `stores/`                                                               | Rewrite or bypass: Plex-shaped, tied to the app's screens.                               |
| `ui/`, `appkit/`, `screens/`, `app/`                                                       | Rewrite on Splendid's UI toolkit (or keep wholesale only in the "separate app" option).  |
| `nj_platform::i18n`, storage helper, identities                                            | Replace with Splendid's own.                                                             |
| `tools/fwcompat.py`, `ci/check-elf.sh`, device harness ideas                               | Adopt as tooling.                                                                        |

---

## 3. Litefin

### 3.1 Repo, licence, stack [src]

- Repo `github.com/MoazSalem/litefin`, default branch `development`, version 2.10.20, app id
  `org.litefin.app`, `"type": "web"`. A **web app** (JavaScript, webpack, gulp) packaged for Tizen
  (`.wgt`), webOS (`.ipk`), plus Tauri desktop/Android builds. Players: `WebOSPlayer.js`,
  `TizenAVPlayer.js`, `HtmlVideoPlayer.js` and others; a JS plugin system
  (`src/plugins/`, installed: `skip-intro`, `mdblist-ratings`, `local-intros`,
  `home-screen-sections`, `syncplay`).
- Licence: `LICENSE` is **MPL-2.0**. Caveat: `package.json` says `"license": "GPL-2.0"` and the
  source files carry no MPL headers, so the repo is internally inconsistent. Safest course:
  reimplement behaviour from this description and do not copy Litefin files.
- Companion server plugin `MoazSalem/litefin-plugin` (Seerr proxying, hero endpoints); not
  needed for intro skip or ratings.

### 3.2 Intro Skipper — exact behaviour [src: `src/plugins/installed/skip-intro/`, `PluginWidgetHost.js`, `ServerPluginClient.js`, `utils/PlayerSettings.js`]

**Scope**: runs only when the playing item's `Type` is `Episode`. (JellyRust also covers movies.)

**Settings (per user, client-side)**

| Key                 | Values                           | Default     |
| ------------------- | -------------------------------- | ----------- |
| `skipSegmentSource` | `both` \| `server` \| `chapters` | `both`      |
| `skipActionIntro`   | `None` \| `AskToSkip` \| `Skip`  | `AskToSkip` |
| `skipActionOutro`   | same                             | `AskToSkip` |
| `skipActionRecap`   | same                             | `None`      |
| `skipActionPreview` | same                             | `None`      |

Semantics mirror jellyfin-web's media-segment actions: `None` ignores the type, `AskToSkip`
shows a button, `Skip` seeks automatically with no UI. Settings are re-read at every playback
start. If all four are `None`, nothing is fetched.

**Data retrieval order** (per item, cached in memory under `itemId:sourcePref`)

1. `GET /MediaSegments/{itemId}` (no query). Accepts `{Items:[…]}` or a bare array. `Type` is
   matched case-insensitively as a string, or numerically (5 Intro, 4 Outro, 3 Recap, 2 Preview).
   Entries with `EndTicks <= StartTicks` are discarded. Commercial/Unknown are ignored.
2. If step 1 produced nothing: `GET /Episode/{itemId}/Timestamps` (seconds; `Introduction`,
   `Credits`, `Recap`, `Preview`; a segment counts when `End > 0`).
3. If still no intro: `GET /Episode/{itemId}/IntroTimestamps` (`Valid`, `IntroStart`, `IntroEnd`
   in seconds). Any error is treated as "not available".
4. Unless source is `server`: chapter fallback from `item.Chapters` (fetched with
   `Fields=Chapters,RunTimeTicks` when absent). Chapters sorted by `StartPositionTicks`; a chapter
   ends at the next chapter's start, or 120 s after its start if last.
   - Intro: `MarkerType == "IntroStart"` or name contains "intro"/"opening" or the word "op";
     rejected if 3 minutes or longer.
   - Credits: `MarkerType == "Credits"` or name contains "credit"/"ending" or the word "ed"; runs
     to `RunTimeTicks` (or start + 300 s).
   - Recap: name contains "recap"; runs to the next chapter (or start + 60 s).
5. Merge: within a type, segments that overlap or start within 5 s of each other are unioned
   (several providers often report the same intro). With `both`, a chapter segment is added only
   if it does not overlap a server segment.

Litefin does **not** call `/Episode/{id}/IntroSkipperSegments` and does not send
`includeSegmentTypes`.

**Button behaviour (`AskToSkip`)**

- One widget per segment. Visible exactly while `start <= position < end`. No lead-in delay and
  no early hide (the legacy `ShowSkipPromptAt` / `HideSkipPromptAt` fields are ignored).
- Hide hysteresis: one time-update tick, or immediately when a seek is detected (position jump
  greater than 2 s).
- On appearing it is shown **independently of the OSD for 5 s** (timer in code is 5000 ms; a CSS
  comment says 8 s), after which its visibility follows the OSD (hidden when the OSD hides).
- It **takes focus automatically** when it appears, unless a menu/modal is open, the Up Next
  dialog is showing, or the user is on the seek row.
- Activation (OK / click): target = `end + 1 s`. If the target is at or past the duration, the
  player emits its normal `ended` event (so next-episode / Up Next logic runs) instead of
  seeking. The widget hides immediately and focus returns to the controls (or to the next visible
  widget).
- Several simultaneous buttons stack vertically at 4.4 em intervals.

**Auto-skip (`Skip`)**

- On each time update, if the position is inside a not-yet-skipped segment of an auto-skip type:
  same target rule (`end + 1 s`, or `ended` when past the duration).
- A guard set (`type-index`) prevents repeat seeks; a guard is re-armed only when the user rewinds
  to more than 2 s before that segment's start. Nothing fires while the player reports a seek in
  flight.

**Placement and styling** (`skip-intro.css`)

- Absolutely positioned in the OSD overlay layer: `left: 6%`, `bottom: 28%` (controls row sits
  near 12 %); mirrored to `right: 6%` in RTL; `z-index` above video, below modal menus.
- Pill button: padding `0.7em 1.8em`, large theme radius, background `rgba(0,0,0,0.6)`, 2 px
  border, font 1.3 em / weight 600 / letter-spacing 0.02 em, label followed by a small "play"
  triangle (0.8 em, 0.8 em gap) that nudges 4 px on focus.
- Focused: accent fill, accent border, on-accent ink (theme variables
  `--jf-osd-btn-focus-bg/-border/-color`).
- Enter/exit: opacity + 12 px rise over 0.25 s with an overshoot curve
  `cubic-bezier(0.34, 1.56, 0.64, 1)`.
- Labels: i18n keys `SkipIntro`, `SkipCredits`, `SkipRecap`, `SkipPreview`.

**Remote mapping**: no dedicated key. The button is a focusable row of the OSD; OK activates it;
D-pad moves between it and the transport controls; BACK behaves as elsewhere in the player.

**Plugin detection**: admins get `GET /Plugins` (name contains "intro skipper", status Active or
Restart); non-admins probe `GET /MediaSegments/{id}` and on 404 fall back to the two legacy
endpoints; 401/403 counts as "installed but restricted". The skip plugin itself declares no hard
server dependency and degrades to chapters.

### 3.3 MDBList ratings — exact behaviour [src: `src/plugins/installed/mdblist-ratings/`, plugin repo]

**Where the data comes from**

- A Jellyfin server plugin: **"MDBList Ratings" by Druidblack**
  (`github.com/Druidblack/Jellyfin.Plugin.MDBList_Ratings`, GUID
  `ab96f8b5-45ef-44be-81d6-99bc01e26b9d`, GPL-3.0). Builds 1.0.0.0–1.0.0.7 target Jellyfin 10.11;
  1.0.0.8–1.0.1.1 target 12.0 (manifest). The plugin holds the MDBList API key server-side, calls
  `https://api.mdblist.com/tmdb/{movie|show}/{tmdbId}?apikey=…`, caches responses on disk + memory
  (refresh interval day/week/month, scheduled task "Update MDBList ratings"), and also writes the
  chosen sources into Jellyfin's standard `CommunityRating` (0–10) and `CriticRating` (0–100).
  Extra providers inside the plugin cover seasons/episodes (Trakt, TMDb, TVmaze, OMDb, WhatsOn).
- **Litefin never talks to mdblist.com and never holds an API key.** It calls only the plugin's
  REST endpoints on the Jellyfin server with the normal user token.
- The client feature is off by default (`defaultEnabled: false`) and is enabled in
  Settings -> Plugins.

**Calls Litefin makes**

1. Once per session: `GET /Plugins/MdbListRatings/WebClientSettings` (non-admin safe). On failure:
   admin-only `GET /Plugins/ab96f8b5-45ef-44be-81d6-99bc01e26b9d/Configuration`, then
   `GET /Plugins/MdbListRatings/AwardsDefinitions`; if all fail the feature is disabled for the
   session and `serverPlugin:available:mdblist-ratings = 'false'` is persisted.
2. Per item: `GET /Plugins/MdbListRatings/CachedByItemId?itemId={id}`. 404/405/403 disable the
   feature for the session. `hasCache: false` means "no ratings yet" (the endpoint never triggers
   an upstream fetch).
3. Optional awards: `GET /Plugins/MdbListRatings/AwardsByImdb?imdbId={tt…}` when awards are
   enabled on the server and in the user preference `pref:showMdbAwards`; retried once (800 ms,
   then 3 s). The IMDb id comes from the cache answer's `ids.imdb` or the item's
   `ProviderIds.Imdb`.
4. Icons: `GET /Plugins/MdbListRatings/Assets/{fileName}` (controller has no `[Authorize]`).

**Which ratings appear** — whatever the cache holds, deduplicated by provider family (highest
vote count wins), then filtered/ordered by the server setting `webAllRatingsMode` (`all`, or
`custom` with `webAllRatingsOrderCsv`). README headline set: IMDb, Rotten Tomatoes (critics and
audience), Metacritic, Trakt, TMDb, Letterboxd. Also recognised: Metacritic user, MyAnimeList,
AniList, Simkl, Kinopoisk, SensCritique, AlloCiné (critics/users), BetaSeries, RogerEbert, TVmaze,
the synthetic `mdblist` average and `whatson`.

**Source aliases -> canonical family**

`whatson_imdb`, `simkl_imdb` -> imdb; `whatson_tmdb` -> tmdb; `whatson_trakt` -> trakt;
`whatson_tomatoes`, `rt`, `rottentomatoes`, `rotten_tomatoes` -> tomatoes; `whatson_popcorn`,
`tomatoesaudience`, `audience`, `rotten_tomatoes_audience` -> popcorn; `whatson_metacritic` ->
metacritic; `whatson_metacriticuser`, `metacriticus`, `metacritic_user` -> metacriticuser;
`whatson_letterboxd` -> letterboxd; `simkl_mal`, `mal` -> myanimelist; `allocine` ->
allocine_critics.

**Formatting rules** (`value` = provider-native, `score` = 0–100 normalised)

| Family                                                                                                                                            | Number used                                      | Rendered                |
| ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ | ----------------------- |
| tomatoes, popcorn, trakt, mdblist, whatson                                                                                                        | `score` else `value`; values in (0, 10] are x10  | rounded integer + `%`   |
| metacritic, metacriticms                                                                                                                          | same rule                                        | rounded integer, no `%` |
| tmdb, metacriticuser, imdb, letterboxd, simkl, myanimelist, anilist, kinopoisk, senscritique, allocine_*, betaseries, rogerebert, tvmaze, unknown | `value` else `score/10`; values above 10 are /10 | one decimal             |

A rating with neither number is skipped.

**Icon selection** (file names under `Assets/`)

| Family                                             | Icon                                                                     | Variant rule                                                                                                              |
| -------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| imdb                                               | `IMDb.png`                                                               | `imdb_top_250.png` when `whatsonFeatures.imdb_top_ranking` is 1–250 and the server allows it                              |
| tomatoes                                           | `Rotten_Tomatoes.png`                                                    | `rotten-tomatoes-certified.png` when certified and allowed; `Rotten_Tomatoes_rotten.png` when 0 < score < 60              |
| popcorn                                            | `Rotten_Tomatoes_positive_audience.png`                                  | `roten_tomatoes_ver.png` when audience-certified and allowed; `Rotten_Tomatoes_negative_audience.png` when 0 < score < 60 |
| metacritic                                         | `Metacritic.png`                                                         | `metacriticms.png` when must-see and allowed                                                                              |
| metacriticuser                                     | `mus2.png`                                                               |                                                                                                                           |
| tmdb / trakt / letterboxd                          | `TMDB.png` / `Trakt.png` / `letterboxd.png`                              |                                                                                                                           |
| simkl / myanimelist / anilist                      | `simkl.png` / `mal.png` / `anilist.png`                                  |                                                                                                                           |
| kinopoisk / senscritique / allocine_* / betaseries | `kinopoisk.png` / `senscritique.png` / `allocine.png` / `betaseries.png` |                                                                                                                           |
| rogerebert / tvmaze / mdblist / whatson            | `Roger_Ebert.png` / `tvmaze.png` / `mdblist.svg` / `whatson.png`         |                                                                                                                           |
| anything else                                      | star glyph                                                               |                                                                                                                           |

"Allowed" flags come from `WebClientSettings`: `enableImdbTop250Icon`,
`enableWebExtraTomatoesCertified`, `enableWebExtraRottenVerified`,
`enableWebExtraMetacriticMustSee`.

**Where and how it is displayed**

- **Details page for any item id** (movie, series, season, episode all use the same page; the
  plugin resolves the cache key per item type): one horizontal row inserted directly under the
  technical-badges row (or the year/runtime/meta row when there is none). When the row renders,
  the default star (`CommunityRating`) and tomato (`CriticRating`) items are hidden.
- Row layout: flex, wraps, 20 px gap, 24 px bottom margin; each entry = provider icon then value;
  icon box 32 px high (per-provider art heights 20–32 px: IMDb 24, TMDb 22, Trakt 26, RT 28,
  Metacritic 26, must-see 32, Letterboxd 24, TVmaze 20), 8 px gap, value text 1.2 rem, weight 500,
  tabular numerals; fades in over 0.6 s with a 10 px rise.
- Awards row below it: badge icons, 12 px gap, 16 px top margin.
- Also shown in the Home hero carousel and in the player's description modal (same formatter,
  preference `pref:heroCarouselMdbList`), with staggered background enrichment on Home.
- Score visibility preference `pref:scoreVisibility`: `all` (default), `watched` (only for played
  items), `mystery` (never) — applies to ratings rows and the default star.
- Rating links to provider pages exist for pointer devices only (not focusable with a remote).
- Without the plugin: `OfficialRating` badge, star + `CommunityRating` to one decimal, tomato +
  rounded `CriticRating` %; episode rows show the star rating.

**Caching in Litefin**: settings memoised for the session; availability flag in memory + one
persisted "unavailable" key; per-item results are not cached client-side beyond being attached to
hero items (`_mdbMetadata`) — the server cache is the cache.

### 3.4 Server-version support matrix

| Capability                                             | Jellyfin <= 10.9 | 10.10                              | 10.11           | 12.x           |
| ------------------------------------------------------ | ---------------- | ---------------------------------- | --------------- | -------------- |
| Core `GET /MediaSegments/{itemId}`                     | no (404)         | yes                                | yes             | yes            |
| intro-skipper `GET /Episode/{id}/IntroTimestamps[/v1]` | yes              | yes                                | removed         | removed        |
| intro-skipper `GET /Episode/{id}/Timestamps`           | yes (0.2.x)      | yes                                | yes             | removed        |
| intro-skipper `GET /Episode/{id}/IntroSkipperSegments` | yes (0.2.x)      | yes                                | yes             | removed        |
| intro-skipper feeds core media segments                | n/a              | yes (config `UpdateMediaSegments`) | yes             | yes, only path |
| MDBList Ratings plugin `/Plugins/MdbListRatings/*`     | no build         | no build                           | 1.0.0.0–1.0.0.7 | 1.0.0.8+       |

Verified in source for the 10.10, 10.11 and 12.0 branches of intro-skipper and the MDBList
manifest; the <= 10.9 column is from the plugin's tag names (10.8/v0.1.x, 10.9/v0.2.x) plus
Litefin's comments and is not source-verified here. Jellyfin's docs confirm media segments
arrived in 10.10 and list the types Commercial, Preview, Recap, Outro, Intro
([docs](https://jellyfin.org/docs/general/server/metadata/media-segments)). On 12.x the
intro-skipper plugin keeps `Episode/{itemId}/Segments` for administrators only.

---

## 4. Endpoint specifications for Splendid

All requests carry `Authorization: MediaBrowser Client="Splendid", Device="…", DeviceId="…", Version="…", Token="…"`.
Ticks are 100 ns units (10,000,000 per second).

### 4.1 Media segments (primary, Jellyfin >= 10.10)

```
GET {server}/MediaSegments/{itemId}
    optional: includeSegmentTypes=<MediaSegmentType> (array parameter; neither JellyRust nor
              Litefin sends it — fetch everything and filter client-side)
200 application/json
{
  "Items": [
    { "Id": "uuid", "ItemId": "uuid", "Type": "Intro", "StartTicks": 300000000, "EndTicks": 900000000 }
  ],
  "TotalRecordCount": 1,
  "StartIndex": 0
}
404  item unknown, or the route does not exist (<= 10.9)
401/403 not authorised
```

`Type` enum: `Unknown | Commercial | Preview | Recap | Outro | Intro` (strings; tolerate
integers 0–5 in that order). A server with no segment provider answers 200 with an empty list.
Schema confirmed against JellyRust's pinned OpenAPI 12.0.0 (`MediaSegmentDto`,
`MediaSegmentDtoQueryResult`, operation `GetItemSegments`).

### 4.2 Legacy intro-skipper plugin endpoints (fallback for <= 10.11)

```
GET {server}/Episode/{id}/IntroSkipperSegments          (verified on 10.10 and 10.11 branches)
200 { "Introduction": {"EpisodeId":"uuid","Start":30.0,"End":90.0,"Valid":true},
      "Credits":      {…}, "Recap": {…}, "Preview": {…}, "Commercial": {…} }   // only keys that exist

GET {server}/Episode/{id}/Timestamps                    (verified on 10.10 and 10.11 branches)
200 { "Introduction": {"EpisodeId":"…","Start":0.0,"End":0.0,"Valid":false},
      "Credits": {…}, "Recap": {…}, "Preview": {…} }                           // all keys, zeros when absent
404 id is not an episode/movie

GET {server}/Episode/{id}/IntroTimestamps[/v1][?mode=Introduction|Credits|Preview|Recap]   (<= 10.10)
200 { "EpisodeId":"uuid","Valid":true,"IntroStart":30.0,"IntroEnd":90.0,
      "ShowSkipPromptAt":30.0,"HideSkipPromptAt":87.0 }
404 no segment of that mode
```

Times are seconds (double). `Valid` is `End > 0`. `Commercial` appears on the 10.11 branch only.
These were read from the plugin's `SkipIntroController.cs` and `Data/*.cs` on the `10.10` and
`10.11` branches; property casing follows Jellyfin's default PascalCase JSON.

Recommended fetch order: 4.1 -> `IntroSkipperSegments` -> `Timestamps` -> `IntroTimestamps` ->
chapter fallback. Remember per server which tier answered (and negative-cache 404s for the
session) so a 12.x server costs exactly one request per item.

### 4.3 MDBList Ratings plugin

```
GET {server}/Plugins/MdbListRatings/WebClientSettings            auth: any user
200 { "enableWebRatingSourceIcon": true, "enableWebAllRatingsFromCache": true,
      "webAllRatingsMode": "all" | "custom", "webAllRatingsOrderCsv": "imdb,tomatoes,…",
      "enableWebExtraTomatoesCertified": false, "enableWebExtraRottenVerified": false,
      "enableWebExtraMetacriticMustSee": false, "enableWebExtraAniList": false,
      "enableWebClickableRatingIcons": false, "enableImdbTop250Icon": false,
      "enableWebAwardBadges": false, "webAwardKeysCsv": "", "enableWebAwardNominationsBadge": false }

GET {server}/Plugins/MdbListRatings/CachedByItemId?itemId={guid}   auth: any user
GET {server}/Plugins/MdbListRatings/CachedByTmdb?type=movie|show&tmdbId={id}
200 { "hasCache": true,
      "cachedAtUtc": "2026-11-30T12:00:00+00:00",
      "ids": { "tmdb": 603, "imdb": "tt0133093" },
      "ratings": [ { "source": "imdb", "value": 8.7, "score": 87, "votes": 2100000, "url": "…" },
                   { "source": "tomatoes", "value": 83, "score": 83, "votes": null, "url": null } ],
      "whatsonFeatures": { "imdb_top_ranking": 16, "metacritic_must_see": false,
                           "rotten_tomatoes_critics_certified": true,
                           "rotten_tomatoes_users_certified": false } }
200 { "hasCache": false, "ratings": [] }      // nothing cached; no upstream fetch is triggered
400 missing/invalid parameters

GET {server}/Plugins/MdbListRatings/AwardsByImdb?imdbId=tt0133093[&keys=csv]   auth: any user
200 { "hasAwards": true, "hasNominations": false, "nominationSummary": null,
      "badges": [ { "key": "academy_awards_usa", "name": "…", "iconFile": "academy_awards_usa.png",
                    "tooltip": "…", "awardYears": ["2000"], "wonCategories": ["…"] } ] }

GET {server}/Plugins/MdbListRatings/AwardsDefinitions                          auth: any user
200 { "awards": [ {"key","name","iconFile","entryCount","isBuiltIn"} ],
      "customAwardsDirectory": "…", "customIconsDirectory": "…" }

GET {server}/Plugins/MdbListRatings/Assets/{fileName}        no auth attribute; PNG/SVG bytes
```

`CachedByItemId` accepts Movie, Series, Season and Episode ids (season/episode keys are built
from the parent show's TMDb/IMDb/TVDb id plus season/episode numbers). `value`, `score`, `votes`
may each be null; numbers may originate as strings upstream but the plugin re-serialises them as
JSON numbers. Property names are camelCase except the four `whatsonFeatures` members (snake_case).

Upstream (for reference only; a client-side fallback would need the user's own key on the TV):
`GET https://api.mdblist.com/tmdb/{movie|show}/{tmdbId}?apikey={key}` returning `type`, `ids`,
`ratings[]` (same element shape), `score_average` (0–100), `whatson_features`; rate-limit headers
`X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`; HTTP 429 when exhausted. The
older `https://mdblist.com/api/?apikey=…&i=tt…` form is not used by the plugin or by Litefin.

### 4.4 Playback (as used by JellyRust; reuse unchanged)

```
POST {server}/Items/{id}/PlaybackInfo            body: see 2.10
GET  {server}/Videos/{id}/stream.{ext}?static=true&MediaSourceId=…&PlaySessionId=…&ApiKey=…
GET  {server}<TranscodingUrl from the PlaybackInfo answer>
GET  {server}/Videos/{id}/{mediaSourceId}/Subtitles/{index}/0/Stream.{fmt}
POST {server}/Sessions/Playing | /Sessions/Playing/Progress | /Sessions/Playing/Stopped
DELETE {server}/Videos/ActiveEncodings?deviceId=…&playSessionId=…   (204; hidden from OpenAPI)
```

`ActiveEncodings` ends one superseded encoder (seek, track or quality change) without a
`Stopped` report, which would overwrite the user's resume point. On 404/405 JellyRust falls back
to a `Stopped` report flagged `Failed`.

---

## 5. webOS native video for a Rust/GLES app

### 5.1 Compositing model

- Decoded video goes to a **dedicated hardware layer underneath the UI layer**. An app must leave
  the video region transparent; an opaque background hides the picture with no playback error
  ([Media Basics](https://www.webosbrew.org/develop/guides/media-basics/),
  [Media](https://www.webosbrew.org/develop/guides/native/media)) [web].
- The app never receives decoded frames: every webOS backend renders straight to its own sink
  (no frame callback) [web, same pages]. So decoded video **cannot be sampled as a GL texture**
  (no blur, no shader effects on live video).
- All five ss4s webOS video modules advertise "video can be blended with UI"
  (`SS4S_VIDEO_CAP_TRANSFORM_UI_COMPOSITING`) [src].
- Per-pixel alpha of the UI surface is honoured; JellyRust measured the compositor multiplying its
  picture by surface alpha (2.5) [doc]. Requirements: EGL/SDL config with 8-bit alpha, clear to
  `(0,0,0,0)`, no opaque region on the `wl_surface`, alpha-accumulating blend.
- A web-app report on webOS 25 says translucent canvas content over video looks more faded than on
  other platforms; LG staff answered only that the video region is made transparent and video is
  on its own layer
  ([forum thread](https://forum.webostv.developer.lge.com/t/alpha-blending-of-canvas-on-top-of-video-looks-wrong/28222))
  [web]. Budget for tuning scrim opacities on real panels.

### 5.2 Options

| Option                                                                                                                                                                                                                          | What it is                                                                                                 | Availability                                                                                               | Fit for a VOD player                                                                                                                                                                                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **StarfishMediaAPIs, BUFFERSTREAM** (`libplayerAPIs.so.1`)                                                                                                                                                                      | In-process pipeline (libpf/GStreamer appsrc), app feeds ES with PTS. It is itself the uMediaServer client. | Every release webOS 1–11 [web]; 15 symbols unchanged 4.4.2–11.2.0 [doc]                                    | **Best.** PTS, pause, flush, public `Seek` (5+), EOS, compressed audio incl. AC-3/E-AC-3, DV and Atmos payload nodes. Used by Kodi and JellyRust.                                                                                                            |
| StarfishMediaAPIs / `com.webos.media` **URI mode** (`load` with `uri`, `type:"media"`, `payload.option.{appId,windowId}`; `subscribe` events `loadCompleted`, `currentTime`, `sourceInfo`, `videoInfo`, `endOfStream`, `error`) | TV demuxes and plays a URL in a uMediaServer-spawned process                                               | Luna API exists; OSE reference documents `windowId` [web]                                                  | Unproven for native homebrew. On webOS 4.5 ACB could not bind the out-of-process plane [doc]. On 5+ an exported-window id might work [inf]. Would give TV-native HLS and hardware subtitles but loses the DV-in-MKV and audio-conversion tricks. Spike only. |
| `libNDL_media.so.1` (`NDL_MediaLoad`, `NDL_MediaSeekTo`)                                                                                                                                                                        | File/URL playback library                                                                                  | webOS 1–11 [web]                                                                                           | No open-source reference client found; unknown plane binding and codec behaviour. Not recommended without a spike.                                                                                                                                           |
| **NDL DirectMedia** (`libNDL_directmedia.so.1`; `NDL_DirectMediaInit/Load`, `NDL_DirectVideoPlay(data,size,pts)`, `NDL_DirectAudioPlay`, `NDL_DirectVideoSetHDRInfo`)                                                           | Low-latency feed sinks                                                                                     | webOS 3.5+; ABI changed between 4 and 5 under one SONAME [web]                                             | Built for game streaming. Audio on webOS 5+ is **PCM and Opus only** (AAC/AC-3 on 4) [web], so no Dolby bitstream and no Atmos; no seek/flush semantics. Fine for Moonlight, wrong for Jellyfin.                                                             |
| NDL Esplayer (`libndl-directmedia2`)                                                                                                                                                                                            | Older feed API                                                                                             | webOS 2–3.4 [web]                                                                                          | Legacy only.                                                                                                                                                                                                                                                 |
| lgnc (`liblgncopenapi`)                                                                                                                                                                                                         | NetCast-era direct sinks                                                                                   | webOS 1–4, broken on 5 [web]                                                                               | Legacy only.                                                                                                                                                                                                                                                 |
| GStreamer directly                                                                                                                                                                                                              | The TV's own GStreamer with vendor decoder/sink elements                                                   | Present (libpf uses it; crash logs name `omxh264dec`, `dvovideosink`) [doc] but not in webosbrew's dataset | Private, SoC-specific element set, jail-dependent device nodes, no known homebrew client. Not recommended.                                                                                                                                                   |
| FFmpeg software decode + GL texture upload                                                                                                                                                                                      | Bundle codecs, upload frames                                                                               | Always                                                                                                     | Too slow at real resolution on these SoCs; webosbrew calls it a last resort [web]. Never use the TV's own FFmpeg (SONAME changes, no usable codecs) [web]. Only for thumbnails/previews.                                                                     |

Starfish vs uMediaServer are not alternatives: Starfish is the client library, uMediaServer the
resource manager behind it. The real choice is URI mode versus buffer-feed mode.

### 5.3 How moonlight-tv and ss4s are structured [src]

- **ss4s** ("Simple Sink For Streaming", LGPL-3.0, C, CMake): a small façade
  (`SS4S_PlayerOpen`, `SS4S_PlayerVideoOpen/Feed/SetHDRInfo/SetDisplayArea/SizeChanged/Close`,
  `SS4S_PlayerAudioOpen/Feed/Close`, capability queries) over dynamically loaded backend modules
  chosen by OS version and weight:
  - `smp-webos` (webOS >= 5), `smp-webos4` (= 4), `smp-webos3` (< 4): Starfish BUFFERSTREAM through
    a C++ wrapper (`StarfishMediaAPIs_C.cpp`), with a resource layer that is ACB on 3/4
    (`smp_resource_acb.c`) and exported window on 5+ (`smp_resource_webos5.c`: create window type 0,
    set `option.windowId`, place with `SDL_webOSSetExportedWindow`; ACB calls are stubs).
  - `ndl-webos5`, `ndl-webos4` (audio + video), `ndl-esplayer` (video), `lgnc`.
  - plus non-webOS modules (ALSA, PulseAudio, SDL audio, MMAL, Steam Link).
  - webOS utilities: jail check, high-end SoC check, max resolution, a Realtek fix.
- **API limits that matter**: video feed takes bytes + flags (frame start/end, keyframe) and **no
  timestamp**; modules stamp frames with wall-clock time. No pause, seek, flush or EOS. Audio
  codecs: PCM S16LE, Opus, AAC, AC-3, E-AC-3. HDR static metadata can be set. It is a live sink.
- **moonlight-tv** (GPL-3.0, C, LVGL UI): `moonlight-common-c` for the protocol, ss4s as the
  sink, module list + user preference select the backend at start; SDL for window/input (its
  HEAD commit bundles mariotaku's SDL-webOS 2.30.12 build), UI drawn over the video plane.
- Takeaway: ss4s is the proven, version-agnostic **reference** for Load payload shape and plane
  binding, and a ready-made sink for Splendid's Moonlight add-on; it is not a VOD player API.

### 5.4 HDR10 / Dolby Vision / Atmos / passthrough implications

- Buffer-feed Starfish is the only homebrew path with a demonstrated **Dolby Vision** switch
  (payload `DolbyHdrInfo` node, 2.8) including MKV sources and P7->P8.1 conversion [doc]. For
  comparison, a web-pipeline client reports DV-in-MKV direct play only from webOS 25, remuxing on
  24 and earlier
  ([Moonfin wiki](https://github.com/Moonfin-Client/Smart-TV/wiki/Playback-and-Codecs)) [web].
- HDR10/HLG need no app action on webOS 5+; on 4.x the ACB video-data envelope carries them.
- **Atmos** works as E-AC-3 JOC handed to the TV's decoder with the `immersive` hint; the TV
  decides whether to decode or pass it to ARC/eARC according to the user's sound-output setting.
- **TrueHD (and TrueHD Atmos) is not passed through from internal apps** on LG sets; LG's format
  lists omit it and other clients convert it (same Moonfin page) [web]. JellyRust's client-side
  AC-3 conversion is the practical answer; lossless Atmos needs an external player on HDMI.
- **DTS**: availability depends on model year; community reports say several model years lack
  DTS in internal apps while 2023+ regained it
  ([Kodi thread](https://forum.kodi.tv/showthread.php?tid=377052)) [web, anecdotal]. Trust the
  device codec table at runtime, never a version check.
- NDL on webOS 5+ cannot carry any Dolby bitstream (PCM/Opus only), so it rules itself out for
  Atmos.
- An HDR or DV video plane switches the panel mode; SDR UI drawn above it is shown in that mode.
  Litefin's latest commit dims OSD white specifically for DV [src: commit subject], which
  suggests UI brightness needs per-mode tuning.

### 5.5 What works without root

- Starfish buffer-feed + ACB / exported window, NDL, luna calls to configd and DB8 all run inside
  the dev-mode / Homebrew jail on ordinary sets [doc; moonlight-tv and JellyRust both install
  without root].
- Exception: Realtek `k5lp`/`k3lp` chassis jail lacks `/dev/rtkmem`; `Load` hangs. JellyRust
  detects and refuses; ss4s ships a jail check for its webOS 3/4 SMP modules [src]. The fix needs
  Homebrew Channel root.
- Replacing the system home screen itself is outside this research; assume it needs root and may
  change the launcher's window type, which could affect punch-through (open question in 7).

### 5.6 Recommendation — Jellyfin player

Adopt JellyRust's architecture unchanged in substance:

1. Starfish BUFFERSTREAM in-process; C (or `cc`-built C++) seam kept tiny; `VideoSink`-style
   trait above it with a main-thread token.
2. Plane binding chosen at runtime: `libAcbAPI.so.1` if it loads, else exported window. If
   Splendid does not use LG's SDL, implement the exported window over Wayland directly:
   `wl_webos_foreign.export_element(surface, 0 /*video_object*/)` -> event
   `wl_webos_exported.window_id_assigned(window_id, type)` ->
   `wl_webos_exported.set_exported_window(src_region, dst_region)` (protocol
   `webos-foreign.xml`, Apache-2.0). Caution: webOS Wayland extensions gained requests between
   releases without version bumps, so request opcodes must be resolved from the TV's own
   `libwayland-webos-client.so.1` interface tables at runtime rather than baked in
   ([Wayland guide](https://www.webosbrew.org/develop/guides/wayland/)) [web]. Using the system
   SDL2 (same SONAME on every release) just for window, input and these three calls is the
   lower-risk route and is what JellyRust, ss4s and Kodi do.
3. Bundle LGPL FFmpeg as shared libraries with a private suffix, demux-only + the few subtitle
   and audio decoders + AC-3 encoder; open by absolute path; no network protocols (custom AVIO).
4. Declare honest `adaptiveStreaming` envelopes per codec and session.
5. Reuse the DV, Atmos, seek-mode, release and app-switch logic rather than rediscovering it.
6. Keep URI mode as a research spike for webOS 5+ only if hardware subtitles or TV-native HLS
   become important.

### 5.7 Recommendation — live video wallpapers

Feasible, using the same plane mechanism in video-only mode, with these design rules:

- **Composition**: full-screen video rectangle on the plane; Home renders with alpha 0 where the
  wallpaper shows and translucent scrims/panels elsewhere. Glass/blur over the moving picture is
  impossible in GL (no frame access): use scrims and gradients, or ship a pre-blurred variant of
  the clip.
- **Engine**: video-only Load (JellyRust's video-only template: no audio codec,
  `needAudio:false`, `lowDelayMode:true`), honest 1080p envelope and the clip's real frame rate.
  Feed from a local file. To avoid needing a demuxer (and to keep the wallpaper
  engine free of FFmpeg), ship clips as raw Annex-B H.264 (or HEVC) plus a small frame index
  (offset, size, PTS, keyframe flag) produced at build time.
- **Seamless loop**: in buffer-feed mode the app owns timestamps, so loop by re-feeding from the
  first IDR with PTS continuing monotonically (add the clip duration each lap). No flush, no
  seek, no reload. Clip must start with an IDR, use closed GOPs and carry parameter sets at the
  keyframe [inf from the feed model; verify on device].
- **Clip profile**: H.264 High, 1920x1080, 24/30 fps, SDR BT.709, modest bitrate. Avoid 4K H.264
  (resource refusal seen on webOS 10 for 4K declarations, 2.6) and avoid HDR/DV clips (they flip
  the panel into HDR mode and distort SDR UI brightness).
- **One decoder**: assume a single main video decoder. A plane arbiter must make the wallpaper the
  lowest-priority owner: fully `Unload` it (off the frame thread; JellyRust measured 61–81 ms and
  allows up to 10 s) before the Jellyfin player or Moonlight issues its own `Load`, and restart
  it when Home is idle again. Also unload on app background and reload on foreground.
- **No flash of black**: draw a still of the clip's first frame in GL (opaque) until the pipeline
  reports its first presented frame, then fade the still's alpha to 0; reverse before unload.
  This still is also the permanent fallback when the plane is unavailable (decoder busy, k5lp
  jail, unsupported set) or when the user disables live wallpapers.
- **Alternative engine**: ss4s (LGPL-3.0) already used for Moonlight can play a wallpaper by
  feeding frames at real-time cadence, covering webOS 3–11 backends for free; trade-offs are no
  PTS control (jitter shows as dropped/duplicated frames) and low-latency tuning. Prefer the
  Starfish engine if it is in the launcher anyway; prefer ss4s if the launcher must stay free of
  GPL code and already links ss4s.
- **Unknowns to test first** (section 7): punch-through for the launcher's actual window type,
  decoder hand-off latency, idle power/thermal cost, screensaver interaction.

---

## 6. Proposed design for Splendid

### 6.1 Licensing and process architecture (decision needed)

| Option                                       | Shape                                                                                                                                               | Pros                                                                                                         | Cons                                                                                                                                                                             |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **A. Companion GPL app**                     | `splendid-jellyfin` = restyled JellyRust fork, own executable/app id, launched by Splendid with launch parameters (accent, deep link).              | Smallest effort; GPL isolated; crash isolation; decoder hand-off is automatic (launcher goes to background). | App switch instead of in-place navigation; separate sign-in store unless credentials are passed; Home widgets (Continue Watching) need Splendid's own thin Jellyfin read client. |
| **B. In-process, Splendid GPL-3.0-or-later** | Extract JellyRust's lower layers into library crates; browsing UI rewritten on Splendid's toolkit; one media engine shared by player and wallpaper. | One process, instant transitions, shared image cache and theme, single plane arbiter.                        | Whole launcher is GPL; substantial extraction work from a 456k-line app with global state.                                                                                       |
| **C. Clean reimplementation**                | Use only facts (API shapes, payload keys, symbol names) and write new code.                                                                         | Free licence choice.                                                                                         | Re-pays years of device debugging; not "based on JellyRust".                                                                                                                     |

Suggested path: decide the launcher's licence first. If GPL-3.0-or-later is acceptable, do A for
the first release and migrate to B crate by crate (media engine first, since wallpapers need it).
If not, stay on A permanently and build the wallpaper on ss4s or an independently written
Starfish sink.

### 6.2 Module layout (Option B end state; A uses the same seams inside the fork)

```
splendid-media/            (GPL if derived from JellyRust)
  sink/        VideoSink trait + StarfishSink (C seam), HostSink for desktop simulation
  plane/       PlaneArbiter: owners {Wallpaper, Player, Moonlight}; ACB | ExportedWindow binding
  demux/       FFmpeg loader (absolute path, pinned majors), AVIO sources (file, http, https)
  engine/      session, pump, seek modes, release machine, lifecycle (suspend/resume)
  caps/        device codec table, configd probes (HDR10, Dolby Vision), DV conversion
  subs/        libass worker, bitmap subtitles, charset detection
  wallpaper/   ES-file reader, loop feeder, still-frame crossfade controller
splendid-jellyfin-api/     (GPL if derived from jf/)
  auth, models, items, playback (PlaybackInfo, DeviceProfile, reports), images, trickplay
  segments/    MediaSegments + legacy intro-skipper + chapter fallback  -> Vec<Segment>
  ratings/     MDBList plugin client + formatter -> Vec<RatingBadge>
splendid-jellyfin-ui/      screens on Splendid's toolkit: home rows, library, details, player HUD
  player_hud/skip.rs       skip button + auto-skip state machine
  details/ratings_row.rs   ratings row widget
splendid-theme/            runtime tokens incl. AccentPalette (6.6)
legacy-web/                HTML/JS layer for old webOS: same REST calls, HTML5 <video>
```

### 6.3 Key interfaces (design sketches, not project code)

```rust
// segments
pub enum SegmentKind { Intro, Outro, Recap, Preview, Commercial }
pub enum SegmentSource { MediaSegments, IntroSkipperLegacy, Chapters }
pub struct Segment { pub kind: SegmentKind, pub start_ticks: i64, pub end_ticks: i64,
                     pub source: SegmentSource, pub is_final: bool }
pub enum SkipAction { None, AskToSkip, Skip }           // per kind, user setting
pub trait SegmentProvider { fn segments(&self, item: &ItemRef) -> Result<Vec<Segment>, ApiError>; }

// ratings
pub struct RatingBadge { pub family: RatingFamily, pub text: String, pub icon: IconRef,
                         pub score_0_100: Option<f32>, pub votes: Option<u32> }
pub trait RatingsProvider { fn ratings(&self, item: &ItemRef) -> Result<Ratings, ApiError>; }
pub struct Ratings { pub badges: Vec<RatingBadge>, pub awards: Vec<AwardBadge>, pub fetched_at: Instant }

// plane arbitration
pub enum PlaneOwner { Wallpaper, Player, Moonlight }
pub trait PlaneArbiter {
    fn request(&mut self, who: PlaneOwner) -> PlaneGrant;   // Granted | Deferred(until release done) | Refused(reason)
    fn release(&mut self, who: PlaneOwner);
    fn poll(&mut self);                                      // drives off-frame Unload completion
}
```

### 6.4 Skip-segment specification for Splendid

Inputs: playhead (single sample per frame), duration, `Vec<Segment>`, per-kind `SkipAction`,
player state (seeking, menu open, Up Next visible).

1. **Load** at playback start for Episode and Movie items: fetch chain of 4.1 -> 4.2 -> chapters
   according to a `source` setting (`both` default / `server` / `chapters`); drop segments with
   `end <= start`; union same-kind segments that overlap or start within 5 s; mark an Outro
   `is_final` when its end (extended through adjoining Preview segments, 2 % slack) is >= 98 % of
   the duration.
2. **Defaults**: Intro AskToSkip, Outro AskToSkip, Recap None, Preview None, Commercial None.
3. **AskToSkip**: show the button while `start <= pos < end`; raise it independently of the HUD
   for 5 s, afterwards tie it to HUD visibility; park focus on it when it appears unless a menu,
   the seek bar or Up Next has focus; hide at once on a detected seek out of the segment.
4. **Activate (OK)**: if `is_final` or `end + 1 s >= duration` -> run the end-of-item path
   (mark played, Up Next / next episode); else seek to `end` (JellyRust) or `end + 1 s` (Litefin).
   Recommendation: `end + 1 s` clamped, to land past the boundary keyframe uncertainty.
5. **Skip (auto)**: same target on entering a segment; one-shot guard per segment, re-armed only
   after a rewind to more than 2 s before its start; suppressed while a seek is in flight; show a
   brief toast so the jump is explicable.
6. **Layout**: left 6 % of width, foot at 28 % from the bottom, pill styled as an OSD button;
   focused = accent fill with on-accent ink; stack additional buttons at one button-height + gap;
   mirror for RTL; 250 ms rise-and-fade entry.
7. **Keys**: OK activates; Left/Right/Up/Down leave to the transport row; no dedicated colour key
   needed.
8. **Labels**: Skip Intro, Skip Credits, Skip Recap, Skip Preview.

### 6.5 Ratings specification for Splendid

1. **Detection** once per server session: `WebClientSettings` -> remember
   `{available, mode, order, extras, awards}`; on 404/405/403 mark unavailable for the session and
   fall back to Jellyfin fields. Re-probe on next launch.
2. **Fetch** when a details page (movie, series, season, episode) or a hero item becomes visible:
   `CachedByItemId`. Keep an in-memory LRU keyed by `(server, itemId)` with a 1 h TTL, a 10 min
   negative TTL for `hasCache:false`, and coalesce duplicate in-flight requests. Never block page
   paint on it: render the Jellyfin star/critic values first, swap to the MDBList row when it
   arrives (as Litefin does).
3. **Normalise** with the alias table and formatting rules of 3.3; dedupe by family keeping the
   highest vote count; apply custom order when the server mode is `custom`.
4. **Icons**: download from `Assets/{file}` once into the image cache (they are provider
   trademarks; fetching them from the user's own server avoids bundling them). Fallback glyph: a
   star.
5. **Layout**: one row under the tech-badge row: icon (about 26–32 px tall at 1080p), 8 px gap,
   value, 20 px between entries, wrap to a second line if needed; awards row beneath when enabled.
   Non-focusable. Honour a "score visibility" setting (all / watched only / hidden).
6. **Fallback without the plugin**: parental rating badge, star + `CommunityRating` (one
   decimal), tomato + `CriticRating` (integer %).
7. **Not recommended by default**: calling mdblist.com from the TV with a user key. It duplicates
   the server cache, needs TMDb ids, and is rate-limited per key.

### 6.6 Accent colour specification

Input: launcher accent `#RRGGBB`, delivered through Splendid's settings (Option B) or launch
parameters / a small IPC message (Option A), with live update when the user changes it.

Derive a palette at runtime (rules read from Litefin's `ThemeUtils`):

| Token           | Rule                                                                                                             | Default for `#6b6ede` |
| --------------- | ---------------------------------------------------------------------------------------------------------------- | --------------------- |
| `accent`        | as given                                                                                                         | `#6b6ede`             |
| `accent_hover`  | HSL lightness + 10 (max 100)                                                                                     | `#9597e7`             |
| `accent_active` | HSL lightness − 10 (min 0)                                                                                       | `#4145d5`             |
| `accent_tint`   | accent at alpha 0.20                                                                                             | —                     |
| `row_focus`     | accent at alpha 0.15                                                                                             | —                     |
| `accent_dark`   | same hue, saturation clamp(S x 0.5, 15, 40), lightness 10; used at alpha .65 / .85 for tinted panels             | `rgb(17,18,34)`       |
| `ink_on_accent` | relative luminance > 0.4 -> hue, min(S x 1.4, 90), L 12 (dark ink); else hue, min(S x 1.1, 80), L 90 (light ink) | `#d4d5f7`             |

Map onto JellyRust's roles: `BRAND_FILL` = accent, `BRAND_FILL_HOVER`, `BRAND_FILL_ACTIVE`,
`BRAND_INK` = ink_on_accent, `BRAND_TINT`, `BRAND_ROW_FOCUS`, `BRAND_PANEL(_FOCUS)` = accent_dark
at .65/.85, `SELECTED_FILL` = ink_on_accent, `SELECTED_INK` = accent, `BRAND_ACTIVE_INK` = accent,
`FOCUS_RING` = accent, progress gradient accent -> accent_hover, plus the sidebar and OSD roles.
Work item: turn those `pub const`s into fields of a `Theme` value handed to painters (or a
`static` `RwLock`/atomics snapshot read once per frame), keep the primitive ladder private, and
add a contrast guard (Litefin's own default pair is only 2.99:1, so clamp unusually light or dark
accents).

### 6.7 Crate choices

Proven on device in JellyRust (licences from its notices):

| Need                                         | Choice                                          | Licence                                                 |
| -------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------- |
| JSON                                         | `serde`, `serde_json`                           | MIT OR Apache-2.0                                       |
| Image decode                                 | `image` (jpeg, png features)                    | MIT OR Apache-2.0                                       |
| Dolby Vision RPU                             | `dolby_vision` 3.4                              | MIT                                                     |
| Subtitle charsets                            | `encoding_rs`, `chardetng`                      | (Apache-2.0 OR MIT) AND BSD-3-Clause; Apache-2.0 OR MIT |
| QR for Quick Connect                         | `qrcodegen`                                     | MIT                                                     |
| FFI basics                                   | `libc`                                          | MIT OR Apache-2.0                                       |
| i18n                                         | ICU4X crates                                    | Unicode-3.0                                             |
| HTTP/TLS                                     | the TV's libcurl via `dlopen` (no crate)        | system library                                          |
| Demux                                        | FFmpeg 9.x shared, bundled                      | LGPL-2.1-or-later                                       |
| Text subtitles                               | libass + FreeType + FriBidi + HarfBuzz, bundled | ISC; FTL; LGPL-2.1-or-later; Old MIT                    |
| Live sink for Moonlight / optional wallpaper | ss4s                                            | LGPL-3.0                                                |

Candidates not validated by any inspected project (licences from general knowledge; confirm with
`cargo deny` before adopting): `wayland-client`/`wayland-sys` (MIT) for a no-SDL window and the
exported-window protocol; `khronos-egl` (MIT OR Apache-2.0); `glow` (MIT OR Apache-2.0 OR Zlib);
`libloading` (ISC) instead of a hand-rolled `dlopen` binder; `lru` (MIT); `ureq` (MIT OR
Apache-2.0) + `rustls` (Apache-2.0 OR ISC OR MIT) + `webpki-roots` as an alternative to system
libcurl if stale TV certificate stores become a problem (another client reports old sets failing
modern Let's Encrypt chains, per the Moonfin wiki) — cross-compiling `ring` for soft-float ARM
needs its own check.

Toolchain: start from JellyRust's proven recipe (`arm-unknown-linux-gnueabi`, nightly
`build-std`, `target-cpu=cortex-a9`, `-neon`, webosbrew NDK). Evaluating the stable tier-2
`armv7-unknown-linux-gnueabi` target to drop nightly is reasonable but untested here [inf].

### 6.8 Legacy HTML/JS layer

The REST contracts in section 4 are identical for a web layer. Differences: playback goes through
HTML5 `<video>` (URI pipeline, TV-native subtitles, DV-in-MKV limitations noted in 5.4); the skip
button and ratings row are plain DOM using the same state machine and formatter rules. Write it
fresh from this document rather than copying Litefin files (licence ambiguity, 3.1).

---

## 7. Risks, open questions, device checklist

1. **Licence decision** for the launcher (6.1) gates everything else.
2. Does the video plane punch through for the launcher's real window type (if it replaces the
   system home rather than running as an ordinary full-screen app)? Test on webOS 4.x (ACB) and
   on 5+ (exported window).
3. Wallpaper hand-off: time from "play pressed" to wallpaper `Unload` complete to player first
   frame, on a 2019 set and a 2025 set. Target and fallback behaviour if it exceeds a budget.
4. Seamless loop by PTS continuation: confirm no stall at the lap boundary on webOS 4.x and 10.x;
   confirm the `adaptiveStreaming` envelope accepted for 1080p H.264 on every test set.
5. Idle cost of a permanently decoding wallpaper (SoC temperature, UI frame pacing at 60 fps) and
   interaction with the TV's screensaver and OLED care features.
6. Translucent scrim appearance over the plane on webOS 25 (forum report of faded blending).
7. k5lp/k3lp jail (`/dev/rtkmem`): detect and fall back to the still wallpaper; player needs the
   root repair.
8. Legacy intro-skipper JSON on <= 10.9 servers not source-verified here; treat fields as
   optional and tolerate missing keys.
9. MDBList: `CachedByItemId` returns nothing until the server's scheduled task has run; surface a
   hint in settings instead of an empty row. Plugin builds exist only for Jellyfin 10.11 and 12.x.
10. Litefin's skip code runs for episodes only; decide whether Splendid follows Litefin (episodes)
    or JellyRust (episodes and movies). Media segments can exist for movies.
11. JellyRust's webOS 4.x in-place seek relies on decompile-derived private offsets; keep its
    guards and the Reload fallback.
12. Passwords: JellyRust dev builds log key presses; ensure release builds of any fork drop the
    dev feature set before adding a password field.

## 8. File index

- Report: `/home/claude/research/player.md`
- JellyRust licence copy: `/home/claude/research/jellyrust-LICENSE.txt`
- Key JellyRust files: `rust-modules/src/player/CLAUDE.md`, `docs/agent-reference.md`,
  `docs/webos5-port.md`, `docs/jellyfin-playback.md`, `docs/dolby-vision.md`,
  `docs/remote-keys.md`, `docs/litefin-look.md`, `src/starfish.c`,
  `rust-modules/platform/src/tv/sink.rs`, `rust-modules/src/player/engine.rs`,
  `rust-modules/src/jf/{api,models,playback,url}.rs`, `rust-modules/src/appkit/skip_pill.rs`,
  `rust-modules/src/ui/theme.rs`, `docs/jf-api/jellyfin-openapi-12.0.json`
  (all under `/home/claude/research/src/jellyrust/repo/`).
- Key Litefin files: `src/plugins/installed/skip-intro/{index.js,skip-intro.css}`,
  `src/plugins/installed/mdblist-ratings/{index.js,ratingsFormatter.js,mdblist-ratings.css}`,
  `src/plugins/{PluginWidgetHost,ServerPluginClient}.js`, `src/utils/{PlayerSettings,ThemeUtils,visibility}.js`
  (under `/home/claude/research/src/litefin/repo/`).
- intro-skipper: `IntroSkipper/Controllers/{SkipIntroController,SegmentsController}.cs`,
  `IntroSkipper/Data/{Segment,Intro,TimeStamps,AnalysisMode}.cs` on branches `10.10`, `10.11`, `12.0`.
- MDBList plugin: `Jellyfin.Plugin.MdbListRatings/Api/*.cs`, `Ratings/Models/MdbListModels.cs`,
  `Ratings/MdbListClient.cs`, `manifest.json`.
- ss4s: `include/ss4s/*.h`, `modules/webos/{smp,ndl,lgnc,utils}`.
