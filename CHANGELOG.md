# splendid

## 0.4.0

Settings sorted by what they are for, a quieter Splendid while nobody uses the remote, and fixes for
problems found on two TVs.

Tried on a TV (a G5) as test builds: the drawing and idle changes, and a TV's own restart while it is
off no longer counting as a failed start. Not tried on a TV yet: YouTube Shorts after Disconnect,
picking a video as the wallpaper, Restart launcher and the UI resolution choices. They pass
Splendid's tests, and a TV is the last check.

### When you update

- **Settings have moved.** Every setting keeps its value, only its place changed (see below).
- **YouTube Shorts:** if you turned Continue watching off to watch Shorts, you can turn it on again:
  Settings › Media › Continue watching › On Home. Press Disconnect once when YouTube asks.
- **Splendid server:** pull the new image and recreate the container (`docker compose pull` then
  `docker compose up -d`, or redeploy the stack with its images pulled), so its Settings tab lists
  the pages as the TV does. In Home Assistant, some settings then show under their new page's name
  ("Home screen: …" instead of "General: …"); the TV's own controls keep their names.

### Settings

- The first list is Home screen, Wallpaper, Appearance, Media, Inputs, Smart Home, TV and System,
  with what is used most at the top.
  - **Home screen** (was General): clock, greeting, widgets, app names and the remote's battery.
    Widgets open from here.
  - **Media**: Stacks, Continue watching and Playback, which were spread over the first list and
    System.
  - **TV**: Picture and sound, Power, Game, Remote buttons, Ambient light, Screen time, Privacy and
    Screen care. The long TV controls page is gone: its rows are on the page they belong to. LG's
    screen saver is with Splendid's in Appearance › Screensaver, LG's ads and tips are on Privacy,
    Record watch time is on Screen time.
  - **System**: Language, Add-ons, Splendid as Home, Apps (the apps in memory and Keep apps
    ready) and TV status, then under Advanced: Refresh apps & inputs, Service menu, Run setup
    again and Quit app.
  - **Splendid as Home** now holds what the TV opens at power on (it was in System) and Block TV
    updates (it was on TV controls). Open LG Home now works when Splendid runs as an app as well,
    in place of System's Original LG Home row.
  - **Wallpaper** has Play Videos Full Screen; **Appearance** keeps Reduced motion beside
    Navigation sounds.
- Home screen and TV have their own pictures in Settings, and a page shows its section's picture.
- The server page's Settings tab lists its pages under the same sections, in the TV's order.
- The 1440p choice is gone from Settings › Appearance › UI resolution, because the TV drew it exactly
  like 1080p. A TV set to it keeps the same picture and now shows 1080p as its choice. New installs
  start at 1080p. Auto and 4K work as before.
- The first row of the UI resolution list now says Auto. Before, it repeated the current choice unless
  Auto was chosen.

### Home and apps

- YouTube Shorts play after you press Disconnect in YouTube's "Disconnect device" message. Splendid
  follows YouTube for Continue watching as a linked phone would, and linked again right away. It now
  stays away until the next time you open YouTube; videos played until then are not added to the row.
- Continue watching shows only while its app is selected on Home (or you are in the row itself).
  Moving up to the top bar or the widgets takes it away; back on the app it returns. Its title no
  longer names the app ("· YouTube"): the app is the one selected right above it.
- The Apps page sorts apps into Streaming, Music and Gaming instead of leaving most under
  Utilities. Game streaming, cloud gaming and game launchers (GeForce NOW, Xbox, Boosteroid,
  Moonlight, LG Gaming Portal) and games named "… Games", "… Puzzle" and the like are under Gaming;
  Litefin, Stremio, IPTV players and apps named "… TV", "… Video", "… Play" are under Streaming;
  radio, karaoke and music apps (TIDAL, "YouTube Music") are under Music. An app the TV hands the
  game controller to is a game, and an app whose name says nothing is placed by its maker's name,
  then its description.

### Wallpaper

- Picking a video in Settings › Wallpaper › Videos makes it the wallpaper when Home shows a photo,
  as picking a photo always did, and Play Next Clip starts the videos too. Before, both only changed
  the list of clips that play, and Home kept its photo until Type was set to Video. The page says
  what OK does: with a photo on Home it plays the clip, and once videos play it adds or removes
  clips from the rotation (hold OK plays one now). If video wallpapers are switched off under
  Add-ons, or paused by a safe start, Splendid says so instead of keeping the photo without a word.

### The safety net

- Splendid is no longer paused when the TV stays off for half a day. A TV that is off restarts itself
  every few hours, and the safety net took three such restarts in a row for failed starts and went
  back to LG's Home. Starts that fail while the TV is on still count.
- Splendid comes back after "Restart launcher" on the server's page (or `splendidctl restart`) when
  the old copy takes a few seconds to close. Home was opened too early then, and the TV was left with
  an empty screen.

### Speed and idle use

- The weather sky on Home (and on the weather page) moves for a minute after the last key, then
  rests until the next one and carries on from where it stopped. A Home left on screen no longer
  redraws the whole picture 30 times a second for it: on a G5 that was about a tenth of a core all
  day.
- When LG's own screen saver (or the screen switched off) comes over Splendid, Splendid stops
  drawing under it: its own screen saver ends, the video wallpaper and the Settings pictures stop,
  and Home is back as it was when LG's saver goes. On a G5, Splendid under LG's saver went from
  about 8 % of one core to about 1 %.
- Home asks the TV which inputs carry a picture every 4 seconds only while it is in use. After a
  minute without a key it asks every 30 seconds, and not at all under LG's or Splendid's screen
  saver or when no HDMI input is set to Auto.
- The safety net looks for Splendid's launchers once a second by what each process runs, instead of
  reading every process's command line up to five times a second. On a TV with a few hundred
  processes that was most of the helper's 1-2 % of a core.
- Home Assistant changes reach the screen only while something shows them (its tab, Settings, an
  open camera or entity, Home with a Smart Home widget), and then at most once a second. A busy
  house (power meters, sensors) no longer redraws the screen several times a second behind Apps or
  another app. Home looks up which cameras to take snapshots of once a second while something shows
  them, and not at all while hidden.
- Letters, icons and app logos are drawn with outlines only as detailed as the size they appear at,
  and Home's picture and the shade over it are drawn in one go. They look the same: at most single
  pixels along some edges change by a shade. On a G5, a frame of Home with the weather takes about
  11.6 ms instead of 12.2 ms.

## 0.3.0

Fixes for the problems found using Splendid on two TVs. None of them has been tried on a TV yet:
they pass Splendid's tests, and a TV is the last check.

### When you update

- **Splendid server:** pull the new image and recreate the container (`docker compose pull` then
  `docker compose up -d`, or redeploy the stack with its images pulled). Until then the old
  server keeps holding a CPU core.
- **Picture mode** is gone from Settings › System › TV controls (see below). Home's TV settings
  button opens LG's own picture settings.
- **Litefin in Continue watching:** Litefin's titles come from your Jellyfin server, so each TV
  needs Splendid's own Jellyfin sign-in once: Settings › System › Continue watching › Your
  Jellyfin server.

### Home

- Coming back to Home from an app (Back from YouTube, say) no longer shows Splendid's screensaver:
  its idle time no longer runs out behind the app, and Home comes back as it was left.
- Continue watching shows a YouTube video played on the TV as soon as Splendid has noted where
  it stopped, not only the next time you come back to Home. Home used to read that note before it
  was written, so the first video played on a new TV did not show.
- An HDMI input keeps the name (and icon) its device last gave while that device is off or
  asleep: an A1 set-top box no longer turns into "HDMI 4" until it is switched on. LG's own
  label for a port names it too when HDMI-CEC says nothing; a name you give it still comes first.
- Splendid opened as an app and then made Home (as the setup does), or opened from LG's Home
  while Home was given back to LG, no longer keeps a second copy running behind Home: the copy
  ends once Home is in front.

### Setup and Home Assistant

- Choosing Splendid as Home in the setup no longer starts the setup again from the language: every
  answer is kept, and the setup carries on in Home after that step. A setup left unfinished opens
  again where it was.
- The setup's privacy step (unwanted apps, what LG collects, LG's ad servers) now comes after
  Splendid as Home, so a first setup asks it once Splendid is Home and the root helper runs.
- Splendid made Home from Splendid opened as an app hands its settings over to Home, even where
  the TV keeps the app's files apart (LG's jail); Home's own older settings are kept beside them.
- The Home Assistant setup step and the Smart Home Connect page show "Searching for Home
  Assistant…" with a spinner while they look, and say so when nothing was found, pointing to
  the address field. The search starts as the setup opens, asks often for its first seconds and
  also tries homeassistant.local:8123 directly, so a server is usually listed within seconds. It
  runs only while one of these pages needs it.
- A server announced under a name the TV can't look up (such as a NAS's .local name) is listed
  by its IP address instead, so the TV can finish the sign-in.
- The phone sign-in QR code keeps answering for as long as it shows (now 10 minutes), keeps its
  port when you select New QR code, and a phone back from an earlier QR code is told to scan the
  new one.
- A failed sign-in says why on the TV and the phone (Home Assistant's own reason, the TV can't
  find or reach the server, or the code was from an earlier QR code), and launcher.log records
  it without codes or tokens.

### Wallpaper

- Settings › Wallpaper has a Photo row again: it lists the nine photos, shows the focused one in
  the preview, and OK makes it the wallpaper (from a video too). Before, Type › Photo always went
  back to Yosemite.
- A video wallpaper no longer turns black when its clip stops: the clip's picture stays until the
  video really plays (frames keep coming, not one), and comes back at once when the frames stop,
  the TV's decoder fails or takes the video back, or the stream ends early. A failed clip is
  tried again after 12 s, then a minute; after a third failure its picture stays until the clip
  changes or Splendid comes back to the front. Each clip's failure is said once in the launcher
  log.
- As Home, the video wallpaper opens the TV's decoder for the app on screen (LG Home's id, which
  Splendid uses as Home) rather than for Splendid's own id, and tries the other id when the video
  fails. Which one webOS 11 needs is in the launcher log.

### Settings and the TV

- Settings › System › TV controls no longer offers a picture mode: it stepped through a fixed list
  of LG's mode ids that missed the modes your TV has for the picture on screen (HDR and Dolby
  Vision have their own) and the ones you saved. Home's TV settings button opens LG's own picture
  settings, which know them. The server page and Home Assistant read out the mode in use by name
  (a sensor in Home Assistant; the old picture mode list goes away).
- The text caret blinks while you type (postcode, greeting name, input names, Home Assistant
  address, YouTube's TV code, Apps and Library search), and the fields without one get it. It is
  a thin bar in your accent colour, taller than the letters, so it never looks like a typed "I";
  with Reduced motion it stays on. Nothing redraws for it once you are done typing.
- Settings no longer freezes for a moment while a wallpaper picture is still being prepared: the
  screen waits a tenth of a second for it at most, then goes on and shows the picture as soon as
  it is ready. The frosted glass and the clip pictures in the Wallpaper and Stacks previews are
  prepared in the background too, never while the screen waits. Anything that still holds the
  screen for a quarter of a second or more is noted in the launcher log, with the page it was on.
- Restart TV (Settings › System › TV controls, and the remote page's Reboot) comes back on
  Splendid's Home, whatever the TV opens first after a restart, and a restart no longer counts as
  a failed start (two in a row could put Splendid in safe mode with LG Home). If taking over Home
  fails while the TV is still starting up, Splendid tries again 30 seconds, then 1, 2 and 4
  minutes later instead of leaving LG Home for the whole day; holding Home, safe mode and the
  other ways back to LG Home stop those tries. The supervisor log now says what was in front at
  boot. The update notice LG may show after a restart is LG's own.

### Splendid server

- Splendid server no longer holds a CPU core on a NAS: it announces itself only on the IPv4
  network TVs look on, not on Docker's bridges or IPv6, and no longer probes its own name, which
  with several addresses on one port could rename it in an endless loop.

## 0.2.0

- Switching the TV on no longer leaves a black screen where Home should be. webOS hides Home's
  window at standby, and a TV still switching on (a G5 with Always Ready) dropped Splendid's
  request to show it again. The safety net now asks again each second while the window stays
  hidden, and starts Splendid again if it has not shown 6 seconds after the TV asked for Home.

## 0.1.0

First Splendid release, built on Luma 2.2.160 (whose history is in its own repository).

### Home, the safety net and the players

- The safety net: Home takeover on rooted webOS 10/25 and 11/26 with crash-loop detection,
  automatic rollback to the last known good build, safe start, safe mode, Home-button gestures,
  a USB escape, a pure-shell emergency restore and an uninstall reaper.
- Add-ons: video wallpapers, Home Assistant, Jellyfin, Plex, weather, TV status, crypto and HDMI
  preview can each be switched off. Moonlight and games left the launcher.
- TV status widget: CPU, memory, temperature, OLED panel hours, uptime and storage wear.
- TV controls from GlassHouse: picture, sound, power, OLED care, LG ads and firmware updates.
- Home and apps from GlassHouse: Back on Home lists the apps in memory to close them; apps can
  be removed from their menu; inputs take their HDMI-CEC device names; the remote's battery after
  the date; pixel shift on Home; a playing video wallpaper hands over to LG's screen saver at its
  time; an optional idle power-off.
- Remote debugging server in Docker with a web page for every TV.
- Settings › System › Playback; Skip Intro and Skip Credits the Litefin way; MDBList ratings on
  title pages.
- Splendid Player, the native Jellyfin player (GPL, based on JellyRust), following the accent.
- One package to install: Splendid Player and the web player download from the GitHub release
  when wanted (Settings › System › Add-ons › Players, or the first time a title needs one),
  checked against the sizes and SHA-256 sums Splendid ships with.
- Continue watching across apps: Jellyfin, Plex and YouTube titles and the other streaming apps
  (see Home below); an optional YouTube sign-in. Jellyfin titles open in Litefin when that is the
  Jellyfin app used last.
- Smart Home: Heating (rooms, targets, Boost, the boiler), Air (purifiers, PM2.5), vacuums,
  washers and dryers and the internet connection; a Home climate widget.
- Splendid's own name and artwork.
- Fixed on a real TV (webOS 11.2): Splendid is registered with webOS's app manager (as Home, by
  the root helper on its behalf), so pressing Home
  brings it back instead of killing and restarting it; restarts after a normal close no longer
  count as crashes (they had put Splendid in safe start); one bus connection is reused instead of
  a new one every 4 seconds; dev builds are told apart by the safety net (`0.1.0+b18`).
- From native-tv's research of LG TVs: as Home, Splendid stops webOS from opening Home over a
  film when memory runs low (where the TV allows it); the launcher runs at a higher priority for
  steadier frames; the Home-button escapes keep working after the remote reconnects.

### First-run setup

- A short setup on first start: language, navigation sounds (moving onto On plays a sample
  click), greeting (Classic or Rude, and your name), 12- or 24-hour clock, weather place and
  unit, Home Assistant, privacy, your favorite apps (more than six scroll on Home) and, last,
  Splendid as Home where the takeover is supported. Each step previews its setting as Home will
  show it. Run it again from Settings › General › Run setup again.
- The setup's Privacy step lists the unwanted apps found (they take focus) and Block unwanted
  apps, then keeps off what LG collects and blocks LG's ad servers, as Settings › System ›
  Privacy does. Splendid as Home starts on the current choice; giving Home back to LG needs a
  second OK.
- A new install shows a 24-hour clock with seconds, and Home's six favorites are Netflix,
  YouTube, Apple TV, Max, Prime Video and SkyShowtime where installed, then other apps (never
  Disney+ or Live TV).
- Home Assistant in the setup: choose a server found on the network or enter its address, then
  scan the QR code with your phone and sign in (or use an access token). Continue skips it, and
  it is left out while the Home Assistant add-on is off.

### Home

- Continue watching follows the Favorites app in focus: up to three of that app's unfinished
  titles, in the app's own order (watched last first), with the app's name beside the row's
  title. Apps that do not say what is unfinished (Netflix, GeForce NOW…) get no row. Down from a
  tile lands on the title watched last and Up goes back to that app.
- Litefin's unfinished titles: Splendid signs in to your Jellyfin server once (Settings › System
  › Continue watching › Your Jellyfin server shows a Quick Connect code to approve on your
  phone). This adds no Jellyfin rows to Home; the cards open in Litefin, at the episode or film
  itself where the Litefin version accepts it.
- YouTube on Continue watching works on LG TVs that refuse a DIAL request without an Origin
  header (a C4 on webOS 11.2), and a YouTube card opens that video again.
- Inputs read HDMI 1, HDMI 2, … from left to right, each named after the device the TV detects
  over HDMI-CEC, else the TV's own label, until you rename it. Set-top and TV boxes have their own
  icon. In Auto, an input stays on Home while its device answers over HDMI-CEC, even asleep.
- The header circle that opens LG's settings is called "TV settings".

### Screensavers

- Screensavers drawn by Splendid: Clock, Starfield (the default), Bokeh, Tesseract, Filament and
  Rain, or a different one each time, after the chosen minutes without the remote on Home. They
  never stand still and turn their colours round the wheel every five minutes, to spare the OLED
  panel.
- Settings › Appearance › Screensaver: when it starts (2 minutes by default, before LG's own at 3
  minutes at its shortest), the style with a live preview, its brightness and a preview on the
  whole screen; also on the server page. Splendid never holds LG's own screen saver back: LG's
  takes over at the TV's own time, and Start after warns when LG's would come first.

### TV controls, privacy and screen time

- Keep apps ready (Settings › System › TV controls): your last 3 apps wait in the background and
  open at once, in place of LG's own list (Netflix, YouTube, Prime Video and the browser, used or
  not). Until you have used three, your first favourites fill in. They load only while the TV's
  memory use stays under 80 % (or 70 or 90 %) and close as soon as the app you are using needs
  the memory. LG's own screens are never kept ready; Apps in memory marks the apps kept ready.
- Settings › System › Remote buttons: the Magic Remote's app buttons (Netflix, Prime Video,
  Disney+, LG Channels, Rakuten TV, Movies), Guide, Home Hub and ? (pressed or held) can open
  Splendid, the input list, Live TV, an HDMI input, any app on the TV, or nothing. LG's own
  choices come back with "As LG has it" or when Splendid is removed. Needs root and webOS 11.
- Settings › System › Privacy: keep viewing information (Live Plus and screen content
  recognition), ad tracking, usage reports and LG's log uploads off, checked again after each
  switch-on and hourly, as LG turns some on again by itself. Block LG's ad servers (off by
  default) blocks LG's ad, tracking and screen-recognition servers through a copy of the hosts
  file mounted over the TV's, which is never written. LG's ads and promotions include Live
  Promotion, and Smart Tips can be switched off. Needs root.
- Unwanted apps: Splendid looks for store apps that carry an SDK which sells the TV's internet
  connection (Bright Data, Massive, Honeygain) or mines crypto. The setup and Settings › System ›
  Privacy › Found on this TV list them, say whether they run and how much memory they hold, and
  remove one (or all) after a second OK, through LG's own installer. Block unwanted apps (on by
  default) removes such an app as soon as it installs, with a notice. LG's system apps, the
  Homebrew Channel and Splendid are never looked at or removed. Needs root.
- Settings › System › Screen time: a daily limit, a bedtime and limits for up to three apps or
  inputs, with a warning 5 minutes before. At a limit the TV switches off, turns the screen off,
  goes Home (for an app) or only warns. Counted from Record watch time (Settings › System › TV
  controls, off by default: time per app and input, kept 35 days on the TV, deleted when turned
  off). Safe mode stops it. Needs root.
- Settings › System › Ambient light: PicCap and Philips Hue Sync on or off, Hue Sync's mode,
  intensity, brightness, background lights and start with the TV, and whether its bridge is
  connected. Needs root.
- Settings › System › Game › Game Optimizer for Moonlight (off by default): LG's Game Optimizer
  while Moonlight streams, your picture mode back after. Needs root.
- Settings › System › TV controls › Service menu: opens LG's In Start and EZ Adjust, and switches
  LG's lock that cuts the menu down. Allow opening must be on (off by default), and each open asks
  once more. Needs root.
- Settings › System › TV status shows the TV's own numbers, live.

### Splendid server

- Pair a TV from the TV: Settings › System › Splendid as Home › Splendid server finds the server
  on the network and shows a six-digit code; the server's page shows the same code to Approve or
  Deny. The page also lists the LG TVs on the network.
- A Settings tab for each TV: every setting of Splendid's own Settings and the TV controls, page by
  page as on the TV and from the same list. A change shows on the TV at once.
- A Metrics tab for each TV, like GlassHouse's: per-core CPU, temperature, memory, network and
  Wi-Fi, storage and flash health, each HDMI input's signal, the Magic Remote, what is on screen,
  system info, watch time, and 5 minute, 1 hour and 24 hour charts, with Volume and a Remote at
  the top.
- Game: what the HDMI input on screen sends (frame rate, VRR, ALLM, HDR, Game Optimizer) and LG's
  Game Optimizer settings for it, changed while you play.
- Home Assistant over MQTT, like GlassHouse's bridge: set `SPLENDID_MQTT_HOST` and each TV appears
  by MQTT discovery with its settings, what is on screen, its apps to open, the remote's keys and
  battery, its health and whether it is connected. LG's service menu is never offered. TLS to the
  broker with `SPLENDID_MQTT_TLS` or `SPLENDID_MQTT_CA_FILE`.

### Updates and the safety net

- Updates leave nothing of the old build running and need no reboot: the old launcher ends once
  another app is in front, so the next Home press opens the new build, and once the new build has
  run healthy the safety net restarts on its new helper (not when the helper is the same).
- Going back to an older build keeps the settings it doesn't have, so the newer build finds them
  again.
- Splendid as Home and Splendid opened as an app keep one set of settings, and an unreadable
  settings file keeps every setting that can be read.
- Test builds of one version are told apart by their commit, so each one's helper takes over.

### Speed and look

- Splendid starts faster: the shaders the TV compiled are kept for the next start, the wallpaper
  decodes once, in the background while the window opens, and the font metrics load alongside. The
  sound device is open only while UI sounds are on and Home is in front.
- The Splendid, Splendid Player and Splendid Aerials icons, Splendid Player's splash and the
  server's page use the Citrus accent; Splendid Player opened on its own does too. Homebrew
  Channel lists Splendid Player with its own icon.
- Fixes from a whole-project bug and security review, among them Stacks Move up/down on rows
  still loading, Home Assistant time limits and live updates, the clock after a summer-time
  change and the crash ladder judging the installed build.
