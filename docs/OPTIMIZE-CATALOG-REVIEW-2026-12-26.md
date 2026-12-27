# Optimize catalog review — 2026-12-26

Ten previously unreviewed exact package IDs assessed: **accepted 5 (optional Caution), held 5**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-reviewed-optimize-catalog`) started at
`5400e519f7ff54f89f97d9894346238db8aaad6b`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 22 GiB on `/System/Volumes/Data`;
no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all ten dispositions,
including the reviewer's precision refinements: anchoring `com.yupptv.scope.tvapp`
sibling boundaries on verified `com.yupptv.androidtv`, `com.yupptv.firetv` and
`com.yupptv.scope` (noting ISP-bundled/partner subscriptions and standalone partner
apps remain separate), preserving MDM/add-on/Accessibility boundaries for
`com.teamviewer.quicksupport.market` (distinct from `com.teamviewer.quicksupport.addon.*`
and `com.teamviewer.host.market`), recording distinct UK ITV launcher siblings
`com.itv.youviewandroidlauncher` and `com.sony.dtv.itvlauncher` alongside Freeview
Play packages for `air.ITVMobilePlayer`, keeping `com.vimeo.android.videoapp`
Disable-only (`play_store: false`, `defunct` unset) due to Vimeo's June 27, 2023
Android TV app discontinuation, recording all 3 unindexed exact-ID mentions of
`com.tcl.ttvs` (including `examples/tcl-55q7d-pro-google-tv/tv.json:5`), and
clarifying companion `tv.samba.ssm` / Samba TV ACR prevalence beside `tv.samba.ssm.ui`.

## Accepted optional Caution entries (5)

Per the active scheduled batch rules, all five exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). Four have
verified live Android TV Play Store listings (`play_store: true`), allowing the
UI's existing explicit Uninstall option alongside Disable (Disable suggestions,
not Disable-only controls); `com.vimeo.android.videoapp` sets `play_store: false`
(Disable-only, `defunct` unset) because Vimeo discontinued standard Android TV
app distribution on June 27, 2023. No Safe verdict, default action,
source-profile matching or model/firmware/hardware certification is added.

- **`air.ITVMobilePlayer` (`ITVX`)** — 2 active
  ([TCL 55C745:100](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55c745/debloat.txt#L100),
  [XGIMI MoGo 3 Pro:73](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xgimi-mogo-3-pro/debloat.txt#L73)),
  0 commented, 2 note
  ([NVIDIA Shield TV 2015:25](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nvidia-shield-tv-2015/debloat.txt#L25),
  [NVIDIA Shield TV 2017:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nvidia-shield-tv-2017/debloat.txt#L28))
  across **4 unique profiles** (4 total lines; NVIDIA Shield Android TV 11, TCL
  Google TV 14, XGIMI Google TV 14; 0 unindexed exact-ID mentions plus 11 prose
  `ITVX` mentions in `debloat.txt`, 4 `tv.json` notes, and distinct UK launcher
  packages `com.itv.youviewandroidlauncher` at `sony-bravia-ae1:74` and
  `com.sony.dtv.itvlauncher` at `sony-bravia-8-ii:25-26`). The exact
  [ITVX Play Store listing](https://play.google.com/store/apps/details?id=air.ITVMobilePlayer),
  [itv.com](https://www.itv.com/) and [support.itv.com](https://support.itv.com/)
  establish ITV PLC's official UK live TV, catch-up, box sets and films streaming
  app with Android TV / Google TV support, distinct from Freeview Play / YouView
  framework packages (`uk.co.freeview.*`, `com.youview.poa`,
  `org.droidtv.nettvbrowser`). Disabling does not cancel an ITVX Premium
  subscription. Category `streaming`, `play_store: true`.
- **`com.teamviewer.quicksupport.market` (`TeamViewer QuickSupport`)** — 2 active
  ([Philips 32PFS6402:75](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-32pfs6402/debloat.txt#L75),
  [TCL 50EP680:97](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L97)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Philips Android
  TV 7.1.2, TCL Android TV 11; 0 unindexed exact-ID mentions plus separate TP
  Vision add-on sighting `com.teamviewer.quicksupport.addon.tpvision2k16_v1` at
  `philips-32pfs6402:76` and 1 `tv.json` note). The exact
  [TeamViewer QuickSupport Play Store listing](https://play.google.com/store/apps/details?id=com.teamviewer.quicksupport.market)
  and [teamviewer.com](https://www.teamviewer.com/) establish TeamViewer's
  (TeamViewer Germany GmbH) optional remote IT support and screen-sharing client
  supporting Android TV, distinct from separate remote-control add-ons
  (`com.teamviewer.quicksupport.addon.*`), TeamViewer Host
  (`com.teamviewer.host.market`) and TV system remote/input services. Re-enabling
  does not restore deleted app data, linked add-ons or Accessibility permissions
  needed for remote control. Category `utilities`, `play_store: true`.
- **`com.taiwanmobile.myVideotv` (`MyVideo`)** — 2 active
  ([BenQ E55-735:43](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/benq-e55-735/debloat.txt#L43),
  [Sony BRAVIA 4K VH21 TW:71](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21-tw/debloat.txt#L71)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; BenQ Google TV
  14, Sony Google TV 12; 0 unindexed exact-ID mentions plus 3 `debloat.txt` prose
  mentions at `ktc-4k-smart-tv-hongkong:2`, `sony-bravia-4k-vh21-tw:11`,
  `sony-kj-55x9300d:33` and 2 `tv.json` notes). The exact
  [MyVideo TV Play Store listing](https://play.google.com/store/apps/details?id=com.taiwanmobile.myVideotv)
  and [myvideo.net.tw](https://www.myvideo.net.tw/) establish Taiwan Mobile Co.,
  Ltd.'s (`台灣大哥大`) standalone Android TV / Google TV live channels, movies,
  dramas, anime and kids streaming app (`MyVideo影音隨看(TV)`), distinct from
  mobile sibling `com.taiwanmobile.myVideo`. Disabling does not cancel a MyVideo
  subscription. Category `streaming`, `play_store: true`.
- **`com.yupptv.scope.tvapp` (`YuppTV Scope`)** — 2 active
  ([Sony BRAVIA VU31:152](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-vu31/debloat.txt#L152),
  [TCL 32S5400A:91](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32s5400a/debloat.txt#L91)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Sony Google TV
  14, TCL Android TV 11; 0 unindexed exact-ID mentions plus 5 related `YuppTV`
  mentions in `debloat.txt` and 1 `tv.json` note). The exact
  [YuppTV Scope Play Store listing](https://play.google.com/store/apps/details?id=com.yupptv.scope.tvapp)
  and [yupptvscope.com](https://www.yupptvscope.com/) establish YuppTV Digital
  India Private Limited's standalone Android TV OTT aggregator (`YuppTV Scope -
  AndroidTV`), distinct from `com.yupptv.androidtv` (already in `common.json`),
  `com.yupptv.firetv` and mobile `com.yupptv.scope`. Disabling does not cancel a
  YuppTV Scope, ISP-bundled or partner subscription, or disable standalone partner
  apps. Category `streaming`, `play_store: true`.
- **`com.vimeo.android.videoapp` (`Vimeo`)** — 2 active
  ([Hisense SmartTV 4K FFM:85](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-smarttv-4k-ffm/debloat.txt#L85),
  [TCL 50EP680:90](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L90)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Hisense Android
  TV 10, TCL Android TV 11; 0 unindexed or prose mentions). The exact
  [Vimeo Play Store listing](https://play.google.com/store/apps/details?id=com.vimeo.android.videoapp),
  [vimeo.com](https://vimeo.com/) and Vimeo Help Center ("About support for
  Vimeo's TV apps", [help.vimeo.com](https://help.vimeo.com/)) establish
  Vimeo.com, Inc. / Vimeo, LLC's official video app. Vimeo ended standard Android
  TV and Fire TV app support and TV app-store distribution on June 27, 2023
  (directing TV viewers to Chromecast / AirPlay casting), while
  `com.vimeo.android.videoapp` remains on Play Store for phones and tablets only.
  Enters with **`play_store: false`** (Disable-only, `defunct` unset) so Android
  TV users are not offered a misleading Play Store Uninstall option. Disabling
  does not cancel a Vimeo account/subscription or affect casting from another
  device. Category `streaming`, `play_store: false`.

## Held exact identities (5)

- **`com.tcl.hotelmenu`** — 19 active, 3 commented
  ([TCL C89B:98](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-c89b-google-tv/debloat.txt#L98),
  [TCL G10:312](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g10-google-tv/debloat.txt#L312),
  [TCL Q7C:208](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L208)),
  5 note across **23 unique TCL profiles** (29 total catalog lines; Google TV
  11/12/14, Android 14; 0 unindexed exact-ID mentions). No Play Store listing or
  primary TCL manifest/developer contract establishes hotel/service-menu callers,
  boundaries or cross-firmware recovery. Hold until `2027-01-25` or earlier on
  material new primary evidence.
- **`com.tcl.ttvs`** — 19 active, 16 commented, 37 note across **56 unique
  profiles** (86 total catalog lines; FFalcon, Hitachi, TCL across Android TV
  9–12 and Google TV 11–14) plus **3 unindexed exact-ID mentions** at
  [TCL 65C7L:57](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c7l-google-tv/debloat.txt#L57),
  [TCL 85RM7L:68](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-85rm7l-google-tv/debloat.txt#L68),
  and
  [TCL 55Q7D Pro tv.json:5](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q7d-pro-google-tv/tv.json#L5).
  No Play Store listing or primary TCL dependency contract exists, and numerous
  upstream profiles explicitly warn `DO NOT DISABLE`: `com.tcl.ttvs` acts as TCL's
  OTA firmware updater on many sets
  ([Hitachi CDH-LE32SMART21:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-cdh-le32smart21/debloat.txt#L52),
  [TCL 32ES570F:30](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32es570f/debloat.txt#L30)),
  holds `DEVICE_ADMIN_ENABLED`
  ([TCL Q10G Pro:45](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q10g-pro/debloat.txt#L45)),
  participates in the TIAS chain and teletext IME
  ([TCL G08 EU Android 12:100](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g08-eu-android12/debloat.txt#L100)),
  affects `TvSettings`
  ([TCL G09:20](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g09-google-tv/debloat.txt#L20)),
  and is required by T-Cast (`com.tcl.magiconnectfree`). Model/firmware-specific
  scope cannot be enforced by `common.json`. Hold until `2027-01-25` or earlier on
  material new primary evidence.
- **`tv.samba.ssm.ui`** — 19 active, 2 commented, 3 note across **21 unique
  Sony/TCL profiles** (25 total catalog lines; Google TV 12 and 14; 0 unindexed
  exact-ID mentions of `tv.samba.ssm.ui` itself, while companion `tv.samba.ssm` /
  Samba TV ACR appears widely across upstream profiles). No Play Store listing or
  primary Samba TV / Sony / TCL dependency and recovery contract exists; companion
  `tv.samba.ssm` is already held (`2026-11-06`), and
  [TCL 55S470G:27,42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55s470g/debloat.txt#L27)
  records firmware-disabled `SecurityException` refusal on `pm disable-user` and
  reboot reactivation while `com.tcl.ttvs` is enabled. Hold until `2027-01-25` or
  earlier on material new primary evidence.
- **`com.amazon.gamehub`** — 18 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:115](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L115),
  alongside active
  [:162](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L162)),
  0 note across **18 unique Fire TV profiles** (19 total catalog lines; 6 brands
  across Fire OS 6/7/8 / Android 7.1–11; 0 unindexed exact-ID mentions). No Play
  Store listing or official Amazon developer manifest/caller/recovery contract was
  found, and Fire TV (`AFT*`) remains `not_supported` in `device-support.json`.
  Hold until `2027-01-25` or earlier on material new primary evidence.
- **`com.foxsports.videogo`** — 2 active
  ([Amazon Fire TV Stick 4K 2018:117](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2018/debloat.txt#L117),
  [Hisense SmartTV 4K FFM:89](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-smarttv-4k-ffm/debloat.txt#L89)),
  0 commented, 0 note across **2 unique profiles** (2 total catalog lines; Amazon
  Fire TV Fire OS 6.7.1.1, Hisense Android TV 10; 0 unindexed or prose mentions).
  Zero live Google Play Store results exist for `com.foxsports.videogo`. Secondary
  sources trace legacy FOX Sports GO → Bally Sports → FanDuel Sports Network and
  report FanDuel Sports Network's shutdown and storefront removal, but no primary
  developer/vendor/storefront record directly binds the exact package string
  `com.foxsports.videogo` to its final operational or recovery status. Hold until
  `2027-01-25` or earlier on material new primary evidence rather than relying on
  third-party APK mirrors.

## Review and validation scope

All 203 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all five accepted
entries (114 reviewed fixture entries total). Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged; the
imported CleanYourTV snapshot stays unreviewed and non-actionable with all MIT
notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=air.ITVMobilePlayer`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,775 to
1,765 (`133` curated, `29` current-pin holds). Next useful unreviewed candidates
include system leads `com.amazon.perfcollection`, `com.amazon.shoptv.client`,
`com.amazon.storm.lightning.tutorial`, and `com.amazon.wirelessmetrics.service`,
plus consumer installed-app gaps such as `com.vectorunit.purple.googleplay`,
`com.discoveryplus.tv.android`, `com.hulu.plus`, and `ru.ivi.client`.
