# Unwanted apps: proxy and mining SDKs in webOS TV apps

Researched 2026-12-07 from vendor documentation, LG's developer guides and published teardowns
(sources at the end). What Splendid does with it: `protocol/src/unwanted.rs` (the rules) and
`helper/src/unwanted.rs` (the scan, removal and blocking); [SAFETY-NET.md](../SAFETY-NET.md)
describes what it changes on the TV.

How each fact rests:

- **[P]** primary: vendor documentation or code, or a write-up that shows file listings or traffic.
- **[TV]** seen on an LG C4 (webOS 11.2) in December 2026.
- **[S]** secondary: press or a summary that names the marker without showing files.
- **[I]** inferred from the sources; to be confirmed on a TV.

## Summary

- Three proxy SDKs document LG webOS builds, and each requires a fixed suffix on the background
  service's id: Bright SDK `.brd_sdk`, Massive `.massivesdk`, Honeygain `.hg_sdk` [P]. They are
  the three Spur found when it scanned 6,038 LG and Samsung TV apps in June 2026, with a proxy
  SDK in 42.5% of the LG apps [S].
- On webOS the proxy runs as a JS service inside the app's package, and LG requires a service's
  id to begin with its app's id [P]. So the service ids in `packageinfo.json` and the folder
  names under `usr/palm/services/` are the dependable markers: plain text, readable without the
  app's code.
- A store app's HTML and JS are encrypted on disk (INKA "NCG" in the Škufca teardown); its
  service files and JSON manifests are not [P]. On the C4 every store app's `index.html` and JS
  begins `NCGFILE_HEADER`, while `appinfo.json`, `packageinfo.json` and the service folders are
  plain (Bright's `index.js` plain but obfuscated) [TV]. Splendid therefore matches names and
  manifests only, never strings inside app code.
- LG's webOS TV Privacy Guideline bans "proxy, residential proxy, web crawling, web scraping,
  web indexing, traffic routing, data collection, or similar services", and "This policy applies
  to all apps on the webOS platform, including apps already published" [P]. The last offending
  app was reported suspended from the store on 2026-09-15 [S]. Nothing says LG removes copies
  already installed, and two such apps were still running on a C4 in December 2026, each with a
  service of about 150 to 200 MB that had run for hours with the app closed [TV].
- No mining code has been reported in an LG or Samsung store app; mining on TVs is known only on
  Android TV boxes and Fire TV (ADB.Miner 2018, Outlaw 2020) [P][S]. Web-miner script names are
  matched as a precaution, since webOS apps are web apps.
- Nobody publishes a list of affected app ids, so detection is by signature, not by id.

## Markers Splendid matches

Strong markers flag an app alone. "Client" files only count when the package also has a
background service: on webOS the SDK's engine is the service, so a client file alone is a
remnant that cannot run (developers who removed the SDK for LG's ban may have left it).

| SDK                                         | Marker                                                                                                                                                                                               | Kind                             | Source                                      |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------------------------- |
| Bright SDK (Bright Data, once Luminati)     | service id `<app id>.brd_sdk` ("Keep the `.brd_sdk` postfix"; its integration tool renames the service with `/.+(\.brd_sdk)$/`)                                                                      | strong                           | [P] Bright guide and tool; [P] Škufca; [TV] |
| Bright SDK                                  | service `package.json` description `Bright SDK`, author `brightdata`                                                                                                                                 | strong                           | [P] GlassHouse issue 960; [P] Škufca        |
| Bright SDK                                  | app files `brd_api.js`, `brd_api_v<version>.js`, `brd_api.helper.js`, `brd_api.helper.min.js`, `brd_iframe.js`                                                                                       | client                           | [P] Bright guide, tool and sample app       |
| Massive (joinmassive.com)                   | service id `<app id>.massivesdk` ("must end with `.massivesdk`")                                                                                                                                     | strong                           | [P] Massive webOS doc                       |
| Massive                                     | `MassiveService.js` in a service folder; description `Massive SDK Web Service` (its Tizen service's, matched in case the webOS build reuses it)                                                      | strong                           | [P] Massive webOS and Tizen docs            |
| Massive                                     | app file `MassiveClient.js`                                                                                                                                                                          | client                           | [P] Massive webOS doc                       |
| Honeygain SDK (Oxylabs)                     | service id `<app id>.hg_sdk`; `services.json` description `Honeygain SDK`                                                                                                                            | strong                           | [P] Honeygain webOS guide                   |
| Honeygain SDK                               | app file `hgsdk.js`                                                                                                                                                                                  | client                           | [P] Honeygain webOS guide                   |
| Web crypto miners (Coinhive and successors) | `coinhive.min.js`, `authedminer.js`, `deepMiner.js`, `deepMiner.min.js`, `cryptonight.wasm`, `cryptonight-worker.*.js`, `webxmr.js`, `xmr.min.js`, `xmr-monero.js`, `xminer.js`, anywhere in the app | strong (a miner runs in the app) | [P] NoCoin filter list                      |

A suffix counts only as the last label of a service id whose rest is the owning app's id (or
begins with it), and only for a service folder with a `services.json` or `package.json`. An app
that dropped the SDK in an update keeps the old folder with nothing but the data the SDK wrote
(`data/` with `consent`, `uuid`, `oldcid` and logs up to several MB), and its `packageinfo.json`
no longer lists it: that is not a service, and the app is not flagged [TV].

A running service is found from `/proc`. On webOS 11.2 `ls-hubd` starts a JS service from
`/usr/bin/node` (or a copy inside its jail, `/var/palm/jail/<service id>/usr/bin/node`, under
the service's own uid) and its command line is rewritten to the service id alone, followed by
NULs; `comm` is cut to 15 characters [TV]. Splendid matches an argument equal to the id, or a
path ending in it or containing `/<id>/`.

### Never matched

- Generic names: `index.js`, `service.js`, `background.js`, `sdk.js`, `webOSTV.js`, `miner.js`,
  `hash.wasm`; generic service names (`WebUIService`, `BackgroundService`, `*.Service`).
- Words in an id, title or vendor ("massive", "bright", "brd", "honey", "sdk").
- A publisher's name (PlayWorks, CloudTV and others publish apps without the SDK).
- Memory use, uptime, or having a background service at all.
- Network hosts (`*.bright-sdk.com`, `*.brdtnet.com`, `*.l-cdn.com`, `packetsdk.*` and others):
  useful for a DNS block, but the service bundle is obfuscated, so as strings in files they say
  little. Splendid does not block them; it removes the app.

### Never looked at

- LG's system and preinstalled partner apps: `/usr/palm/applications`, `/usr/palm/services`,
  `/mnt/otycabi/`, `/mnt/otncabi/`. Only the store root (`/media/cryptofs/apps/usr/palm/`) and
  the developer root (`/media/developer/apps/usr/palm/`) are read.
- Ids starting `com.webos.`, `com.lge.`, `com.palm.`, `com.lgsmartplatform.`, the Homebrew
  Channel (`org.webosbrew.`) and Splendid's own apps, whatever they contain.

## What each webOS integration adds to a package

- **Bright SDK** [P]: a service folder `<app id>.brd_sdk` with `index.js` (one obfuscated bundle
  of about 2.5 MB), `package.json` and `services.json`; in the app folder `brd_api.js` (often
  `brd_api_v<version>.js`) and optionally the helper. In iframe mode `brd_api.js` stays on the
  developer's server, so an app can carry the service without any `brd_api` file. The app is
  known to Bright as `webos_<app id>`; config comes from `clientsdk.bright-sdk.com` about every
  15 minutes. Consent is a full-screen dialog, off by default; Bright calls the feature "Web
  Indexing". It keeps running with the app closed ([TV]: hours of uptime with another app in
  front), although LG's JS service guide says services end after 5 idle seconds and "should not
  run for very long periods".
- **Massive** [P]: service `<app id>.massivesdk` with `MassiveService.js`; `MassiveClient.js` in
  the app. Its doc says the service "will continue to operate even when the main application is
  closed".
- **Honeygain** [P]: service `<app id>.hg_sdk` described `Honeygain SDK`, main file
  `service.js`; `hgsdk.js` in the app.

## Known affected webOS apps

| App id                             | Title                      | Service                                    | Source                   |
| ---------------------------------- | -------------------------- | ------------------------------------------ | ------------------------ |
| `com.mediahunterstudios.stickjump` | Stick Jump                 | `com.mediahunterstudios.stickjump.brd_sdk` | [TV]                     |
| `portal`                           | Free Games by PlayWorks    | `portal.brd_sdk`                           | [TV]                     |
| `com.brightdata.relicfisher`       | Relic Fisher (Bright Data) | `com.brightdata.relicfisher.brd_sdk`       | [P] Škufca               |
| `com.nointernet.app`               | No Internet (GameLabTV)    | `com.nointernet.app.brd_sdk`               | [P] GlassHouse issue 960 |

Also on the same C4 [TV], none running at the time:

| App id                         | Title             | Service and SDK version                                                                                                                      |
| ------------------------------ | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `com.desoline.neonspin`        | Neon Spin 1.0.4   | `com.desoline.neonspin.brd_sdk` 1.597.806, with `qr_brd.png`, `brd_api.helper.min.js`, `brd_api.mock.js`, `brd_api_v1.597.806.js` in the app |
| `com.playworks.app.cointown`   | Coin Town 1.0.0   | `com.playworks.app.cointown.brd_sdk` 1.463.135                                                                                               |
| `com.playworks.app.doodlejump` | Doodle Jump 2.0.7 | `com.playworks.app.doodlejump.brd_sdk` 1.549.762                                                                                             |

The two PlayWorks apps also name the SDK in `appinfo.json` (`"brightdataServiceVersion"`); not
matched, as their service already says it. Gold Tower Defence (`com.busidol.tower.lgwebos`
2.6.0) and Arrow Tap Puzzle (`com.inlogic.arrowtappuzzle` 1.0.2) carried the SDK once and keep
only its data folder (see above): not flagged. LG Gaming Portal (`com.twin.app.gamingportal`)
has no SDK. No `.massivesdk` or `.hg_sdk` service was found.

## Removing and blocking

- Removal goes through LG's install service, `luna://com.webos.appInstallService/remove` with
  `{"id": "<app id>", "subscribe": true}` (`dev/remove` for developer-mode apps) [P: webOS OSE
  reference]. On webOS 11.2 both are in LG's permission files (`remove` in the
  `appinstalld.internal` group, `dev/remove` in `ares.webos.cli`), and `remove` run as root took
  two `.brd_sdk` apps off a C4 together with their service folders [TV]. Deleting folders by hand would leave the package record, the service's bus
  registration and the app list entry behind [I]. A service already running may outlive its
  files, so Splendid ends any process still naming the service afterwards [I].
- webOS has no interface that lets another app veto an install [I: none found]. "Block unwanted
  apps" therefore notices an install by the app folders' modification times and removes a
  flagged app at once. Bright's switch can be turned on from the publisher's server without an
  app update ([P] Mnemonic, on Tizen), but the service still has to be in the package, so the
  package check still catches it.
- Bright's service answers `get_status` and `update_consent`, but `update_consent`'s parameters
  are not published, so opting out instead of removing is not attempted.

## Not found

- On-disk webOS markers for Appsalt, Infatica and the IPIDEA family (PacketSDK, Castar, Hex,
  Earn), which claim webOS support. PacketSDK's "lg-webos" page could not be read.
- A list of affected app ids beyond the four above, and whether LG disables installed copies of
  suspended apps.

## Sources

Vendor documentation and code:

- Bright SDK WebOS integration guide: https://help.bright-sdk.com/hc/en-us/articles/16676745880465-WebOS-SDK-Integration-Guide
- Bright SDK integration tool: https://github.com/BrightSDK/bright-sdk-integration
- Bright SDK webOS sample app: https://github.com/BrightSDK/bright-sdk-integration-example-webos
- Massive webOS doc: https://docs.joinmassive.com/monetization-sdk/webos.md
- Massive Tizen doc: https://docs.joinmassive.com/monetization-sdk/tizen.md
- Honeygain webOS guide: https://developers.honeygain.com/docs/integration-guides/webos

LG and webOS:

- webOS TV Privacy Guideline: https://webostv.developer.lge.com/develop/guides/privacy-guideline
- JS Service Usage: https://webostv.developer.lge.com/develop/guides/js-service-usage
- webOS OSE appInstallService reference: https://webosose.org/docs/reference/ls2-api/com-webos-appinstallservice

Research with file listings or captures:

- Blaž Škufca, "Your Smart TV Is Someone Else's Exit Node: Tearing Down the Bright Data webOS SDK": https://blazskufca.com/projects/webos-brightdata/
- GlassHouse issue 960, Bright SDK in "No Internet" on a rooted G1: https://github.com/rorygallagher2024/glasshouse/issues/960
- Spur, "Nearly Half of LG Smart TV Apps Contain Residential Proxy SDKs": https://spur.us/blog/smart-tv-apps-residential-proxy-sdks
- Mnemonic, "Samsung's recommendation: rent out your TV's internet connection": https://www.mnemonic.io/resources/blog/samsungs-recommendation-rent-out-your-tvs-internet-connection/
- Include Security, "The Smart TV in Your LivingRoom Is a Node in the AIScraping Economy": https://blog.includesecurity.com/2026/06/the-smart-tv-in-your-livingroom-is-a-node-in-the-aiscraping-economy/
- Google Threat Intelligence on the IPIDEA SDKs: https://cloud.google.com/blog/topics/threat-intelligence/disrupting-largest-residential-proxy-network
- Netlab 360, "ADB.Miner: More Information": https://blog.netlab.360.com/adb-miner-more-information-en/
- NoCoin filter list (MIT), the miner script names: https://github.com/hoshsadiq/adblock-nocoin-list

Press:

- KrebsOnSecurity, "LG to Ban Residential Proxies from Smart TV Apps": https://krebsonsecurity.com/2026/07/lg-to-ban-residential-proxies-from-smart-tv-apps/
- HDTVTest on Samsung's and LG's clamp-down: https://www.hdtvtest.co.uk/news/samsung-and-lg-promise-to-clamp-down-on-apps-that-turn-smart-t-vs-into-botnets
