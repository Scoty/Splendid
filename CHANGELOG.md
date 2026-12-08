# splendid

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
