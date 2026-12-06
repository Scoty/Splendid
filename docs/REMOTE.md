# Remote debugging and control

The Splendid server is a small program for a home server or NAS (in Docker) that shows every
Splendid TV in the house on one web page: health, logs, the screen, and the safety net, with
buttons to restart, roll back, give Home back to LG, install a build or press remote keys.

```
 TV (splendid-helper agent) ──── outbound WebSocket, device token ────▶ splendid-server ◀── browser (admin token)
```

The TV connects **out** to the server. Nothing new listens on the TV, and the server can only ask
for a fixed list of typed commands (no shell, no raw luna calls).

## Run the server

```sh
curl -O https://raw.githubusercontent.com/Scoty/Splendid/main/server/compose.yaml
SPLENDID_PUBLIC_URL=http://nasname.local:5299,http://192.0.2.10:5299 docker compose up -d
docker compose logs splendid-server   # shows the pairing link
```

Open the pairing link in each browser that should use it. It carries the admin token in the part
of the address after `#`, which the browser keeps to itself; the page stores it and removes it
from the address bar.

| Variable                     | Default                             | Meaning                                                                                                        |
| ---------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `SPLENDID_PUBLIC_URL`        | none                                | The addresses you open the page at, comma-separated. Browsers may use only these names, or a plain IP address. |
| `SPLENDID_PORT`              | `5299`                              | Port.                                                                                                          |
| `SPLENDID_LISTEN`            | `0.0.0.0` (Docker), `127.0.0.1`     | Address to listen on.                                                                                          |
| `SPLENDID_DATA`              | `/data` (Docker), `./splendid-data` | Admin token, paired TVs, uploaded builds.                                                                      |
| `SPLENDID_TOKEN`             | random, kept in the data folder     | Your own admin token: 16+ letters, digits, `-`, `_`, `.`, `~`.                                                 |
| `SPLENDID_ALLOWED_NETWORKS`  | none                                | Extra client networks (CIDR) besides loopback and the private ranges.                                          |
| `SPLENDID_ALLOW_ANY_NETWORK` | off                                 | `1` accepts any client address. Only behind your own authenticating proxy.                                     |

Without Docker: `cargo run --release -p splendid-server` (it then listens on 127.0.0.1 only).

## Pair a TV

1. On the page, **Add a TV** and name it. The page shows a command with a one-time device token
   and the server's public key.
2. Run it on the TV as root (SSH, or the Homebrew Channel's terminal):

   ```sh
   printf '%s' <token> | sh /media/developer/apps/usr/palm/applications/uk.scoty.splendid/tv/splendidctl \
     remote set http://192.0.2.10:5299 - <server key>
   ```

   The token comes on standard input (`-`), so it never shows in the process list. This writes
   `/var/lib/splendid/agent.json` (mode 0600) with the server key **pinned**, and starts the agent
   under the safety-net supervisor, which keeps it connected and reconnects with back-off.

3. `splendidctl remote off` disconnects the TV and deletes its settings. Removing the TV on the
   page revokes its token at once.

## What the page can do

Each TV's page has three tabs: **Control** (below), **Metrics** and **Settings**.

- **Metrics** (after GlassHouse's Metrics screen), with Volume, Mute and a Remote at the top:
  - _Overview_: SoC temperature with its lowest and highest in the last hour and the CPU and GPU
    clocks; CPU use per core (parked cores shown as such) and its split; memory, cache and swap
    (zram); network rate, Wi-Fi signal and totals; app storage and flash health; the Magic
    Remote's battery, model and signal; what is on screen (the input, its resolution and refresh,
    HDR, Game mode, VRR, ALLM); panel hours, uptime and what switched the TV on.
  - _Performance_: CPU, memory, temperature, clock and network over 5 minutes, an hour or 24
    hours (the server keeps an hour of 5 s points and a day of minute means for each TV).
  - _Storage_: partitions, the eMMC's own wear estimate and the apps using the most memory.
  - _HDMI_: each input with a signal: resolution and refresh, colour format and depth, the
    deepest colour the link could carry, pixel clock, the link (TMDS or FRL) and how full it is,
    HDCP, VRR, ALLM, QMS, DSC, Dolby Vision, link errors.
  - _Watch time_ (when **Record watch time** is on): time per app and input for today, 7 or 30
    days, and the last 14 days. Off by default; turning it off deletes the record.
  - _System info_: model, webOS and firmware, board and SoC, panel, Splendid and Homebrew Channel
    versions, kernel, network addresses.

  The live numbers come from the telemetry every TV sends; the rest is read from the TV only
  while the tab is open. A TV with an older Splendid shows the live numbers only.

- **Settings**: every setting of Splendid's own Settings on the TV, and the TV controls
  (picture mode, OLED light, energy saving, sound output, sleep timer, screen shift, logo
  luminance, LG's ads and promotions, Quick Start+, blocking TV updates, screen off, restart,
  power off), what the remote's buttons open (any app on the TV, by name) and what LG collects
  (kept off, and what is on now), page by page as on the TV. A change is sent at once and shows on the TV at once,
  without restarting Splendid. The pages and their settings come from the TV itself, so a TV
  with a newer Splendid shows its new settings here too. Settings that need root say so on a TV
  without it. Restarting or turning off the TV asks first.
- **Health**: CPU, memory, SoC temperature over the last hour, panel hours, uptime, load,
  storage wear and network rate (the same numbers as the launcher's TV status widget).
- **Safety net**: whether Splendid is Home, the installed and last-known-good builds, crash trips;
  restart the launcher, open LG Home now, resume, roll back, give Home back to LG, reboot.
- **Logs**: the launcher, supervisor, boot hook and system logs; reload or follow live.
- **Screen**: a screenshot.
- **Remote**: arrows, OK, Back, Home, playback and volume keys; open an app by id.
- **Preferences**: read the launcher's preferences, edit them and restart with them. Sign-in
  secrets (Jellyfin and Plex tokens, the YouTube client secret and refresh token) never leave the
  TV: they show as `(kept on the TV)`, and the TV keeps its own value wherever that comes back.
- **Builds**: upload an `.ipk` and install it on a TV. The TV checks its SHA-256 and installs it
  as a trial build: if it crash-loops, the safety net rolls back to the last-known-good build.

Actions that change the TV (back to LG, roll back, install, replace preferences, reboot) ask
for confirmation, and the server refuses them without it.

## Security

The server follows LG Dev Manager's LAN model:

- **Local network only.** Clients must come from loopback, a private range (RFC 1918, link-local,
  CGNAT/Tailscale, IPv6 ULA) or `SPLENDID_ALLOWED_NETWORKS`. Use host networking so the server
  sees real client addresses.
- **No DNS rebinding.** Browser requests must name a configured host (`SPLENDID_PUBLIC_URL`),
  `localhost` or an IP address.
- **Same-origin changes.** Requests that change something (and WebSocket upgrades) are refused when
  their `Origin` is another site.
- **Tokens.** One admin token for browsers, one token per TV. TV tokens are stored only as
  SHA-256; all comparisons are constant-time and a wrong token waits a second (at most 32 wait at
  once). Tokens are checked before a request takes one of the 64 request slots and before its
  body is read. The browser's live connection sends the token as a WebSocket subprotocol, never
  in a URL.
- **Signed commands.** The server signs every request with its Ed25519 key (kept in `/data`) over
  the TV's id, a random nonce the TV chose for this connection and a request id that only goes up.
  The TV checks it against the key it pinned at pairing and ignores anything else, so someone who
  can see or answer the traffic between the server and a TV cannot command that TV or replay a
  command. This does not protect the admin token: see **Plain HTTP** below.
- **Plain HTTP.** By default the server speaks plain HTTP, and the page sends the admin token with
  every request. Anyone who can watch your network (a shared Wi-Fi, a compromised device, ARP
  spoofing) can read it and then do everything the admin can, including installing a build that
  runs as root on every paired TV. The page shows a warning whenever it is opened over plain HTTP
  from another machine. Put the server behind an HTTPS reverse proxy (below) unless you trust
  everything on your network. A sniffed TV token lets someone pose as that TV to the server (show
  false status, receive the commands meant for it, download builds), but not command the TV.
- **Typed commands only.** App ids, build paths, hashes and log sizes are validated on the server
  and again on the TV. There is no shell or luna passthrough. One command is powerful by design:
  **install** puts a build on the TV that the safety net later trusts and runs, including its
  helper as root. The admin token is therefore as good as root on every paired TV; keep it like a
  root password.
- **Bounded.** Uploads are refused before a byte is read without the admin token and are streamed
  to disk (192 MiB at most); downloads are streamed; log lines, log buffers, status and frame sizes
  from TVs are capped; at most 64 requests run at once and each must finish in 5 minutes; the
  container has a memory limit.
- **Locked-down container.** A static binary in an empty image, as user 10001, read-only root
  filesystem, all capabilities dropped, `no-new-privileges`; `/data` is the only writable place.
- **Strict page.** `Content-Security-Policy: default-src 'none'` with only the page's own script
  and styles; nothing from a TV is inserted as HTML.

Don't expose it to the internet: no port forwarding, no tunnel (a Cloudflare Tunnel included). It
speaks plain HTTP; for encryption put it behind your own HTTPS reverse proxy on the LAN and list the
proxy's `https://` address in `SPLENDID_PUBLIC_URL` (the TV then uses `wss://`). Behind a proxy the
server sees the proxy's address, so the local-network check no longer tells clients apart: the
proxy must only be reachable from your network. When you set `SPLENDID_TOKEN` yourself it is never
printed; the generated one is printed once per start as the pairing link.

## Protocol

`protocol/` (`splendid-protocol`) is shared by the TV agent (`helper/src/agent.rs`) and the
server. JSON over WebSocket at `/api/agent`, `Authorization: Bearer <device token>`:

- TV → server: `hello` (first frame; protocol version, a random nonce for the connection, model, webOS, versions, commands),
  `status` every 10 s, `telemetry` every 5 s, `log` lines for followed logs, `reply`.
- Server → TV: `request {id, command, signature}` (Ed25519 over `request_message`) and `ping`.

Commands: `status`, `telemetry`, `logs`, `follow`, `restart`, `lg-home`, `stock`, `resume`,
`rollback`, `key`, `screenshot`, `install`, `get-preferences`, `set-preferences`, `launch`,
`reboot`, `get-settings`, `set-settings`, `metrics`, `watch-time`. Builds are downloaded from
`/api/builds/<file>.ipk` with the device token.

`metrics` answers `protocol::metrics::Metrics`: system info, what is on screen, the remote, each
HDMI input (from the TV's HDMI status files, the way GlassHouse reads them), storage, flash
health, network and the apps using the most memory. Luna answers are kept for a minute or more,
so the page asking every few seconds costs the TV about two luna calls. `watch-time` answers
seconds per app per UTC hour for the last 35 days, with the apps' names. The page uses them only
when `hello.commands` lists them.

Settings follow one schema, `protocol/src/settings.rs`: each setting's id, page, kind (toggle,
choice, number, text, app, action, info) and where its value lives (a Splendid preference, an LG
setting, a value worked out as root, or an action). An `app` setting takes one of its options or
an installed app's id. `get-settings` answers `{schema, values, root, launcher, apps, pageNotes}`:
`apps` is the TV's apps (`[{id, title}]`, by name) for `app` settings, `pageNotes` what the TV
says above a page (why its remote buttons are left alone, say); `set-settings {changes: {id: value}}` (at most 64) answers
`{results: {id: "ok" | why not}}`. A change set is checked whole against the schema: one unknown
id or bad value refuses it. Splendid's own settings go to the running launcher through
`/var/run/splendid/settings.json` (only root can write there; answered in
`inbox/settings-done`), which applies them as if they were chosen on the TV; with no launcher
running the agent writes the preferences file. LG's settings and the TV's actions are done by
the agent. The server refuses a known setting with a bad value, and asks for confirmation for an
action that asks first or an id it doesn't know (a newer TV's).

Browser API (all with `Authorization: Bearer <admin token>`): `GET/POST /api/devices`,
`GET/DELETE /api/devices/{id}`, `GET /api/devices/{id}/logs?source=`,
`POST /api/devices/{id}/command` (`{"command": {...}, "confirm": true}`), `GET/POST /api/builds`,
`DELETE /api/builds/{name}`, and the live event socket `/api/events`.

## Publishing the image

`.github/workflows/release-server.yml` runs on a `server-vX.Y.Z` tag that matches
`server/Cargo.toml`: it builds the image, runs `server/scripts/docker-smoke.sh` against it, then
pushes `ghcr.io/scoty/splendid-server` for amd64 and arm64 with provenance and an SBOM.
