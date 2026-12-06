# Working on Splendid

Splendid is a launcher for LG webOS TVs: a Rust launcher (`src/`), a root helper and safety net
(`helper/`, `tv/`), a remote server (`server/`, Docker), web companions (`extras/`) and Splendid
Player as a GPL patch series (`player/`). Start with [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Rules

- **Safety first.** Anything that touches Home takeover must keep every way back to LG's Home in
  [docs/SAFETY-NET.md](docs/SAFETY-NET.md) working, and must be covered by `helper/src/tests.rs` or
  `tests/safety-net.test.sh`. Never write to system paths; the takeover stays a bind mount.
- **Speed.** No work on the UI thread that can wait on the network or disk; nothing animates while
  idle; a feature someone may not use is an add-on (`src/addons.rs`) and does nothing when off.
- **Style.** New UI follows the existing Luma-derived look: calm motion, the accent, the settings
  list patterns in `src/tvos_settings_view.rs`. Text says what something does, plainly.
- **Licences.** The launcher is MIT. Code from JellyRust stays in `player/patches/` (GPL) and is
  never copied into the launcher. Credit new third-party material in
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); run `node tools/notices.mjs` after changing
  Rust dependencies.
- **No secrets, no real addresses** in the repository: use RFC 5737 addresses (`192.0.2.x`) in
  tests and docs. Tokens are never logged.

## Checks

```sh
pnpm test            # release, safety-net shell, NDL race, icon and web-player tests, then cargo test --workspace
pnpm check           # version sync, oxlint, clippy -D warnings
pnpm format:check    # cargo fmt and oxfmt
node tools/notices.mjs --check
```

Desktop preview: `pnpm assets && pnpm dev`. Rendering is checked with screenshots
(`--script ... --screenshot`, see [development.md](development.md)); the TV is the final check for
Home takeover, video and playback.

## Commits

Conventional Commits (`feat:`, `fix:`, `docs:` …), one change per commit, committed as `IfSugar`.
Releases: the launcher on `v*` tags (`pnpm changeset`), the server on `server-v*`, Splendid
Player on `player-v*`.
