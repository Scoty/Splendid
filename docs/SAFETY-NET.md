# The safety net

Splendid can replace LG's Home on rooted webOS 10/25 and 11/26 TVs. A Home app that crashes is
worse than any other app that crashes: the Home button stops working. So the takeover sits inside
layers that each work when the ones above them have failed, and every one of them ends in the same
place: LG's own Home, untouched.

The design follows [GlassHouse](https://github.com/rorygallagher2024/glasshouse) (failsafe flag,
boot-attempt counting, a watchdog that knows about suspend, nothing persistent in system paths) and
the takeover method of [lg-luma](https://github.com/ecklf/lg-luma)'s `tv-helper`.

## The takeover

`splendid-helper` stages a manifest at `/var/lib/splendid/stage` with LG Home's id
(`com.webos.app.home`, type native, main `splendid`, `appCategory: ["home"]`, invisible) and
symlinks to the installed launcher, its libraries and assets. It bind-mounts that stage over
`/usr/palm/applications/com.webos.app.home` and makes SAM read it again with `blockSystemApp`
then `releaseBlockSystemApp` (with `forceBlockSystemApp: false` when the TV's schema asks for it),
checks the result with `getAppInfo`, and only then stops LG's Home process. SAM is never
restarted.

A bind mount is volatile: **a reboot always starts from LG's stock Home**, and Splendid takes over
again only when the supervisor decides it is safe. Nothing under `/usr`, `/etc` or LG's
preferences is written. webOS 9 and older lack `releaseBlockSystemApp` and are refused.

## The layers

| Layer                                    | Runs as                | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ---------------------------------------- | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Homebrew Channel failsafe                | HBC                    | After a boot that died while running hooks, HBC skips every hook (its `webosbrew_failsafe` flag).                                                                                                                                                                                                                                                                                                                                                                                                         |
| Boot hook (`tv/boot.sh`)                 | root, pure POSIX shell | Releases a stale block of LG Home; removes every trace if Splendid was uninstalled; honours `SPLENDID_SAFE` on any USB stick; counts boot attempts and enters safe mode after two boots in a row without a healthy start (a boot that ended in Splendid's own Restart counts as healthy: it takes the `restarted` mark once and tells the supervisor; a boot that left the TV off is taken out of the count again, see below); starts the supervisor detached (`systemd-run --scope`). Never blocks boot. |
| Supervisor (`splendid-helper supervise`) | root                   | Applies the takeover (three tries, 10 s apart, then four more 30 s, 1, 2 and 4 minutes later; Splendid comes to the front in place of LG's Home, or whatever is in front after Splendid's Restart) and watches the launcher (below).                                                                                                                                                                                                                                                                      |
| Launcher heartbeat                       | the launcher           | Writes `/var/run/splendid/inbox/beat` (uptime, pid, version, frame count, `shown` or `hidden`) once a second from the render loop; reads `degraded` to start in safe start (add-ons off).                                                                                                                                                                                                                                                                                                                 |
| Last known good (LKG)                    | supervisor             | A build that ran healthy for 90 s is copied to `/media/developer/splendid/lkg` with a SHA-256 manifest, whose own hash is kept in root's `/var/lib/splendid/lkg.json`. Rollback copies it into a new root-only folder and checks that copy: every listed file must match, and a link, special file or unlisted file refuses it.                                                                                                                                                                           |
| `splendidctl`                            | root shell             | Every action by hand over SSH; `splendidctl emergency` restores LG Home in pure shell when every binary is broken.                                                                                                                                                                                                                                                                                                                                                                                        |
| Uninstall reaper                         | supervisor             | When the package is gone (60 s and `getAppInfo` agrees): remove the players Splendid installed, unmount, remove the hook and all state.                                                                                                                                                                                                                                                                                                                                                                   |

Builds are told apart by version, a dev build (all of them carry the version being worked on)
by `<version>+b<number>` and any other build that is not a release, such as a pull request's CI
build, by `<version>+g<commit>`, all from its `build.json` (`splendid_protocol::build`), in the
heartbeat and in the helper alike. So every new dev or test build is put on trial, confirmed
after 90 s and kept as the last known good build, and the confirmed build's helper becomes the
recovery copy in `bin/`. A build made outside CI has no commit and is its plain version.

An update leaves nothing of the build before running. Installing the package replaces its files
under the running launcher, whose executable then shows as deleted: the supervisor ends that
launcher, cleanly (SIGTERM, and it is not counted as a crash), as soon as another app is in
front and never while Home or Splendid is on screen, so the next Home press starts the new
build. Once that build is confirmed and its helper copied to `bin/`, the supervisor ends what it
started (the agent, the YouTube listener, Home's registration) and runs the new helper in its own
process (`exec`, so `supervisor.pid` stays true). The same copied again (`enable` run twice)
changes nothing. Home's registration also ends with the supervisor however the supervisor ends
(`PR_SET_PDEATHSIG`), and a starting supervisor ends any registration an earlier one left.

Settings survive both ways. The launcher saves each change at once and whole (a new file renamed
over the old), so ending it never loses one. A build that reads a settings file from a newer one,
after a rollback, runs on its own defaults for what it doesn't know or can't read, and writes
those settings back as they were saved unless they are changed in it: the newer build finds them
again (`storage::AsRead`). Only a deliberate change of format in an update resets a setting.

Settings also go with the takeover. Splendid made Home from a copy opened as an app (the first
setup's Splendid as Home, or Settings › System › Splendid as Home) starts a new launcher as Home,
as root, beside that copy; SAM runs the copy in LG's jail for the app (a G5, webOS 11.2), so what
it saved need not be where Home reads. Before `enable`, the root command runs the package's
helper with `hand-over PID FOLDER`: it reads the copy's `preferences.json` and `ha-auth.json`
through the copy's own view of its folder (`/proc/PID/root`, right with or without a jail; a
link is refused, and only Splendid's settings folders are read) into
`/var/run/splendid/hand-over/` (root's alone). Home takes them as it starts unless it already
has the same file or a newer one; older settings of its own are kept beside as
`*.before-hand-over` (unless they were only an unfinished first setup). `supervisor.log` says
whether the copy's folder is the file Home sees (`settings hand-over from launcher …`),
`launcher.log` what Home did (`Splendid settings hand-over: …`). The copy then ends, so it never
saves over Home's settings; a setup it was running carries on in Home after Splendid as Home.

The staged Home is a lifecycle v1 app registered with SAM, so a relaunch (the Home key, waking)
brings the running launcher back instead of killing and starting it again. SAM accepts a native
app's registration only from the caller id it launched, `com.webos.app.home`, while the
launcher's own bus calls carry its package's id (and SDL-webOS cannot register at all on webOS
11: it first needs `getAppInfo`, which a Homebrew install is not allowed). So the supervisor
registers each Home launcher on its behalf (`luna-send -i -a com.webos.app.home
…/registerNativeApp`) and passes each relaunch on as SIGUSR1, only to that launcher while it beats;
the launcher catches SIGUSR1 from its first line and raises its window. If the registration ends,
SAM keeps Home running; the supervisor registers again. Started as an ordinary app, the launcher
registers itself (`src/lifecycle.rs`). A v2 key would make SAM close an unregistered app with
`SIGKILL`, which leaves no `bye`.

## What the supervisor watches

- **Crash loops.** 3 launcher starts within 60 s, or 5 within 10 min, is a crash loop. Only starts
  after a bad end count: a launcher that SAM, a signal or the user closed leaves its pid in
  `inbox/bye` on the way out, so the next start is not counted; one that crashed, was killed or
  stalled leaves nothing. The answer escalates: a trial build with an LKG available is **rolled back** (the bad version is
  remembered and never confirmed); otherwise the next start is a **safe start** (add-ons off);
  otherwise Home is **released** to LG and a trip is counted. Three trips mean safe mode until you
  resume.
- **Boots without a healthy start.** The boot hook counts every boot it takes over in
  (`boot-attempts`); the supervisor clears the count once it has been up two minutes and Splendid
  beat healthily for 30 s. With Always Ready on, a TV that is off restarts itself every 6 hours:
  LG's `alwaysready` service counts down 21,600 s and reboots it with the reason
  `rebootByARRegular` (read on a C4 on webOS 11.2; a G5 keeps the same rhythm). The TV stays off
  then and Home is never started, so the third such restart in a row used to end in safe mode with
  nothing wrong. So once a boot has lasted two minutes and the TV is off (`tvpower` says `Active
  Standby` with nothing in progress), it is taken out of the count; failed starts before it stay
  in. It counts again when the TV is on and Home is needed: a launcher runs, or Home or nothing is
  in front without one. Once a launcher was seen with the TV on, only a healthy run clears the
  count. So starts that fail on screen still end in safe mode, and so does a TV that keeps
  restarting within two minutes, on or off.
- **Hangs.** A heartbeat older than 8 s, twice in a row, while the launcher is in front: it is
  killed and SAM starts it again (counted as a start). After the TV wakes from suspend, there is a
  10 s grace period, since the clock jumped.
- **A window that stays hidden after a relaunch.** webOS minimizes Home's window when the TV goes
  to standby, and switching it on relaunches Home. On a G5 (webOS 11.2, Always Ready on) that
  relaunch came while the TV was still switching on, the launcher's window stayed minimized and
  the screen stayed black until Home was held. So after each relaunch passed on, while the beat
  says `hidden`, the launcher is asked again (SIGUSR1) once a second from 2 s on, and still hidden
  at 6 s it is killed and Home launched again (counted as a start): a new window always shows.
  Another app in front ends the watch, and so does a launcher too old to say `shown` or `hidden`.
- **A copy opened as an app.** Splendid opened from its tile before it became Home (to run the
  setup, say), or from LG's Home while Home was given back to LG, went on running behind Home
  once Splendid was Home again: two launchers, both holding memory. Once Splendid is Home and
  such a copy is not in front, it is ended (SIGTERM, not counted as a crash). SAM starts the copy
  in LG's jail for the app, so its executable shows under `/var/palm/jail/uk.scoty.splendid/`.
  Opened from its tile while Splendid is Home, the launcher never starts a copy: it hands over to
  Home and quits.
- **Gestures**, read from `/dev/input` (key codes 773 and 172 for Home). The devices are looked
  for every 5 s: a remote that reconnects is read again, and a device that ends is closed rather
  than read in a loop.
  - Hold Home for 1.5 s: LG's Home now; Splendid takes Home back when you open another app.
  - Press Home 5 times within 3 s: LG's Home and safe mode, until you resume.
- **Requests** from the launcher's settings and from `splendidctl`, through
  `/var/run/splendid/inbox/request`: `lg-home`, `stock`, `resume`, `restart`, `rollback`.
  `restart` with Home in front waits until the old launcher is gone before it opens Home: asked
  while it is still closing (4 s on a G5), SAM takes the launch for a relaunch of the process that
  is about to end, and nothing starts. A launcher still there after 8 s is killed (not counted as a
  crash), and Home is opened up to three times, 3 s apart, until a new launcher appears. Another
  app that came to the front, or a TV switched off meanwhile, ends the wait.
- **Status.** `status.json` and `telemetry.json` every 5 s for the launcher's settings, the TV
  status widget and the remote server's agent.

## LG behaviour it answers

Found by [native-tv](https://github.com/ihtisham1211/native-tv)'s research and GlassHouse's:

- **LG's screen saver.** The TV starts it when a nopd timer (`[TIMER]ScreenSaver:<seconds>`, the
  "Start after" setting) runs out; keys and app changes restart it. LG's SDL restarts it for its
  apps, but Splendid runs with SDL's registration off, so LG's screen saver comes on over
  Splendid at the TV's time, as it does over any app. Splendid leaves it so: its own screensaver
  (2 minutes by default, against LG's 3 at the shortest) shows until LG's takes over, which also
  runs the TV's panel care. Earlier builds had root restart the timer while the launcher asked
  (`inbox/hold-saver`); a launcher removes such a file at start.
- **Home preloading.** Low on memory, webOS's preload manager launches Home in the background,
  which brought Home over a playing film and got the player closed. While Splendid holds Home's
  place, the supervisor sends `setPreloadPolicy` with `isEnabled: false` for Home every minute
  (the preload manager forgets it when it restarts and at each switch-on) and gives LG's Home its
  preloading back with the place. A TV that refuses (a C5 on webOS 11.2 did) is logged once and
  asked again every 10 minutes.
- **Ready apps** (Settings › System › Apps › Keep apps ready, `helper/src/warmup.rs`). The
  preload manager also keeps a firmware list of apps loaded, used or not (a C4: Netflix, YouTube,
  Prime Video and the browser), and loads them again minutes after they close. With ready apps on
  (the last 3 used, Home's first favourites filling in), the supervisor switches that list off
  each minute and after a wake, but never for Home, Live TV or the inputs, and closes what LG
  loaded that nobody opened. While Home is in front it loads the ready apps hidden, one at a time
  (SAM's `launch` with `preload`, in LG's own mode), only while used memory stays under the limit
  (80 % by default) with the app's measured size added. Over the limit, ready apps behind the app
  in front close, least wanted first, and nothing loads again until Home is back under the limit.
  An app that comes to the front when loaded hidden is never loaded again. LG's own screens are
  never ready apps, however long they were in front: an app built into the TV (its Apps store,
  Memory Care, Universal Control Settings) only when LG's own list preloads it (the browser), and
  a hidden app never. Off, in safe mode or when Splendid is removed, LG gets its list back.
- **Remote buttons** (Settings › TV › Remote buttons, `helper/src/remote_keys.rs`). Only on
  webOS 11, whose native key filter reads LG's settings at each press; a TV with the older
  JavaScript key filters (`/usr/lib/qt5/qml/KeyFilters`) is left alone and says so. Only the
  buttons the person changed are touched: LG's own value for each is saved first
  (`/var/lib/splendid/remote-keys.json`, 0600), then Splendid's goes in LG's place: settings
  `other.mapping_info` for the app buttons, configd `com.webos.keyaction.tvGuide` and `.inputHub`
  for Guide and Home Hub (keeping LG's list of apps that take the key themselves), settings
  `other.customShortPress` and `customLongPress` for ?. LG writes its app list back at standby and
  switch-on, so the supervisor checks again after a wake (at once, then 3 s, 15 s, 1, 3 and
  10 minutes), every 30 minutes and when a choice changes, at most 12 writes a minute. A value LG
  wrote since becomes the one given back. "As LG has it", and removing Splendid, give LG's values
  back. Nothing is patched, no key is grabbed, Home and Back are never changed, and with nothing
  chosen nothing is read or written.
- **Privacy** (Settings › TV › Privacy, `helper/src/privacy.rs`). For each kind set to "Kept
  off", the supervisor reads LG's settings and writes only what it finds on: settings `livePlus`
  off, `lmt` (Limit Ad Tracking) on, `dbgLogUpload` and `faultLogUpload` false, and the consent
  flags in `eulaStatus`. A consent goes off together with the agreement documents only it needs
  (`eulaInfoNetwork`, mapped by `/var/palm/license/eulaInfoNetwork.json`), in one write, then is
  read back: a document the terms of use, network use or any consent that stays on needs is
  never withdrawn, so nothing else goes off with it. Without LG's map no consent is written.
  LG's screen-recognition service is never asked (asking starts it); "On now" looks for its
  process. Checked a minute and five minutes after each wake, then hourly. Back to "LG's
  setting", or removing Splendid, stops the checks and switches nothing on: LG's menus do that.
- **Ad blocker** (Settings › TV › Privacy, `helper/src/adblock.rs`, off by default).
  `/etc/hosts` is never written. The supervisor writes a table, the TV's own lines followed by
  LG's ad, tracking and screen-recognition names (each for IPv4 and IPv6, with LG's region and
  country prefixes), to `/var/lib/splendid/hosts` and bind-mounts it over `/etc/hosts`. The mount
  is made a slave before (when the mount under it is shared) and after the bind, so it cannot
  spread to other mount namespaces. Once mounted, the table is only rewritten in place. The
  names LG's clock comes from (`*.nextlgsdp.com`, `*.tv.wiselg.com`) are never blocked; the
  Homebrew Channel's update block stays in the table when its switch is on. Running apps' copies
  in `/var/palm/jail/*/etc/hosts` are brought up to date (links and mounted files left alone,
  owner and mode kept) and given back when it goes off. Off, in safe mode, with `splendidctl
  emergency` or when Splendid is removed, only Splendid's mount is taken off (another tool's
  layer stays); a restart drops it anyway. A refused mount is reported on the page and tried
  again after 10 minutes.
- **Unwanted apps** (the setup's check and Settings › TV › Privacy, `helper/src/unwanted.rs`;
  rules and sources in `protocol/src/unwanted.rs` and
  [research/unwanted-apps.md](research/unwanted-apps.md)). Only the store and developer app
  folders are read (`/media/cryptofs/apps/usr/palm`, `/media/developer/apps/usr/palm`), and only
  names and manifests: a service id ending in a proxy SDK's required suffix (`.brd_sdk`,
  `.massivesdk`, `.hg_sdk`), its service's description or author, or a web miner's script. A
  service folder without a manifest (only the data an SDK left after an update dropped it) does
  not count. LG's
  system and partner apps, the Homebrew Channel and Splendid are never looked at or removed. The
  folders' modification times are compared every 5 s (not in the first three minutes after a
  boot), everything every 30 minutes; a package is read again only when its version changes.
  Removal is LG's own (`appInstallService` `remove`, or `dev/remove` for a developer app) after
  `closeByAppId`; a service process still running once the app's folder is gone is sent SIGTERM,
  then SIGKILL a second later. The launcher asks
  for a removal only after a second OK. "Block unwanted apps" (on by default) removes a flagged
  app as it installs and says so with a notice; an app found at the first look, while blocking
  was off or in safe mode is only reported, and one the TV refuses to remove is reported once.
- **Game Optimizer for Moonlight** (Settings › TV › Game, `helper/src/game.rs`, off by
  default). While Moonlight is in front, the supervisor reads the picture mode, and unless it is
  already a game mode, saves it to `/var/lib/splendid/game.json` and sets LG's Game Optimizer
  for the kind of picture (`game`, `hdrGame` or `dolbyHdrGame`), only if LG offers it there, then
  reads it back. LG keeps one picture mode for all apps, so the saved mode goes back once an
  app is in front again (never while an HDMI input or live TV is in front, which have their own),
  and only if the mode is still the one Splendid set. Switching it off, safe mode and removal give
  it back the same way; removed while an input is in front, the apps keep Game Optimizer. A
  refusal is shown on the page and not retried until Moonlight is opened again.
- **Screen time** (Settings › TV › Screen time, `helper/src/screen_time.rs`, off by
  default). Every 30 s and when the app in front changes, today's time is added up from the
  watch-time record from local midnight (the TV's own clock and UTC offset, read again hourly).
  Five minutes before a limit and at it, a notice; a minute later what was chosen: `powerOff`,
  `turnOffScreen` (checked 3 s later, as LG's screen saver can bring it back), LG Home for an
  app, or nothing more. A daily limit or bedtime that switched the TV off is noted in
  `/var/lib/splendid/screen-time.json`; switched on again while it still holds, the TV says so,
  turns the screen off after 10 s and switches off after 5 minutes, leaving time to change the
  limit in Splendid's Settings or on the server page, which ends it. Paused while Record watch
  time is off or the clock is not set. Off, in safe mode (hold Home, press it five times,
  `splendidctl emergency`) or removed, nothing is done and both its files are deleted.
- **Priority.** The launcher runs at nice -10 for steadier frames on a TV whose load average sits
  near 30: it sets that itself as Home (as root); otherwise the supervisor sets it for each new
  launcher's threads.

## Getting back to LG

| Situation                      | Way back                                                                                 |
| ------------------------------ | ---------------------------------------------------------------------------------------- |
| For a moment                   | Hold Home 1.5 s · Settings › System › Splendid as Home › Open LG Home now                |
| For good                       | Settings › System › Splendid as Home › Splendid as Home (Off) · `splendidctl disable`    |
| Splendid starts but misbehaves | Press Home 5 times within 3 s · `splendidctl stock`                                      |
| Splendid does not start        | It rolls back or releases Home by itself; or reboot twice                                |
| Nothing reacts                 | `SPLENDID_SAFE` file on a USB stick, then reboot · `splendidctl emergency`               |
| Even the hook is broken        | HBC failsafe; or telnet/SSH: `rm -f /var/lib/webosbrew/init.d/50-splendid; reboot`       |
| Remove everything              | Uninstall in the Homebrew Channel; `splendidctl uninstall --purge` also deletes settings |

## Files

| Path                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Purpose                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/var/lib/webosbrew/init.d/50-splendid`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | The boot hook (a symlink; no dot in the name, or HBC skips it)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `/var/lib/splendid/`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | `enabled`, `safe-mode`, `boot-attempts`, `restarted` (left by Splendid's Restart, taken by the boot hook), `trips`, `confirmed.json`, `bad-versions`, `lkg.json`, `state.json` (takeover settings), `stage/` (the Home manifest), `agent.json` (remote server, 0600), `bin/` (helper, boot hook, `splendidctl`); for Continue watching `played.json` (when each app was last in front, 0644), `youtube.json` (YouTube videos played on this TV and how far, 0644) and `youtube-screen` (this TV's YouTube screen id, 0600); `watch-time.json` (Record watch time:                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| seconds per app per hour for 35 days, 0600, written every ten minutes, deleted when turned off); `remote-keys.json` (LG's own value for each remote button Splendid changed, 0600); `hosts` (the ad blocker's table, mounted over `/etc/hosts`, 0644); `game.json` (the picture mode Moonlight's Game Optimizer replaced); `screen-time.json` (which daily limit or bedtime switched the TV off, while it holds); `packages-installed` (the players Splendid installed, removed with it); `unwanted.json` (the unwanted apps already reported, the last removals and what each package carried, 0644) |
| `/media/developer/splendid/lkg/`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | The last known good build                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `/var/run/splendid/` (tmpfs, root's, 0755)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | `starts`, `released`, `degraded`, `restarted` (this boot followed Splendid's Restart), `home` (mounted marker), `supervisor.pid`, `status.json`, `telemetry.json`, `packages.json` (player downloads in progress), `settings.json` (settings from the server page, for the launcher), `watch-time.json` (the same record, refreshed every minute, 0600), `remote-keys.json` (how this TV's remote buttons work and which Splendid holds), `privacy.json` (what Splendid keeps off and how the last check went), `adblock.json` (whether the ad blocker is on, how many names, or why it couldn't), `game.json` (whether Moonlight is in Game Optimizer, or why not), `screen-time.json` (today's screen time, what is left and what is due), `unwanted.json` (unwanted apps found, whether they run, removals)                                                                                                                                                                                    |
| `/var/run/splendid/inbox/` (1777)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | What the launcher writes: `beat`, `request`, `bye` (its pid, after a normal end), `relaunch` (its pid: it takes SIGUSR1 as a relaunch), `launcher.log`, `played-off` (Continue watching is off: only its presence is read), `youtube-code` (a YouTube "Link with TV code", digits only), `warmup` (the ready apps asked for), `settings-done` (its answer to `settings.json`), `unwanted` (`{"remove": [app id, …]}` or `{"scan": true}`, at most 32 ids). A file another user left there (Splendid opened as an app runs as the app user, Home as root) is replaced, not written in place: the kernel's `fs.protected_regular` stops even root opening it in the sticky inbox. Root reads it without following symlinks or blocking on FIFOs, believes a file only when root or the launcher's own user wrote it (a beat or `relaunch` only from the user of the pid it names), and acts only on the known request words (`lg-home`, `stock`, `resume`, `restart`, `rollback`, `forget-played`). |
| `/var/lib/webosbrew/splendid-boot.log`, `/var/lib/splendid/supervisor.log`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Logs (rotated at 32 KiB and 256 KiB)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

## Tests

- `helper/src/tests.rs`: the takeover, the crash policy, rollback, gestures, the reaper and the
  remote agent against a fake TV (scripted luna, simulated mounts, processes and uptime).
- `tests/safety-net.test.sh`: the boot hook and `splendidctl` under BusyBox `sh` and `dash`.

On the TV, check: Home and Back after enabling, a cold boot, Restart TV in Splendid's Settings
(back on Splendid's Home), standby wake with the TV's Quick Start+ setting, a deliberately
crashing build rolling back, each way back to LG above, and uninstalling.
