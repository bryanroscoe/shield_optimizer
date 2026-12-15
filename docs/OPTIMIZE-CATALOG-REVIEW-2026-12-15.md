# Optimize catalog review — 2026-12-15

Eight previously unreviewed exact package IDs assessed: **accepted 4 (optional Caution), held 4**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-optimize-catalog-4`) started at
`30873a7b2aa8ced75a29069abf607d6fbc8c757f`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 37 GiB (parent recorded 36 GiB); checkout: 43 MiB.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`) independently verified
repository absence, exact CleanYourTV observations and counts, primary
developer/vendor/AOSP/Google Play evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all eight
dispositions, including the reviewer's refinement setting `play_store: false`
(Disable-only) on `com.mobisystems.office`, citation/line-count clarifications
on the held TCL packages and wording polish on `au.net.abc.iview`.

## Accepted optional Caution entries (4)

All four exact IDs enter `v2/crates/core/data/app-lists/common.json` as optional
**Disable suggestions** (`risk: medium` → Caution, `method: disable`,
`review: true`, `default_optimize: false`, `default_restore: false`, initial
Keep). Three entries (`com.alphainventor.filemanager`, `au.net.abc.iview`,
`com.ionitech.airscreen`) have `play_store: true`, which allows the UI's
existing explicit Uninstall option alongside Disable (Disable suggestions, not
Disable-only controls). `com.mobisystems.office` intentionally sets
`play_store: false` (Disable-only) because its Google Play listing targets
mobile/tablet rather than native Android TV Leanback and all sightings are on
Android 11/14 projectors where Play reinstallability is not guaranteed. No Safe
verdict, default action, source-profile matching or model/firmware/hardware
certification is added.

- **`com.alphainventor.filemanager` (`File Manager +`)** — 4 active
  ([AiPro4K:68](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/aipro4k/debloat.txt#L68),
  [RCA Lasalle:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/rca-2k-android-tv-lasalle/debloat.txt#L52),
  [Sony KDL-43W950D:138](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kdl-43w950d/debloat.txt#L138),
  [TCL G06 Indonesia:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g06-google-tv-indonesia/debloat.txt#L66)),
  0 commented, 1 note
  ([Karbonn SWTV-20AE:119](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/karbonn-swtv-20ae/debloat.txt#L119),
  kept by owner) across **5 unique profiles** (5 total lines; Android TV
  8.0.0/10/11/14 and Google TV 11 across AiPro4K, Karbonn, RCA, Sony, TCL). The
  exact [File Manager + Play listing](https://play.google.com/store/apps/details?id=com.alphainventor.filemanager)
  and [alphainventor.com](https://www.alphainventor.com) establish AlphaInventor's
  optional file manager with Android TV support (internal storage, USB drives,
  SD cards, SMB/FTP/NAS shares, cloud storage, APK/app management and built-in
  viewers), distinct from Android's system Files/DocumentsUI. Note that upstream
  `tcl-g06-google-tv-indonesia:66` mislabels it `# File Commander` (MobiSystems'
  `com.mobisystems.fileman`); primary evidence confirms `com.alphainventor.filemanager`
  is File Manager +. `play_store: true`.
- **`com.mobisystems.office` (`MobiOffice`)** — 4 active
  ([HOTACK L018:37](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hotack-l018/debloat.txt#L37),
  [Magcubic HY300 Pro:22](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/magcubic-hy300-pro/debloat.txt#L22),
  [Nonete H726:49](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nonete-portable-projector-h726/debloat.txt#L49),
  [Portronics Beem 470:63](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/portronics-beem-470/debloat.txt#L63)),
  1 commented
  ([Magcubic HY300 Pro+:91](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/magcubic-hy300-pro-plus/debloat.txt#L91)),
  0 note across **5 unique profiles** (5 total lines; Android 11 and Android 14
  projectors across HOTACK, Magcubic, Nonete, Portronics). The exact
  [MobiOffice Play listing](https://play.google.com/store/apps/details?id=com.mobisystems.office)
  and [mobisystems.com](https://mobisystems.com) establish MobiSystems'
  optional office/PDF productivity suite (formerly OfficeSuite: Word, Excel,
  PowerPoint and PDF). Upstream `magcubic-hy300-pro-plus` lines 45–47 and 91
  explain that nothing on that firmware handled TV passthrough URIs as a TV app,
  so generic `ACTION_VIEW` resolved to OfficeSuite incidentally while hardware
  inputs use `com.softwinner.awsource` / `com.softwinner.awlivetv`. Per
  independent reviewer refinement, `play_store: false` (Disable-only) because
  `com.mobisystems.office` is not natively Leanback-distributed for Android TV
  and projector Play availability is not guaranteed; disabling does not cancel a
  MobiOffice subscription.
- **`au.net.abc.iview` (`ABC iview`)** — 3 active
  ([Hitachi 65QLEDSM20:50](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-65qledsm20/debloat.txt#L50),
  [Kogan GTVU65KG:45](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kogan-gtvu65kg/debloat.txt#L45),
  [Sony BRAVIA 4K VH21:110](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21/debloat.txt#L110)),
  1 commented
  ([Sony KD-65X82L:126](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-65x82l/debloat.txt#L126)),
  0 note across **4 unique profiles** (4 total lines; Android TV 11, Google TV
  12/14 across Hitachi, Kogan and multi-region Sony AU/IN/US profiles carrying
  Australian catch-up apps). The exact
  [ABC iview Play listing](https://play.google.com/store/apps/details?id=au.net.abc.iview),
  [iview.abc.net.au](https://iview.abc.net.au) and
  [ABC iview Help Centre](https://help.abc.net.au/hc/en-us/articles/8551767121807-What-devices-and-TVs-can-log-in-to-ABC-iview)
  establish the official Australian Broadcasting Corporation Android TV / Google
  TV app for on-demand shows, movies and live ABC channels. Disabling stops
  ABC iview playback and any dedicated shortcut or remote button; Australian
  regional availability on Google Play and in-app still applies. `play_store: true`.
- **`com.ionitech.airscreen` (`AirScreen`)** — 3 active
  ([Grundig Kunyang:56](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/grundig-kunyang/debloat.txt#L56),
  [Super General CVTE T972:44](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/super-general-cvte-t972/debloat.txt#L44),
  [TIM TIMVISION Box:74](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L74)),
  1 commented
  ([TCL UnionTV Latin America:204](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-uniontv-latin-america/debloat.txt#L204)),
  2 note
  ([Skyworth SWTV-24NA:49](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/skyworth-swtv-24na-4k-nf/debloat.txt#L49),
  [TCL 50P615:35](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50p615/debloat.txt#L35))
  across **6 unique profiles** (6 total lines; Android 9, Android TV
  8.0/9/11/14, Google TV 14 across Grundig, Skyworth, Super General, TCL, TIM).
  The exact [AirScreen Play listing](https://play.google.com/store/apps/details?id=com.ionitech.airscreen)
  and [airscreen.app](https://airscreen.app) establish Ionitech's optional
  third-party wireless receiver for AirPlay, Cast, Miracast and DLNA (distinct
  from built-in Google Cast `com.google.android.apps.mediashell` and OEM
  Miracast receivers). Copy warns to keep it if anyone mirrors or casts via
  AirScreen (especially from iPhone/iPad/Mac) and notes disabling does not
  cancel an AirScreen Pro subscription. `play_store: true`.

## Held exact identities (4)

- **`com.tcl.UpdatePeripheral`** — 21 active, 6 commented, 11 note profiles
  (13 note lines) across **35 unique profiles** (40 total lines; FFalcon and TCL
  across Android 14, Android TV 9/11/12, Google TV 11/12/14). No public TCL
  primary manifest, Play listing or vendor documentation establishes exported
  services, permissions or safe cross-firmware isolation. Upstream observations
  conflict between a soundbar/speaker firmware updater (kept on shared lists
  preserving updaters, e.g.
  [TCL 55P7K:83](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55p7k/debloat.txt#L83)),
  a remote/dongle firmware update receiver
  ([TCL 55Q7D Pro:69](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q7d-pro-google-tv/debloat.txt#L69),
  [TCL 65C735:116](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c735/debloat.txt#L116),
  [TCL BeyondTV2 LA:65](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv2-latin-america/debloat.txt#L65))
  and a boot-time peripheral updater with unclear purpose
  ([TCL 55C715:49](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55c715/debloat.txt#L49)).
  Hold until `2027-01-14` or earlier on material new primary evidence.
- **`com.tcl.android.webview`** — 21 active, 7 commented, 6 note profiles
  (8 note lines) across **31 unique profiles** (36 total lines; TCL across
  Android TV 9/11/12, Google TV 11/12/14 and Google TV launcher on Android TV
  11). Pinned AOSP source
  ([`config_webview_packages.xml`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/core/res/res/xml/config_webview_packages.xml),
  [`WebViewUpdateService.java`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/services/core/java/com/android/server/webkit/WebViewUpdateService.java))
  establishes that Android selects and validates the active system WebView
  provider per OEM overlay (`dumpsys webviewupdate`). Multiple upstream
  profiles explicitly warn to check `dumpsys webviewupdate` first
  ([TCL 55S450G:95](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55s450g/debloat.txt#L95),
  [TCL 55Q6CX1:64–66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q6cx1/debloat.txt#L64-L66),
  [TCL BeyondTV2 LA:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv2-latin-america/debloat.txt#L66)).
  Because static `common.json` cannot enforce active WebView provider checks,
  hold until `2027-01-14` or earlier on material new primary evidence.
- **`com.jio.media.stb.ondemand`** — 9 active, 2 commented, 1 note across **11
  catalog-indexed unique profiles** (12 catalog lines; Android TV
  8.0.0/10/11/14, Google TV 12/14, Fire OS 7 / Android 9 across BenQ, Hisense,
  Impex, Nokia, OnePlus, Sony, Toshiba, Xiaomi) plus 1 extra raw upstream note
  in [Jio STB C200A:28](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/jio-stb-c200a/debloat.txt#L28)
  referencing `.patchwall` alongside load-bearing Jio STB packages. No live
  primary Google Play Store listing exists for this exact ID, upstream labels
  conflict across JioCinema / JioTV / Jio set-top on-demand / JioHotstar, and
  post-2025 JioHotstar consolidation identity, Play reinstallability and
  operator-STB isolation remain unverified. Hold until `2027-01-14` or earlier
  on material new primary evidence.
- **`com.mxtech.videoplayer.television`** — 4 active, 2 commented, 1 note
  across **6 unique profiles** (7 total lines; Android TV 11, Google TV 12/14
  across Acer, Redmi, Vu, Xiaomi), including
  [Xiaomi MiTV-AXSO2 Android 11:88](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axso2-android11/debloat.txt#L88)
  noting installation by the firmware updater in February 2025 alongside
  `com.mxtech.videoplayer.ad`. No live primary Google Play Store listing exists
  for this exact ID following Amazon's acquisition and consolidation of MX
  Player, so exact-ID lifecycle and Play reinstallability remain unverified from
  primary developer/Play sources. Hold until `2027-01-14` or earlier on material
  new primary evidence.

## Review and validation scope

All 131 prior ledger entries remain untouched; unchanged old-pin holds
resurfaced in the raw queue were not re-reviewed. Synchronized
`v2/src/lib/demo-apps.json` and `v2/tests/fixtures/reviewed-optimize-packages.json`
cover all four accepted entries (56 reviewed fixture entries total), and
`v2/tests/optimize-plan.mjs` explicitly verifies `play_store: false`
Disable-only handling for `com.mobisystems.office`. Existing protected/caution,
last-HOME, setup/network, user-0, confirmation and async identity gates remain
unchanged; the imported CleanYourTV snapshot stays unreviewed and non-actionable
with all MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.alphainventor.filemanager`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,819 to
1,811. Next useful unreviewed candidates include `org.droidtv.candeebug`,
`com.android.hotspot2.osulogin`, and consumer installed-app gaps such as
`com.internet.tvbrowser`, `com.apowersoft.mirror.tv`, `com.graymatrix.did`,
and `com.instagram.airwave`.
