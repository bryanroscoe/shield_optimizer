# Optimize catalog review — 2026-12-29

Twelve previously unreviewed exact package IDs assessed: **accepted 4 (optional Caution), held 8**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-reviewed-optimize-catalog-two`)
started at `5653e53663ecd2ae4bb8449282db7f509c72b1ba`. No open catalog PR or
competing active catalog work was found; sole ownership is recorded in the durable
task manifest. Free space measured at start: 38 GiB on `/System/Volumes/Data`;
clean 49 MiB checkout with no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store/AOSP evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all twelve dispositions,
including the reviewer's precision refinements: flagging the `v2/src/lib/demo-mock.ts`
`DISABLED` fixture overlap for `com.facebook.katana` (handled cleanly when
`reviewedCatalog=1` is active), keeping `com.joxdev.orbia` Disable-only
(`play_store: false`, `defunct` unset) because primary Play Store sources confirm
mobile and Google Play Games on PC while current Android TV Play Store distribution
is unverified, noting AOSP default Do Not Disturb provisioning (`settings-secure.txt`)
for `com.android.camera2`, noting `PackageInstallerService` and `Settings > Applications`
hooks for `com.tcl.tvweishi`, noting `system`-UID priority-1000 receivers for
`com.tcl.overseasappshow`, noting display-only `known-names.json` presence for held
`com.imdbtv.livingroom`, and recording upstream Voot vs JioCinema label conflicts for
`com.viacom18.tv.voot`.

## Accepted optional Caution entries (4)

Per the active scheduled batch rules, all four exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). Two have
verified live Android TV Play Store listings (`play_store: true`), allowing the
UI's existing explicit Uninstall option alongside Disable (Disable suggestions,
not Disable-only controls); `com.facebook.katana` and `com.joxdev.orbia` set
`play_store: false` (Disable-only, `defunct` unset) because Play Store on a TV
does not distribute the mobile Facebook build and current Android TV Play Store
distribution for Orbia is not confirmed on primary sources. No Safe verdict,
default action, source-profile matching or model/firmware/hardware certification
is added.

- **`com.mgmedia.androidApp` (`CHILI`)** — 3 active
  ([Philips 55OLED707:275](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled707/debloat.txt#L275),
  [Philips 65PUS9435:99](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65pus9435/debloat.txt#L99),
  [Philips 75PUS8303:89](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-75pus8303/debloat.txt#L89)),
  1 commented
  ([Philips 50PUD7406:273](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pud7406/debloat.txt#L273)),
  2 note
  ([Philips 50PUS8517:101](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L101),
  [Philips 65OLED706:73](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65oled706/debloat.txt#L73))
  across **6 unique Philips profiles** (6 total lines; Android TV 8.0, 11, 12, 14;
  0 unindexed exact-ID hits). The exact
  [CHILI Play Store listing](https://play.google.com/store/apps/details?id=com.mgmedia.androidApp)
  and [chili.com](https://www.chili.com/) establish CHILI S.p.A.'s standalone
  transactional/ad-supported video-on-demand app with Android TV support.
  Disabling does not delete a CHILI account or remove purchased titles; offline
  downloads are unavailable while disabled and lost if uninstalled. Regional Play
  Store availability (primarily European markets) still applies. Category
  `streaming`, `play_store: true`.
- **`com.yandex.browser.tv` (`Yandex Browser for TV`)** — 2 active
  ([Sber Salute TV PB766:61](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sber-salute-tv-pb766/debloat.txt#L61),
  [Xiaomi TV A43 2025:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-tv-a43-2025/debloat.txt#L42)),
  1 commented
  ([Artel 43D1200B:33](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/artel-43d1200b/debloat.txt#L33)),
  0 note across **3 unique profiles** (Artel YaOS / Android 9, Sber StarOS /
  Android 11, Xiaomi Google TV 11; 3 total lines; 0 unindexed exact-ID hits). The
  exact [Yandex Browser for TV Play Store listing](https://play.google.com/store/apps/details?id=com.yandex.browser.tv)
  (Direct Cursus Computer Systems Trading LLC / Yandex),
  [Yandex Support](https://yandex.com/support) /
  [yandex.ru/support](https://yandex.ru/support), and
  [RuStore listing](https://www.rustore.ru/catalog/app/com.yandex.browser.tv)
  establish Yandex's standalone remote-controlled TV web browser, distinct from
  Android System WebView and YaOS platform packages (`com.yandex.tv.*`). Disabling
  does not delete a synced Yandex account; unsynced local bookmarks, history and
  site sign-ins are unavailable while disabled and lost if uninstalled. Regional
  Play Store availability applies (TVs without Play Store such as YaOS or StarOS
  obtain updates via RuStore or the TV's own store). Category `utilities`,
  `play_store: true`.
- **`com.facebook.katana` (`Facebook (mobile app)`)** — 2 active
  ([Caxium 58" RTK2851P:43](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/caxium-58-realtek-rtk2851p/debloat.txt#L43),
  [Karbonn SWTV-20AE:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/karbonn-swtv-20ae/debloat.txt#L67)),
  2 commented
  ([Skyworth SWTV-20SA-PRO:75](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/skyworth-swtv-20sa-pro/debloat.txt#L75),
  [Sony BRAVIA 4K VH2:83](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh2/debloat.txt#L83)),
  0 note across **4 unique profiles** (4 brands; Android TV 9/10, Google TV 12;
  4 total lines; 0 unindexed exact-ID hits plus 2 `tv.json` prose mentions). The
  exact [Facebook Play Store listing](https://play.google.com/store/apps/details?id=com.facebook.katana)
  and [facebook.com](https://www.facebook.com/) establish Meta Platforms, Inc.'s
  official phone/tablet Android app, distinct from Meta companion services
  (`com.facebook.appmanager`, `com.facebook.system`, `com.facebook.services`) and
  Messenger (`com.facebook.orca`). Enters with **`play_store: false`**
  (Disable-only, `defunct` unset) because Play Store on a TV does not distribute
  the mobile Facebook build. Disabling does not delete a Facebook account or affect
  other devices. Category `utilities`, `play_store: false`.
- **`com.joxdev.orbia` (`Orbia`)** — 2 active
  ([Panasonic 4KTV-0SU:87](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/panasonic-4ktv-0su/debloat.txt#L87),
  [TCL 50EP680:80](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L80)),
  0 commented, 0 note across **2 unique profiles** (Panasonic Android TV 10, TCL
  Android TV 11; 2 total lines; 0 unindexed exact-ID hits). The exact
  [Orbia Play Store listing](https://play.google.com/store/apps/details?id=com.joxdev.orbia),
  [playorbia.com](https://playorbia.com/) and [joxdev.com](https://www.joxdev.com/)
  establish JOX Development LLC's standalone casual arcade game. Enters with
  **`play_store: false`** (Disable-only, `defunct` unset) because primary Play
  Store sources confirm mobile Android and Google Play Games on PC availability
  while current Play Store distribution to Android TV devices is unverified.
  Disabling does not revoke Play Store in-app purchases or delete Google Play Games
  cloud progress when enabled, while unsynced local progress is unavailable while
  disabled. Category `utilities`, `play_store: false`.

## Held exact identities (8)

- **`com.tcl.overseasappshow`** — 18 active, 0 commented, 5 note profiles (8 note
  lines) across **21 unique TCL profiles** (26 total catalog lines; Android TV
  9/11, Google TV 11; 3 unindexed `tv.json` hits and 10 prose mentions). Identified
  upstream as a `system`-UID firmware service carrying priority-1000 boot, resume,
  country-change, package-change and connectivity receivers
  ([TCL BeyondTV2 Android 11:60](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv2-android-11/debloat.txt#L60),
  [TCL BeyondTV4 UK:43](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv4-uk/debloat.txt#L43)),
  kept on `tcl-beyondtv-jp:47`, and absent or consolidated into `com.tcl.ttvs` on
  other builds. No Play Store listing or primary TCL manifest/dependency/recovery
  contract exists; firmware-specific scope cannot be enforced by `common.json`.
  Hold until `2027-01-28` or earlier on material new primary evidence.
- **`com.tcl.tvweishi`** — 18 active, 0 commented, 5 note profiles (6 note lines)
  across **19 unique FFalcon/TCL/Thomson profiles** (24 total catalog lines;
  Android 5.1.1, Android TV 8.0/9/11; 0 unindexed exact-ID hits, 3 prose mentions).
  Upstream profiles document TCL "TV Guard" / Safety Guard carrying a
  `PackageInstallerService` and being opened by `Settings > Applications`, warning
  to install a launcher first or re-enable it alongside `com.tcl.appmarket2`
  ([SEMP TCL 50P8M:21](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/semp-tcl-50p8m/debloat.txt#L21),
  [TCL 55C715:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55c715/debloat.txt#L28),
  [TCL 65P615:12](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65p615/debloat.txt#L12)).
  No Play Store listing or primary TCL exact-ID contract exists. Hold until
  `2027-01-28` or earlier on material new primary evidence.
- **`com.android.camera2`** — 17 active, 4 commented, 9 note profiles (11 note
  lines) across **27 unique profiles / 20 brands** (32 total catalog lines;
  Android 9–14, Android TV 9–14, Google TV 11/14; 1 unindexed `tv.json` hit at
  `sankey-smart2ktvse/tv.json:5`, 10 prose mentions). Primary AOSP source
  ([platform/packages/apps/Camera2 AndroidManifest.xml](https://android.googlesource.com/platform/packages/apps/Camera2/+/refs/heads/main/AndroidManifest.xml))
  binds it to the AOSP system Camera app handling camera-capture intents and
  pre-provisioned in AOSP default Do Not Disturb access packages (corroborated in
  `v2/crates/core/tests/fixtures/devices/shield-tv-pro/settings-secure.txt:41`).
  Upstream profiles record boot-time keep-alive reactivation (`hisense-40e2f:26`,
  `tcl-beyondtv4-uk:60`, `haier-l55f5:86`), system-app uninstall errors
  (`sankey-smart2ktvse:44`), and built-in/USB webcam hardware variance that
  `common.json` cannot enforce. Hold until `2027-01-28` or earlier on material
  new primary evidence.
- **`com.apps.wifihotspot`** — 17 active, 0 commented, 2 note profiles across
  **17 unique profiles / 11 brands** (19 total catalog lines; Android TV 9/11/14,
  Google TV 14; 0 unindexed exact-ID hits). MOKA/Realtek OEM Wi-Fi hotspot system
  component touching a sensitive networking surface with no Play Store listing or
  primary vendor manifest/dependency/recovery contract. Hold until `2027-01-28`
  or earlier on material new primary evidence.
- **`com.gameloft.android.HEP.GloftANHP`** — 3 active
  ([Philips 32PFS6402:102](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-32pfs6402/debloat.txt#L102),
  [Philips 65PUS8102:83](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65pus8102/debloat.txt#L83),
  [Philips 75PUS8303:87](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-75pus8303/debloat.txt#L87)),
  0 commented, 0 note across **3 unique Philips profiles** (3 total lines; Android
  TV 7.1.2/8.0; 0 unindexed exact-ID hits, 1 prose mention at `philips-55pos9002:8`).
  Bounded primary search on `play.google.com` and `gameloft.com` found no live Play
  Store listing or primary Gameloft/Philips document binding exact OEM/HEP ID
  `com.gameloft.android.HEP.GloftANHP`, and secondary community sources conflict on
  the exact title (Asphalt Nitro vs Asphalt 8: Airborne). Hold until `2027-01-28`
  or earlier on material new primary evidence.
- **`com.crackle.androidtv`** — 2 active
  ([Sony XBR-55X850C:77](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-xbr-55x850c/debloat.txt#L77),
  [Sony XBR-55X850D:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-xbr-55x850d/debloat.txt#L42)),
  0 commented, 1 note
  ([Sony KD-65X9300D:17](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-65x9300d/debloat.txt#L17))
  across **3 unique Sony profiles** (Android TV 8.0 / 8.0.0; 3 total lines; 0
  unindexed exact-ID hits, 2 prose mentions). Sony Support Article 00346761
  confirms the Crackle service ended following parent Chicken Soup for the Soul
  Entertainment's 2024 Chapter 7 liquidation, but bounded primary search found no
  live Play Store listing or primary Sony/Crackle document directly binding the
  exact package ID string `com.crackle.androidtv` (only third-party APK mirrors).
  Hold until `2027-01-28` or earlier on material new primary evidence.
- **`com.imdbtv.livingroom`** — 2 active
  ([Hisense SmartTV 4K FFM:92](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-smarttv-4k-ffm/debloat.txt#L92),
  [NVIDIA SHIELD TV 2017:79](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nvidia-shield-tv-2017/debloat.txt#L79)),
  0 commented, 1 note
  ([NVIDIA SHIELD TV 2015:6](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nvidia-shield-tv-2015/debloat.txt#L6))
  across **3 unique Hisense/NVIDIA Shield profiles** (Android TV 10/11; 3 total
  lines; 0 unindexed exact-ID hits, 7 prose/Freevee mentions). Amazon sunsetted
  the standalone Freevee app in 2025 and moved free ad-supported content into
  Prime Video, but bounded primary search found no live Play Store listing or
  primary Amazon/IMDb document directly binding exact ID `com.imdbtv.livingroom`
  (only third-party APK mirrors and display-only `known-names.json:11`). Note
  `loader.rs` requires removing `com.imdbtv.livingroom` from `known-names.json`
  if ever promoted later. Hold until `2027-01-28` or earlier on material new
  primary evidence.
- **`com.viacom18.tv.voot`** — 2 active
  ([OnePlus TV Y1:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oneplus-tv-y1/debloat.txt#L58),
  [Sony BRAVIA VU31:156](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-vu31/debloat.txt#L156)),
  1 commented
  ([Hisense HiSmart 2K ATV4:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-hismart-2k-atv4-hamamatsucho/debloat.txt#L58)),
  0 note across **3 unique Hisense/OnePlus/Sony profiles** (Android TV 11, Google
  TV 14; 3 total lines; 0 unindexed exact-ID hits, 1 prose mention at
  `sony-bravia-vu31:93`). Viacom18 discontinued Voot (migrating to JioCinema and
  later JioHotstar), upstream comments conflict between Voot TV and JioCinema,
  and bounded primary search found no live Play Store listing or primary
  Viacom18/JioStar document directly binding exact ID `com.viacom18.tv.voot`
  (only third-party APK mirrors). Hold until `2027-01-28` or earlier on material
  new primary evidence.

## Review and validation scope

All 225 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`,
`v2/src/lib/demo-mock.ts` (`reviewedCatalog=1` fixture handling for
`com.facebook.katana`), and `v2/tests/fixtures/reviewed-optimize-packages.json`
cover all four accepted entries (123 reviewed fixture entries total). Existing
protected/caution, last-HOME, setup/network, user-0, confirmation and async
identity gates remain unchanged; the imported CleanYourTV snapshot stays
unreviewed and non-actionable with all MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.mgmedia.androidApp`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,753 to
1,741 (`142` curated, `44` current-pin holds). Next useful unreviewed candidates
include system leads `com.sony.dtv.b2b.hotelmode`, `com.sony.dtv.demomode`,
`com.tcl.gallery`, `com.tcl.gamebar`, and `com.tcl.hearaid`, plus consumer
installed-app gaps such as `com.emotn.browser`, `ru.more.play`,
`com.tencent.qqmusictv`, and `com.peacock.peacockfiretv`.
