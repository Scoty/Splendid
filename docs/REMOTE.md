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

### From the TV

1. On the TV, open **Settings › System › Splendid as Home › Splendid server** (it needs a rooted
   TV). Splendid looks for the server: its mDNS announcement (`_splendid._tcp`, sent by the server
   when it listens on the network), else port 5299 on the TV's own /24. Each answer must say it
   is a Splendid server (`GET /api/hello`). One server is asked at once; with several, choose one.
2. The TV shows a six-digit code. On the server's page the request appears under **Waiting to
   connect** with the same code. Check that the codes match, name the TV and **Approve** (or
   **Deny**). The TV picks up its device token, pins the server's key and connects by itself.
3. **Back** on the TV takes the request back; a request no one decides ends after ten minutes.
   Once connected, the same Settings row offers **Disconnect**.

The page also lists **TVs on your network**: LG TVs that answer an SSDP search (webOS's
second-screen and DIAL services, as LG Dev Manager finds them), each marked connected, asking to
connect, or not connected. The server needs host networking for the announcement and the search;
in a bridged container neither reaches the network, and pairing over SSH (below) still works.

### Over SSH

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

Each TV's page has two tabs: **Control** (below) and **Settings**.

- **Settings**: every setting of Splendid's own Settings on the TV, and the TV controls
  (picture mode, OLED light, energy saving, sound output, sleep timer, screen shift, logo
  luminance, LG's ads and promotions, Quick Start+, blocking TV updates, screen off, restart,
  power off), page by page as on the TV. A change is sent at once and shows on the TV at once,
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
- **Pairing from the TV.** Anyone on the local network may ask to connect (`POST /api/pair`
  needs no token), so requests only wait for an admin: they live in memory, at most eight at a
  time and two per address, for ten minutes, with a 4 KiB body. Nothing is added until an admin
  approves on the page. The device token then goes once, to the holder of the request's secret.
  The code both sides show is derived from the server key the TV received, the request id and the
  TV's own random nonce: approve only the request whose code the TV shows, and someone else's
  request (or a server key swapped on the way by something that cannot also choose the request
  id) shows a different code. Over plain HTTP, pairing trusts the network as much as the admin
  token does: someone who can rewrite the traffic between the TV and the server while you pair
  can still stand in between. With an `https://` address the TV checks the server's certificate.
  The TV keeps the request's secret root-only in `/var/run/splendid` and drops it when pairing
  ends; the code is on a world-readable board there for Settings.
- **Finding TVs.** The server only sends SSDP searches and reads the description of a TV that
  answered, from that TV's own address (never another host an answer names), 64 KiB at most.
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
`reboot`, `get-settings`, `set-settings`. Builds are downloaded from `/api/builds/<file>.ipk` with
the device token.

Settings follow one schema, `protocol/src/settings.rs`: each setting's id, page, kind (toggle,
choice, number, text, action, info) and where its value lives (a Splendid preference, an LG
setting, a value worked out as root, or an action). `get-settings` answers
`{schema, values, root, launcher}`; `set-settings {changes: {id: value}}` (at most 64) answers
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
`DELETE /api/builds/{name}`, `GET /api/pair` (requests waiting), `POST /api/pair/{id}/approve`
(`{"name": ...}`), `POST /api/pair/{id}/deny`, `GET /api/scan` (LG TVs on the network), and the
live event socket `/api/events`.

Pairing from the TV (`splendid_protocol::pairing`, no admin token): `GET /api/hello`,
`POST /api/pair` (`{name, model, webos, nonce}` → `{id, secret, key}`), and with
`Authorization: Bearer <secret>` `GET /api/pair/{id}` (`pending`, `approved` with the token once,
or `denied`) and `DELETE /api/pair/{id}` (take it back). On the TV:
`splendidctl remote pair URL` and `remote pair-cancel`.

## Publishing the image

`.github/workflows/release-server.yml` runs on a `server-vX.Y.Z` tag that matches
`server/Cargo.toml`: it builds the image, runs `server/scripts/docker-smoke.sh` against it, then
pushes `ghcr.io/scoty/splendid-server` for amd64 and arm64 with provenance and an SBOM.

A pull request from this repository also gets a test image, for trying the server on a real home
server or NAS before a release: CI pushes the smoke-tested amd64 image as
`ghcr.io/scoty/splendid-server:pr-<number>` on every push to it, and
`.github/workflows/remove-pr-image.yml` removes it when the pull request is closed. To try one, use
that tag as `image:` in `server/compose.yaml`.
