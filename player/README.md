# Splendid Player

The native Jellyfin player Splendid opens for movies and episodes: hardware playback through LG's
own media pipeline (Dolby Vision, HDR10, HLG, Atmos and passthrough where the TV has them), the
accent you chose in Splendid, and Skip Intro / Skip Credits the way Litefin does it.

It is a **separate app** (`uk.scoty.splendid.player`), licensed **GPL-3.0-or-later** (`LICENSE`),
because it is a modified [JellyRust](https://github.com/mac-lucky/jellyrust) by macluckylab
(itself a modified Native Jelly and PlxNative). The Splendid launcher stays MIT: it only starts
this app with launch parameters and never links to it. Without Splendid Player installed, Splendid
plays everything in its web player instead (Settings › System › Playback chooses).

## How it is kept

This folder holds Splendid's changes, not a copy of JellyRust:

| File           | What it is                                                                                        |
| -------------- | ------------------------------------------------------------------------------------------------- |
| `upstream.env` | The JellyRust repository and the commit the player is built from.                                 |
| `patches/`     | Splendid's changes, one `git format-patch` file per change, applied in order.                     |
| `fetch.sh`     | Checks out that commit into `work/jellyrust` and applies the patches.                             |
| `build.sh`     | Builds the `.ipk` there with JellyRust's own Makefile.                                            |
| `branding/`    | Splendid Player's icon and splash (rendered from `assets/brand/player.svg` by `tools/brand.mjs`). |

```sh
sh player/fetch.sh     # → player/work/jellyrust (a git checkout on branch "splendid")
sh player/build.sh     # needs JellyRust's toolchain: work/jellyrust/docs/building.md
```

To change the player, commit in `work/jellyrust` and refresh the series:

```sh
cd player/work/jellyrust
git format-patch --binary --no-signature -o ../../patches "$(. ../../upstream.env; echo $UPSTREAM_COMMIT)"..splendid
```

Moving to a newer JellyRust: change `UPSTREAM_COMMIT`, run `fetch.sh`, fix any patch that no
longer applies, and refresh the series as above.

## The patches

1. **Identity.** App id `uk.scoty.splendid.player` (with `.debug` and `.nightly` flavours), title
   "Splendid Player" and Splendid's own icon and splash: JellyRust's `TRADEMARKS.md` reserves its
   name and artwork. `SPLENDID.md` in the tree states the modifications (GPLv3 section 5a).
2. **Accent.** The violet brand family is replaced, where colours are uploaded to the GPU, by
   shades derived from Splendid's accent (Litefin's rules); a gradient accent runs the progress bar
   from one colour to the other. Opened on its own, the player uses Splendid's default accent
   (Citrus, yellow to cyan).
3. **Launch parameters, skip segments, deep link.**
   - Splendid passes the accent, the skip choices and the title to open (`argv[1]`, parsed by
     `nj_platform::tv::launch`; the token it sends is not kept).
   - Segments come from Media Segments, then Intro Skipper's older `Timestamps` and
     `IntroTimestamps` endpoints, then chapter names, merged per type.
   - Recaps and previews get their own Skip buttons. Each type can be off, ask, or skipped
     automatically.
   - The title plays as soon as a session for the same server and user is seated. Leaving the
     player returns to Splendid. Sign in to Splendid Player once; after that, Splendid's Play
     button starts playback straight away.

## Launch parameters

Splendid's `native_player_params` (`src/main.rs`) builds them:

```json
{
  "splendid": 1,
  "server": "http://192.0.2.10:8096",
  "userId": "…",
  "token": "…",
  "deviceId": "…",
  "itemId": "…",
  "mediaSourceId": "…",
  "positionMs": 0,
  "accent": { "a": "#a978ff", "b": "#3fa2ff", "kind": "gradient", "ink": "#121519" },
  "skip": {
    "source": "both",
    "Intro": "AskToSkip",
    "Outro": "AskToSkip",
    "Recap": "None",
    "Preview": "None"
  },
  "returnTo": "uk.scoty.splendid"
}
```

## Licence obligations

Each Splendid Player release must ship its complete corresponding source next to the `.ipk`:
`upstream.env`, `patches/` and the build scripts (or the patched tree itself), together with
JellyRust's own release duties (FFmpeg's source and build script; see JellyRust's `LICENSING.md`).
`.github/workflows/player.yml` does this on a `player-vX.Y.Z` tag: it builds the `.ipk` and,
with JellyRust's own `ci/prepare-source-release.py`, the complete source of that exact build (the
patched tree, the locked crates and FFmpeg), plus FFmpeg's tarball, its build script and the
patch series.
