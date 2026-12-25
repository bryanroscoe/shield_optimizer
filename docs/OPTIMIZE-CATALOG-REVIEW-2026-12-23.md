# Optimize catalog review — 2026-12-23

Ten previously unreviewed exact package IDs assessed: **accepted 6 (optional Caution), held 4**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-optimize-catalog-5`) started at
`36703cdb5e47293b522e3d2571bda849054e2841`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 23 GiB on `/System/Volumes/Data`;
no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all ten dispositions,
including the reviewer's precision refinements replacing lowercase `"premium purchase"`
with `"paid Web Video Caster upgrade"` and adding exact-ID disclosure for
`com.instantbits.cast.receiver`, recording the 2 prose `iTuner` mentions
(`sony-bravia-4k-vh2:146`, `:189`) and paid sibling `com.appgeneration.itunerpro`
for `com.appgeneration.itunerfree`, correcting `net.megogo.tv` as MEGOGO LLC's
own separate Android TV app (not an OEM/web-app wrapper) alongside Philips tile
`org.droidtv.nettvapp4546` and prose mention `philips-55oled707:53` for
`com.megogo.application`, and noting distinct sibling/regional details for
`dw.com.androidtv.live` (`com.idmedia.android.newsportal`) and
`com.eltelon.zapping` (Chile, Brazil, Peru and Ecuador).

## Accepted optional Caution entries (6)

Per the active scheduled batch rules, all six exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). All six have
verified live Play Store listings (`play_store: true`), allowing the UI's existing
explicit Uninstall option alongside Disable (Disable suggestions, not Disable-only
controls). No Safe verdict, default action, source-profile matching or
model/firmware/hardware certification is added.

- **`dw.com.androidtv.live` (`DW`)** — 2 active
  ([Philips 65PUS9435:106](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65pus9435/debloat.txt#L106),
  [TCL 50EP680:91](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L91)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Philips Android
  TV 12, TCL Android TV 11; 0 unindexed or prose mentions). The exact
  [DW Play Store listing](https://play.google.com/store/apps/details?id=dw.com.androidtv.live)
  and [dw.com](https://www.dw.com/) establish Deutsche Welle's standalone Android TV /
  Google TV 24/7 multilingual news livestream and on-demand documentary app,
  distinct from mobile sibling `com.idmedia.android.newsportal`. Category
  `streaming`, `play_store: true`.
- **`com.instantbits.cast.receiver` (`Web Video Caster Receiver`)** — 2 active
  ([AiPro4K:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/aipro4k/debloat.txt#L67),
  [TIM TIMVISION Box UZW4010TIM:76](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L76)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; AiPro4K Android
  TV 14, TIM Android TV 8.0; 0 unindexed or prose mentions). The exact
  [Web Video Caster Receiver Play Store listing](https://play.google.com/store/apps/details?id=com.instantbits.cast.receiver)
  and [webvideocaster.com](https://www.webvideocaster.com/) establish InstantBits
  Inc.'s optional TV companion receiver for the mobile sender app
  `com.instantbits.cast.webvideo`, distinct from built-in Chromecast / Google Cast
  and OEM Miracast receivers. Disabling does not affect the phone app or a paid
  Web Video Caster upgrade on the phone. Category `utilities`, `play_store: true`.
- **`com.swm.live` (`7plus`)** — 2 active
  ([Hitachi 65QLEDSM20:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-65qledsm20/debloat.txt#L52),
  [Sony BRAVIA 4K VH21:111](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21/debloat.txt#L111)),
  1 commented
  ([Sony KD-65X82L:127](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-65x82l/debloat.txt#L127),
  owner-choice Australian preload), 0 note across **3 unique profiles** (3 total
  lines; Hitachi Android TV 11, Sony Google TV 12; 0 unindexed exact-ID mentions
  plus 1 prose `7plus` mention at `tcl-65c7k-google-tv:21`). The exact
  [7plus Play Store listing](https://play.google.com/store/apps/details?id=com.swm.live)
  and [7plus.com.au](https://7plus.com.au/) establish Seven West Media's optional
  Australian free-to-air live TV, catch-up and live sports streaming app
  supporting Android TV / Google TV 8.0+. Disabling does not delete or affect a
  7plus account. Category `streaming`, `play_store: true`.
- **`com.appgeneration.itunerfree` (`myTuner Radio`)** — 2 active
  ([SANYO ATV R2:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sanyo-atv-r2/debloat.txt#L58),
  [Sony BRAVIA 4K VH2:283](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh2/debloat.txt#L283)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; SANYO Android TV
  9, Sony Google TV 12; 0 unindexed exact-ID mentions plus 2 prose `iTuner`
  mentions at `sony-bravia-4k-vh2:146` and `:189`). The exact
  [myTuner Radio Play Store listing](https://play.google.com/store/apps/details?id=com.appgeneration.itunerfree)
  and [mytuner-radio.com](https://mytuner-radio.com/) establish Appgeneration's
  optional live AM/FM/internet radio and podcast app supporting Android TV,
  distinct from paid sibling `com.appgeneration.itunerpro`. Disabling does not
  cancel a myTuner Radio Pro purchase or subscription. Category `streaming`,
  `play_store: true`.
- **`com.megogo.application` (`MEGOGO`)** — 2 active
  ([Philips 55OLED708:93](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled708/debloat.txt#L93),
  [SHARP AQUOS TVE21F:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sharp-aquos-tve21f/debloat.txt#L59)),
  1 commented
  ([KIVI 43U740NB:63](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kivi-43u740nb/debloat.txt#L63),
  owner-choice preload), 0 note across **3 unique profiles** (3 total lines; KIVI
  Android TV 11, Philips Google TV 12, SHARP Android TV 14; 0 unindexed exact-ID
  mentions plus prose `MEGOGO` mention at `philips-55oled707:53`, and separate
  packages `net.megogo.tv` — MEGOGO LLC's separate/legacy Android TV app — at
  `artel-cvte-mt5863:36` and Philips gallery web-app tile
  `org.droidtv.nettvapp4546` across Philips profiles). The exact
  [MEGOGO Play Store listing](https://play.google.com/store/apps/details?id=com.megogo.application)
  and [megogo.net](https://megogo.net/) establish MEGOGO's optional live TV,
  movies, series, sports and audiobook streaming app supporting Android TV /
  Google TV. Disabling does not cancel a MEGOGO subscription. Category
  `streaming`, `play_store: true`.
- **`com.eltelon.zapping` (`Zapping`)** — 2 active
  ([RCA 2K Android TV LaSalle:51](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/rca-2k-android-tv-lasalle/debloat.txt#L51),
  [Sony BRAVIA 4K VH21 SA:54](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21-sa/debloat.txt#L54)),
  1 commented
  ([Indurama Google TV 4K KTC Hong Kong:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/indurama-google-tv-4k-ktc-hongkong/debloat.txt#L52),
  owner choice), 0 note across **3 unique profiles** (3 total lines; Indurama
  Google TV 14, RCA Android TV 11, Sony Google TV 12; 0 unindexed exact-ID
  mentions plus 3 app prose `Zapping` mentions at `philips-50pud7406:25`, `:293`
  and `sony-bravia-4k-vh21-sa:10`). The exact
  [Zapping Play Store listing](https://play.google.com/store/apps/details?id=com.eltelon.zapping)
  and [zapping.com](https://www.zapping.com/) establish Zapping TV, Inc.'s
  optional OTT subscription live TV and replay streaming app operating in Chile,
  Brazil, Peru and Ecuador with Android TV / Google TV support. Disabling does
  not cancel a Zapping subscription. Category `streaming`, `play_store: true`.

## Held exact identities (4)

- **`tv.anoki.acr.controller`** — 20 active, 0 commented, 6 note across **22 unique
  profiles** (27 total catalog lines; 18 brands across Android TV 11, Google TV
  11 and Google TV 14) plus **2 unindexed exact-ID mentions** at
  [Hitachi 65QLEDSM20:26](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-65qledsm20/debloat.txt#L26)
  and
  [JVC LT55MB508:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/jvc-lt55mb508/debloat.txt#L42).
  While `anoki.ai` documents Anoki's ACR / Viewing Information Service and built-in
  TV Settings opt-out menus, no Play Store listing, primary Anoki/OEM manifest or
  firmware contract establishes that disabling the priv-app
  `tv.anoki.acr.controller` is isolated from OEM callers across 18 brands. Both
  unindexed mentions record `com.mediatek.tv.service` logging
  `"Failed to find provider info for tv.anoki.acr.controller.support"` after a
  reboot when disabled. Hold until `2027-01-22` or earlier on material new primary
  evidence.
- **`com.amazon.dp.logger`** — 19 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:100](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L100),
  Fire OS 8.1.7.4 subset record alongside active
  [:130](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L130)),
  0 note across **19 unique Fire TV profiles** (20 total catalog lines; 6 brands
  across Fire OS 6/7/8 / Android 7.1–11; 0 unindexed mentions). No official Amazon
  developer documentation, manifest or caller/recovery contract was found; no Play
  Store listing exists; and Fire TV (`AFT*`) remains `not_supported` in
  `device-support.json`. Hold until `2027-01-22` or earlier on material new
  primary evidence.
- **`com.amazon.tmm.tutorial`** — 19 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:110](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L110),
  Fire OS 8.1.7.4 subset record alongside active
  [:169](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L169)),
  0 note across **19 unique Fire TV profiles** (20 total catalog lines; 6 brands
  across Fire OS 6/7/8 / Android 7.1–11; 0 unindexed mentions). No official Amazon
  developer documentation or OOBE/remote-pairing dependency contract was found
  ([Insignia NS55F301NA25:82–85](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/insignia-ns55f301na25/debloat.txt#L82-L85)
  groups it with `com.amazon.storm.lightning.tutorial` and
  `com.amazon.tv.oobe` / `com.amazon.tv.ooberesource`); no Play Store listing
  exists; and Fire TV remains `not_supported` in `device-support.json`. Hold until
  `2027-01-22` or earlier on material new primary evidence.
- **`com.smartdevice.aftersale`** — 19 active, 0 commented, 1 note
  ([Skyworth SW-22SA:21](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/skyworth-sw-22sa/debloat.txt#L21))
  across **19 unique profiles** (20 total catalog lines; 10 brands across Android
  TV 11/14 and Google TV 11/14; 0 unindexed mentions). No Skyworth/Coocaa primary
  manifest, Play Store listing or vendor documentation establishes exported
  services, callers or cross-firmware isolation. Upstream profiles describe boot
  and network receivers that can push/install APKs (`skyworth-sw-22sa:21` notes no
  separate updater package), location access
  ([Philips Smart 4K Google TV:36](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-smart-4k-google-tv/debloat.txt#L36)),
  and a USB-to-RS232 after-sales service
  ([Walton GSmart 2KTV:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/walton-gsmart-2ktv/debloat.txt#L28)).
  Hold until `2027-01-22` or earlier on material new primary evidence.

## Review and validation scope

All 193 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all six accepted
entries (109 reviewed fixture entries total). Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged; the
imported CleanYourTV snapshot stays unreviewed and non-actionable with all MIT
notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=dw.com.androidtv.live`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,785 to
1,775 (`128` curated, `24` current-pin holds). Next useful unreviewed candidates
include system leads `com.tcl.hotelmenu`, `com.tcl.ttvs`, `tv.samba.ssm.ui`, and
`com.amazon.gamehub`, plus consumer installed-app gaps such as
`air.ITVMobilePlayer`, `com.teamviewer.quicksupport.market`,
`com.taiwanmobile.myVideotv`, and `com.yupptv.scope.tvapp`.
