# splendid

## 0.1.0

First Splendid release, built on Luma 2.2.160 (whose history is in its own repository).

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
- Continue watching across apps: Jellyfin, Plex and YouTube titles, and the other streaming
  apps, the app used last first; an optional YouTube sign-in. Jellyfin titles open in Litefin
  when that is the Jellyfin app used last.
- Smart Home: Heating (rooms, targets, Boost, the boiler), Air (purifiers, PM2.5), vacuums,
  washers and dryers and the internet connection; a Home climate widget.
- Splendid's own name and artwork.
- Fixed on a real TV (webOS 11.2): Splendid is registered with webOS's app manager (as Home, by
  the root helper on its behalf), so pressing Home
  brings it back instead of killing and restarting it; restarts after a normal close no longer
  count as crashes (they had put Splendid in safe start); one bus connection is reused instead of
  a new one every 4 seconds; dev builds are told apart by the safety net (`0.1.0+b18`).
- From native-tv's research of LG TVs: LG's screen saver no longer comes on over Splendid before
  Splendid's own screensaver; as Home, Splendid stops webOS from opening Home over a film when
  memory runs low (where the TV allows it); the launcher runs at a higher priority for steadier
  frames; the Home-button escapes keep working after the remote reconnects.
