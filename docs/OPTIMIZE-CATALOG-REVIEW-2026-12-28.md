# Optimize catalog review — 2026-12-28

Twelve previously unreviewed exact package IDs assessed: **accepted 5 (optional Caution), held 7**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/optimize-catalog-batch`) started at
`d79c8af8511e680c5f86d0e4e40c69ef1f1fd49f`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 26 GiB on `/System/Volumes/Data`;
no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all twelve dispositions,
including the reviewer's precision and UI-copy refinements: noting Play Games cloud
saves and Play Store in-app purchase recovery for `com.vectorunit.purple.googleplay`,
recording the `examples/philips-google-tv-ta1/tv.json:5` prose mention for
`ru.ivi.client`, naming `VK LLC` (`VK.com`), RuStore/`vkvideo.ru` distribution,
and unrelated VK store package `ru.vk.store.tv` (`examples/byintek-u4/debloat.txt:25`)
for `com.vk.tv`, keeping `com.netflix.mediaclient` and `com.hulu.plus` Disable-only
(`play_store: false`, `defunct` unset) because Play Store on a TV serves
`com.netflix.ninja` and `com.hulu.livingroomplus` (and Fire TV has no Play Store
and remains `not_supported`), recording `com.hulu.livingroomplus` as 6 mentions
across 5 unique profiles, recording the `amazon-fire-tv-stick-4k-2023:49-52`
shortened `shoptv.client` batch note for `com.amazon.shoptv.client`, and recording
active `amazon-fire-tv-stick-4k-2023:170`, Fire OS 7.7.1.3 boot-reactivation
(`amazon-fire-tv-stick-4k-max-2021:12-16`) and OOBE/tutorial grouping
(`insignia-ns55f301na25:82-85`) for `com.amazon.storm.lightning.tutorial`.

## Accepted optional Caution entries (5)

Per the active scheduled batch rules, all five exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). Three have
verified live Android TV Play Store listings (`play_store: true`), allowing the
UI's existing explicit Uninstall option alongside Disable (Disable suggestions,
not Disable-only controls); `com.netflix.mediaclient` and `com.hulu.plus` set
`play_store: false` (Disable-only, `defunct` unset) because Play Store on a TV
distributes separate TV package IDs (`com.netflix.ninja` and
`com.hulu.livingroomplus`) and Fire TV has no Play Store. No Safe verdict,
default action, source-profile matching or model/firmware/hardware certification
is added.

- **`com.vectorunit.purple.googleplay` (`Beach Buggy Racing`)** — 2 active
  ([TCL 50EP680:74](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L74),
  [TCL 50J7000A:62](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50j7000a/debloat.txt#L62)),
  0 commented, 1 note
  ([TCL G10 Google TV:121](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g10-google-tv/debloat.txt#L121))
  across **3 unique TCL profiles** (3 total lines; Android TV 11, Google TV 12
  and 14; 0 unindexed exact-ID mentions plus unrelated Vector Unit title
  `com.vectorunit.red` at `oneplus-tv-dubai:59`). The exact
  [Beach Buggy Racing Play Store listing](https://play.google.com/store/apps/details?id=com.vectorunit.purple.googleplay)
  and [vectorunit.com](https://www.vectorunit.com/) establish Vector Unit's
  standalone arcade kart-racing game with official Android TV support (4-player
  split-screen multiplayer, USB/Bluetooth controllers, phone-as-controller via
  Nearby Connections, and Google Play Games cloud saves), distinct from Beach
  Buggy Racing 2 (`com.vectorunit.cobalt.googleplay`). Disabling does not delete
  Play Games cloud saves when enabled or revoke Play Store in-app purchases,
  while unsynced local save data is unavailable while disabled and lost if
  uninstalled. Category `utilities`, `play_store: true`.
- **`ru.ivi.client` (`Ivi`)** — 2 active
  ([Philips Google TV TA1:43](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-google-tv-ta1/debloat.txt#L43),
  [Sber Salute TV PB766:57](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sber-salute-tv-pb766/debloat.txt#L57)),
  0 commented, 3 note
  ([Philips 55OLED708:23](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled708/debloat.txt#L23),
  [Philips 65OLED908:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65oled908/debloat.txt#L28),
  [Philips Google TV TA1:160](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-google-tv-ta1/debloat.txt#L160))
  across **4 unique profiles** (5 total lines; Philips Google TV 12/14, Sber
  StarOS 1.103 / Android 11; 0 unindexed exact-ID mentions plus prose mentions
  at `xiaomi-mitv-mooq0:68` and `philips-google-tv-ta1/tv.json:5`). The exact
  [Ivi Play Store listing](https://play.google.com/store/apps/details?id=ru.ivi.client),
  [ivi.ru](https://www.ivi.ru/) and [ivi.tv](https://www.ivi.tv/) establish
  `ivi.ru`'s official subscription streaming and live TV app covering Android
  and Android TV under one unified package ID. Disabling does not cancel an Ivi
  subscription; some regional TV builds ship it already disabled from the
  factory. Category `streaming`, `play_store: true`.
- **`com.vk.tv` (`VK Video`)** — 2 active
  ([Vityas HiTV 50 M7332:41](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/vityas-hitv-50-m7332/debloat.txt#L41),
  [Xiaomi TV A43 2025:41](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-tv-a43-2025/debloat.txt#L41)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Vityas
  Android TV 11, Xiaomi Google TV 11; 0 unindexed exact-ID mentions plus 2 prose
  mentions at `sber-salute-tv-pb766:54` and `sunwind-sun-led32xs305:35` and
  unrelated store package `ru.vk.store.tv` at `byintek-u4:25`). The exact
  [VK Video Play Store listing](https://play.google.com/store/apps/details?id=com.vk.tv),
  [vkvideo.ru](https://vkvideo.ru/) and [vk.com](https://vk.com/) establish
  VK LLC (`VK.com`)'s standalone Android TV streaming app (`VK Video for Android
  TV`), distinct from mobile apps `com.vkontakte.android` and `com.vk.vkvideo`
  and store package `ru.vk.store.tv`. Disabling does not delete a VK account or
  cancel subscriptions; regional Play Store availability applies (VK also
  distributes the TV app via RuStore and `vkvideo.ru`). Category `streaming`,
  `play_store: true`.
- **`com.netflix.mediaclient` (`Netflix (mobile app)`)** — 3 active
  ([Koryo Smart TV:46](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/koryo-smart-tv-hi3751v553/debloat.txt#L46),
  [Seleco TV:36](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/seleco-tv39020hda9smart/debloat.txt#L36),
  [Vision 43STV:72](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/vision-2024vision43stv/debloat.txt#L72)),
  1 commented
  ([Chihi HX-P30:47](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/chihi-hx-p30/debloat.txt#L47)),
  5 note (`anker-nebula-d2426:25`, `benq-qs01:19`,
  `caxium-58-realtek-rtk2851p:19`, `nonete-portable-projector-h726:39`,
  `xgimi-mogo-2:19`) across **9 unique profiles** (9 brands; Android 7.0–14,
  Android TV 9–14; 9 total lines; 0 unindexed exact-ID mentions). The exact
  [Netflix Play Store listing](https://play.google.com/store/apps/details?id=com.netflix.mediaclient)
  and [help.netflix.com](https://help.netflix.com/) establish Netflix, Inc.'s
  phone/tablet Android build, distinct from Android TV `com.netflix.ninja`
  (already in `common.json`) and helper packages `com.netflix.tokenmanager`,
  `com.netflix.dial`, and `com.netflix.partner.ncm`. Enters with
  **`play_store: false`** (Disable-only, `defunct` unset) because Play Store on
  a TV does not distribute the phone build and non-Netflix-certified projectors
  or TVs may rely on it as their only working Netflix app. Disabling does not
  cancel a Netflix membership. Category `streaming`, `play_store: false`.
- **`com.hulu.plus` (`Hulu (mobile / Fire TV app)`)** — 2 active
  ([Amazon Fire TV Stick 4K 2018:120](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2018/debloat.txt#L120),
  [Toshiba Fire TV AFTHA004:55](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/toshiba-fire-tv-aftha004/debloat.txt#L55)),
  0 commented, 0 note across **2 unique Fire TV profiles** (2 total lines; Fire
  OS 6.7.1.1 / Android 7.1, Fire OS 7 / Android 9; 0 unindexed exact-ID mentions
  plus 6 mentions of Android TV sibling `com.hulu.livingroomplus` across 5
  profiles). The exact
  [Hulu Play Store listing](https://play.google.com/store/apps/details?id=com.hulu.plus)
  and [help.hulu.com](https://help.hulu.com/) establish Hulu, LLC's official
  mobile/tablet and Fire TV package, distinct from Android TV
  `com.hulu.livingroomplus` (already in `common.json`). Standalone Hulu remains
  active alongside Disney+ integration. Enters with **`play_store: false`**
  (Disable-only, `defunct` unset) because Play Store on Android TV serves
  `com.hulu.livingroomplus` and Fire TV has no Play Store (it uses the Amazon
  Appstore). Fire TV remains `not_supported` in `device-support.json`; this
  entry makes no Fire TV support claim. Disabling does not cancel a Hulu or
  Disney+ bundle subscription or affect accessing Hulu inside Disney+. Category
  `streaming`, `play_store: false`.

## Held exact identities (7)

- **`com.amazon.perfcollection`** — 18 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:116](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L116),
  alongside active
  [:126](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L126)),
  1 note
  ([Amazon Fire TV AFTEU014:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-afteu014/debloat.txt#L28))
  across **19 unique Fire TV profiles** (6 brands, Fire OS 6/7/8 / Android
  7.1–11; 20 total lines; 0 unindexed exact-ID mentions). No Play Store listing
  or official Amazon developer manifest/caller/recovery contract found, and Fire
  TV (`AFT*`) remains `not_supported` in `device-support.json`. Hold until
  `2027-01-27` or earlier on material new primary evidence.
- **`com.amazon.shoptv.client`** — 18 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:113](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L113),
  alongside active
  [:151](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L151)),
  1 note
  ([Amazon Fire TV AFTEU014:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-afteu014/debloat.txt#L28))
  across **19 unique Fire TV profiles** (6 brands, Fire OS 6/7/8 / Android
  7.1–11; 20 total lines; 0 unindexed exact-ID mentions). In addition,
  [Amazon Fire TV Stick 4K 2023:49-52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L49)
  notes shortened `shoptv.client` (and sibling `com.amazon.shoptv.firetv.client`
  at `:98`, `:152`) in an 8-package batch with `com.amazon.imp` that caused
  `HomeActivity_vNext` to render a black screen on Fire OS 8.1.8.5 (attributed
  to `com.amazon.imp`, with the other seven not re-tested standalone). No Play
  Store listing or official Amazon developer contract found, and Fire TV
  remains `not_supported`. Hold until `2027-01-27` or earlier on material new
  primary evidence.
- **`com.amazon.storm.lightning.tutorial`** — 18 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:106](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L106),
  alongside active
  [:170](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L170)),
  1 note
  ([Amazon Fire TV Stick 4K Max 2021:16](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-max-2021/debloat.txt#L16))
  across **19 unique Fire TV profiles** (6 brands, Fire OS 6/7/8 / Android
  7.1–11; 20 total lines; 0 unindexed exact-ID mentions). Upstream notes identify
  a remote app tutorial grouped with held OOBE/tutorial packages
  (`com.amazon.tmm.tutorial` and `com.amazon.tv.oobe` at
  [Insignia NS55F301NA25:82-85](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/insignia-ns55f301na25/debloat.txt#L82))
  and report boot-time reactivation on Fire OS 7.7.1.3 while Alexa voice search
  is kept (`amazon-fire-tv-stick-4k-max-2021:12-16`). No Play Store listing or
  official Amazon developer contract found, and Fire TV remains `not_supported`.
  Hold until `2027-01-27` or earlier on material new primary evidence.
- **`com.amazon.wirelessmetrics.service`** — 18 active, 1 commented
  ([Amazon Fire TV Stick 4K 2023:107](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L107),
  alongside active
  [:125](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2023/debloat.txt#L125)),
  1 note
  ([Amazon Fire TV AFTEU014:26](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-afteu014/debloat.txt#L26))
  across **19 unique Fire TV profiles** (6 brands, Fire OS 6/7/8 / Android
  7.1–11; 20 total lines; 0 unindexed exact-ID mentions). No Play Store listing
  or official Amazon developer contract establishes Wi-Fi/network service
  callers or recovery boundaries, and Fire TV remains `not_supported`. Hold
  until `2027-01-27` or earlier on material new primary evidence.
- **`com.tcl.miracast`** — 18 active, 16 commented, 19 note profiles (22 note
  lines) across **49 unique FFalcon/TCL profiles** (56 total catalog lines;
  Android TV 9/11, Google TV 11/12/14, Android 11/14, and Google TV launcher on
  Android TV 11; 0 unindexed exact-ID mentions). No Play Store listing or
  primary TCL manifest/developer dependency contract exists; upstream profiles
  explicitly tie it to Miracast screen mirroring and source-panel `"无线投屏"`
  ([TCL AK30A5:123](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-ak30a5/debloat.txt#L123),
  [TCL TC8000-AY30A2:15](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-tc8000-ay30a2/debloat.txt#L15))
  alongside `com.tcl.MultiScreenInteraction_TV` and `com.tcl.magiconnectfree`.
  Model/firmware-specific dependencies cannot be enforced by `common.json`. Hold
  until `2027-01-27` or earlier on material new primary evidence.
- **`com.discoveryplus.tv.android`** — 2 active
  ([OnePlus TV Cebu:87](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oneplus-tv-cebu/debloat.txt#L87),
  [Sony KDL-43W950D:127](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kdl-43w950d/debloat.txt#L127)),
  0 commented, 1 note
  ([TCL G10 Google TV:120](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g10-google-tv/debloat.txt#L120))
  across **3 unique profiles** (3 total lines; OnePlus Android TV 10/11, Sony
  Android TV 8.0.0, TCL Google TV 12/14; 0 unindexed exact-ID mentions plus
  sibling `com.discoveryplus.mitv` on 2 Xiaomi profiles). Warner Bros. Discovery
  discontinued the standalone discovery+ app and website in India on November 3,
  2026 (shifting content to partner platforms such as Prime Video Channels,
  JioTV+, Tata Play Binge, Dish TV VZY and Playbox TV), and bounded primary
  search found no live Play Store listing or primary WBD/Discovery document
  binding the exact string `com.discoveryplus.tv.android` to its final
  operational or recovery status (only third-party APK mirrors). Hold until
  `2027-01-27` or earlier on material new primary evidence.
- **`com.apple.atve.sony.appletv`** — 2 active
  ([Sony BRAVIA 4K UR2:99](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-ur2/debloat.txt#L99),
  [Sony BRAVIA 4K VH21:112](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21/debloat.txt#L112)),
  3 commented (`sony-bravia-4k-ur3:150`, `sony-bravia-4k-vh2:305`,
  `sony-kd-65x82l:128`), 6 note profiles (7 note lines across `ur3:117`,
  `vh1:42`, `vh2:16,94`, `kd-43x80l:14`, `xr-65a80j:26`, `xr-77a80l:21`) across
  **9 unique Sony profiles** (12 total lines; Android TV 10, Google TV 12; 0
  unindexed exact-ID mentions; distinct from `com.apple.atve.androidtv.appletv`
  in 25 profiles, already in `common.json`, and `com.apple.atve.amazon.appletv`
  in 1 profile). Bounded primary search on `play.google.com`, `apple.com`, and
  `sony.com` found no live Play Store listing or primary Apple/Sony developer
  document directly binding the exact package ID `com.apple.atve.sony.appletv`,
  and upstream Sony profiles document factory-disabled states and Sony dock
  integration. Hold until `2027-01-27` or earlier on material new primary
  evidence.

## Review and validation scope

All 213 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all five accepted
entries (119 reviewed fixture entries total). Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged; the
imported CleanYourTV snapshot stays unreviewed and non-actionable with all MIT
notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.vectorunit.purple.googleplay`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,765 to
1,753 (`138` curated, `36` current-pin holds). Next useful unreviewed candidates
include system leads `com.tcl.overseasappshow`, `com.tcl.tvweishi`,
`com.android.camera2`, and `com.apps.wifihotspot`, plus consumer installed-app
gaps such as `com.yandex.browser.tv`, `com.facebook.katana`, `com.joxdev.orbia`,
and `com.gameloft.android.HEP.GloftANHP`.
