# Optimize catalog review — 2026-12-18

Nine previously unreviewed exact package IDs assessed: **accepted 6 (optional Caution), held 3**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-optimize-package-coverage-4`) started at
`404fae84c77481a336c60f527765588eed4030c6`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 33 GiB on `/System/Volumes/Data`;
no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Google Play evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all nine dispositions,
including the reviewer's precision refinements linking both `#L59` and `#L72` for
`com.dazn` on `xiaomi-mitv-aesp0`, noting the prose mentions for `com.sbs.ondemand.tv`
(`tcl-65c7k-google-tv:21`) and `com.suntv.sunnxt` (`haier-android-tv-dvb2k:34`,
`sony-bravia-vu31:93`), linking `#L52-L53` separately alongside `#L15-L16` for
`com.tcl.interactive` on `tcl-55p7k`, and tightening `com.smartdevice.recommendation`
to distinguish factory-disabled, pre-debloat-disabled and unit-2-absent states.

## Accepted optional Caution entries (6)

Per the active scheduled batch rules, all six exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). All six have
verified live Android TV / Google TV Google Play listings (`play_store: true`),
allowing the UI's existing explicit Uninstall option alongside Disable (Disable
suggestions, not Disable-only controls). No Safe verdict, default action,
source-profile matching or model/firmware/hardware certification is added.

- **`com.jio.web.androidtv` (`JioSphere (TV Browser)`)** — 4 active
  ([Kalley R10G:78](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kalley-r10g/debloat.txt#L78),
  [OnePlus TV Cebu:90](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oneplus-tv-cebu/debloat.txt#L90),
  [OnePlus TV Dubai:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oneplus-tv-dubai/debloat.txt#L52),
  [Xiaomi MiTV-MOOQ0:148](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-mooq0/debloat.txt#L148)),
  0 commented, 1 note
  ([Xiaomi MiTV-MOOQ0:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-mooq0/debloat.txt#L52))
  across **4 unique profiles** (5 total lines; Kalley, OnePlus, Xiaomi across
  Android TV 10/11 and Google TV 14; 0 unindexed mentions). Note that upstream
  inline comments on `kalley-r10g:78` and `xiaomi-mitv-mooq0:148` mislabel the
  package `# JioTV`, while `oneplus-tv-cebu:90` and `oneplus-tv-dubai:52` identify
  it as JioPages browser. The exact
  [JioSphere Play listing](https://play.google.com/store/apps/details?id=com.jio.web.androidtv)
  and [jiosphere.com](https://jiosphere.com/) establish Jio Platforms Limited's
  optional Android TV web browser (formerly JioPages) with built-in VPN and
  ad-blocker — distinct from Android System WebView and JioTV/JioCinema
  (`com.jio.media.stb.ondemand`). Category `utilities`, `play_store: true`.
- **`com.apowersoft.mirror.tv` (`ApowerMirror TV`)** — 3 active
  ([Chihi HX-P30:51](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/chihi-hx-p30/debloat.txt#L51),
  [OPPO K9 55:26](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oppo-k9-55-oppocnm632/debloat.txt#L26),
  [TIM TIMVISION Box UZW4010TIM:75](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L75)),
  0 commented, 0 note across **3 unique profiles** (3 total lines; Chihi, OPPO,
  TIM across Android TV 8.0, Android 9 ColorOS TV and Android 11; 0 unindexed
  mentions). The exact
  [ApowerMirror-TV Screen Sharing Play listing](https://play.google.com/store/apps/details?id=com.apowersoft.mirror.tv)
  and [apowersoft.com](https://www.apowersoft.com/) establish Apowersoft Limited's
  optional Android TV screen-mirroring receiver app, distinct from built-in
  Chromecast / Google Cast and OEM Miracast services. Disabling does not cancel an
  ApowerMirror VIP subscription or affect an Apowersoft account. Category
  `utilities`, `play_store: true`.
- **`com.dazn` (`DAZN`)** — 2 active
  ([TCL 43P615:91](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43p615/debloat.txt#L91),
  [Xiaomi MiTV-AESP0:118](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-aesp0/debloat.txt#L118)),
  2 commented
  ([TIM TIMVISION Box DWT765TI:65](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-dwt765ti/debloat.txt#L65),
  [TIM TIMVISION Box UZW4010TIM:82](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L82)),
  1 note profile / 2 note lines
  ([Xiaomi MiTV-AESP0:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-aesp0/debloat.txt#L59),
  [Xiaomi MiTV-AESP0:72](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-aesp0/debloat.txt#L72))
  across **4 unique profiles** (6 total lines; TCL, TIM, Xiaomi across Android TV
  8.0/9/11; 0 unindexed exact-ID mentions plus 2 prose `DAZN` mentions at
  `philips-50pud7406:293` and `xiaomi-mitv-aesp0:37`). The exact
  [DAZN Play listing](https://play.google.com/store/apps/details?id=com.dazn) and
  [dazn.com](https://www.dazn.com/) establish DAZN's optional live and on-demand
  sports streaming app supporting Android TV / Google TV. Disabling does not cancel
  a DAZN subscription, pay-per-view pass or bundled partner plan. Category
  `streaming`, `play_store: true`.
- **`com.sbs.ondemand.tv` (`SBS On Demand`)** — 2 active
  ([Hitachi 65QLEDSM20:51](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-65qledsm20/debloat.txt#L51),
  [Kogan GTVU65KG:46](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kogan-gtvu65kg/debloat.txt#L46)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Hitachi Android
  TV 11, Kogan Google TV 14; 0 unindexed exact-ID mentions plus 1 prose `SBS On Demand`
  mention at `tcl-65c7k-google-tv:21`). The exact
  [SBS On Demand Play listing](https://play.google.com/store/apps/details?id=com.sbs.ondemand.tv)
  and [sbs.com.au/ondemand](https://www.sbs.com.au/ondemand/) establish Special
  Broadcasting Service's (SBS) optional free-to-air Android TV / Google TV
  streaming app in Australia. Disabling does not delete or affect an SBS account.
  Category `streaming`, `play_store: true`.
- **`com.suntv.sunnxt` (`Sun NXT`)** — 2 active
  ([Sony BRAVIA VU31:151](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-vu31/debloat.txt#L151),
  [Toshiba Fire TV AFTHA004:61](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/toshiba-fire-tv-aftha004/debloat.txt#L61)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; Sony Google TV
  14, Toshiba Fire OS 7 / Android 9; 0 unindexed exact-ID mentions plus 2 prose
  `Sun NXT` mentions at `haier-android-tv-dvb2k:34` and `sony-bravia-vu31:93`, and
  separate Xiaomi OEM variant `com.suntv.sunnxt.mitv` observed at `xiaomi-mitv-axso0:63`). The exact
  [Sun NXT Play listing](https://play.google.com/store/apps/details?id=com.suntv.sunnxt)
  and [sunnxt.com](https://www.sunnxt.com/) establish Sun TV Network Limited's
  optional regional Indian streaming and live TV app supporting Android TV / Google
  TV. Disabling does not cancel a Sun NXT subscription or bundled telecom plan.
  Category `streaming`, `play_store: true`.
- **`de.rtli.tvnow` (`RTL+`)** — 2 active
  ([DYON 2K Android TV:44](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/dyon-2k-android-tv/debloat.txt#L44),
  [Philips 65PUS9435:96](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65pus9435/debloat.txt#L96)),
  0 commented, 0 note across **2 unique profiles** (2 total lines; DYON Android TV
  11, Philips Android TV 12; 0 unindexed mentions). The exact
  [RTL+ Play listing](https://play.google.com/store/apps/details?id=de.rtli.tvnow)
  and [plus.rtl.de](https://plus.rtl.de/) establish RTL interactive GmbH's optional
  German streaming and live TV app (formerly TVNOW) supporting Android TV / Google
  TV. Disabling does not cancel an RTL+ subscription or bundled partner plan.
  Category `streaming`, `play_store: true`.

## Held exact identities (3)

- **`com.smartdevice.recommendation`** — 20 active, 1 commented
  ([SHARP 32GF3265E:38](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sharp-32gf3265e/debloat.txt#L38)),
  4 note
  ([Noblex DR55X9500:16](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/noblex-dr55x9500/debloat.txt#L16),
  [SHARP 2T-C43GH3000X:21](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sharp-2t-c43gh3000x/debloat.txt#L21),
  [Skyworth SWTV-21AE:11](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/skyworth-swtv-21ae/debloat.txt#L11),
  [Tornado 65UA1400E:23](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tornado-65ua1400e/debloat.txt#L23))
  across **24 unique profiles** (25 total catalog lines; 12 brands across Android TV
  10/11/14 and Google TV 11/14; 0 unindexed exact-ID mentions). No Skyworth / Coocaa
  primary manifest, Play listing or vendor documentation establishes exported
  services, launcher/notification callers or cross-firmware isolation. Upstream
  profiles describe recommendation rows, DailyPlay/Coocaa channels, Sensors Data
  analytics, mail notifications
  ([SAMPO OLED 55ZW8212:44](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sampo-oled-55zw8212/debloat.txt#L44)),
  and factory- or pre-debloat-disabled states on some units (absent on
  `tornado-65ua1400e:23` unit 2). Hold until `2027-01-17` or earlier on
  material new primary evidence.
- **`com.tcl.interactive`** — 20 active, 2 commented
  ([TCL 55Q6CX1:41](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q6cx1/debloat.txt#L41),
  [TCL Q7C Google TV:206](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L206)),
  11 note across **28 unique TCL profiles** (33 total catalog lines; Android TV 12
  and Google TV 12/14; 0 unindexed exact-ID mentions). No TCL primary manifest, Play
  listing or vendor documentation establishes safe cross-firmware isolation.
  Upstream profiles explicitly document firmware-specific breakage and error loops:
  `com.tcl.tv` binds `tcl_tias_tbrowser` for the Source/HbbTV overlay
  ([TCL G08 EU Android 12:97–99](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g08-eu-android12/debloat.txt#L97-L99),
  [TCL 55Q6CX1:41](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q6cx1/debloat.txt#L41)),
  disabling breaks the remote Source/Input key on `tcl-g08-eu-android12`
  ([TCL 55Q7D Pro:41–43](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q7d-pro-google-tv/debloat.txt#L41-L43),
  [TCL Q7C Google TV:206–207](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L206-L207))
  and causes `vendor.tcl.tvinput.extend-service` / `com.tcl.tbrowser` NPE spam at
  ~10 Hz, and
  [TCL 55P7K:15–16](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55p7k/debloat.txt#L15-L16)
  and
  [TCL 55P7K:52–53](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55p7k/debloat.txt#L52-L53)
  required re-enabling it on a TCL 43T69C for Live TV's Up-key info panel. Hold
  until `2027-01-17` or earlier on material new primary evidence.
- **`org.droidtv.gel`** — 20 active, 1 commented
  ([Philips 55OLED820:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled820/debloat.txt#L59)),
  3 note
  ([Philips 50PUS8517:259](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L259),
  [Philips 55PUS7503:50](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55pus7503/debloat.txt#L50),
  [Philips 75PUS8505:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-75pus8505/debloat.txt#L59))
  across **21 unique Philips profiles** (24 total catalog lines, plus 1 unindexed
  exact-ID mention at
  [Philips 55PUS7503:75](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55pus7503/debloat.txt#L75)
  and 16 shorthand `gel` mentions across 8 Philips profiles; Android TV
  7.1.2/8.0/11/12/14 and Google TV 12/14). No TP Vision / Philips primary manifest,
  Play listing or vendor documentation establishes exported services, callers or
  cross-firmware isolation. Upstream profiles document that `org.droidtv.gel` (TP
  Vision metrics `GatheringService`) runs inside
  `android:process="org.droidtv.candeebug"` (held 2026-12-17) and shares its cache
  provider
  ([Philips 50PUS8517:259–263](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L259-L263),
  [Philips Google TV TA7:95](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-google-tv-ta7/debloat.txt#L95)),
  with 464 alarms in 44 h noted on `philips-55oled820:59`. Hold alongside
  `org.droidtv.candeebug` until `2027-01-17` or earlier on material new primary
  evidence.

## Review and validation scope

All 184 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all six accepted
entries (103 reviewed fixture entries total). Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged; the
imported CleanYourTV snapshot stays unreviewed and non-actionable with all MIT
notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.dazn`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,796 to
1,787 (`120` curated, `20` current-pin holds). Next useful unreviewed candidates
include system leads `tv.anoki.acr.controller`, `com.amazon.dp.logger`,
`com.amazon.tmm.tutorial`, and `com.smartdevice.aftersale`, plus consumer
installed-app gaps such as `dw.com.androidtv.live`, `com.discoveryplus.tv.android`,
`com.vimeo.android.videoapp`, and `com.foxsports.videogo`.
