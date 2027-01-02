# Optimize catalog review — 2026-12-30

Fourteen previously unreviewed exact package IDs assessed: **accepted 6 (optional Caution), held 8**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-reviewed-optimize-catalog-two-1`)
started at `648895a87c1feab75eb02927b8fa1abd2301dc24`. No open catalog PR or
competing active catalog work was found; sole ownership is recorded in the durable
task manifest. Free space measured at start: 30 GiB on `/System/Volumes/Data`;
clean 49 MiB checkout with no local `node_modules` or native Rust targets present.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/Play Store/RuStore evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all fourteen dispositions,
including the reviewer's precision refinements: correcting `de.prosiebensat1digital.seventv`
regional Play Store availability to primarily Germany (distinct from Joyn Austria
`com.zappntv`), naming `ca.bellmedia.cravetv` as `Crave (Google Play)` (`play_store: true`,
distinct from `ca.bellmedia.crave` while noting Fire TV has no Play Store and stays
`not_supported`), accepting `ru.more.play` (`Okko`) as Disable-only (`play_store: false`,
`defunct` unset) based on its live first-party RuStore listing while disclosing Sber
StarOS (`ru.sberdevices.services`) boot re-enabling, reconciling `note profiles (note lines)`
counts for `com.sony.dtv.b2b.hotelmode` (`7 / 8`), `com.tcl.gallery` (`22 / 30`), and
`com.tcl.hearaid` (`12 / 13`), and recording the unreviewed telemetry fixture reference
at `v2/mobile/src/lib/demo-mock.ts:727` for held `com.sony.dtv.demomode`.

## Accepted optional Caution entries (6)

Per the active scheduled batch rules, all six exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). Five have
verified live Android TV Play Store listings (`play_store: true`), allowing the
UI's existing explicit Uninstall option alongside Disable (Disable suggestions,
not Disable-only controls); `ru.more.play` sets `play_store: false`
(Disable-only, `defunct` unset) because current Play Store distribution on
Android TV is not confirmed on primary sources (primary binding is through live
RuStore). No Safe verdict, default action, source-profile matching or
model/firmware/hardware certification is added.

- **`it.mediaset.infinitytv` (`Mediaset Infinity Italia TV`)** — 1 active
  ([OK. AI Pont Ikebukuro:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/ok-ai-pont-ikebukuro/debloat.txt#L59)),
  3 commented
  ([TCL Q7C Google TV:226](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L226),
  [TIM TIMVISION Box DWT765TI:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-dwt765ti/debloat.txt#L67),
  [TIM TIMVISION Box UZW4010TIM:104](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tim-timvision-box-uzw4010tim/debloat.txt#L104)),
  0 note across **4 unique profiles** (OK., TCL, TIM; Android TV 8.0/11, Google TV
  14; 4 total lines; 0 unindexed exact-ID hits). The exact
  [Mediaset Infinity Italia TV Play Store listing](https://play.google.com/store/apps/details?id=it.mediaset.infinitytv)
  (RTI S.p.A. / Mediaset) and [mediasetinfinity.mediaset.it](https://www.mediasetinfinity.mediaset.it/)
  establish Mediaset's standalone Android TV streaming app (distinct from mobile
  `com.mediaset.infinity`). Disabling does not cancel an Infinity+ subscription or
  delete a Mediaset Infinity account; regional Play Store availability (Italy)
  still applies. Category `streaming`, `play_store: true`.
- **`ca.bellmedia.cravetv` (`Crave (Google Play)`)** — 1 active
  ([TCL 43S450F-CA:67](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43s450f-ca/debloat.txt#L67)),
  2 commented
  ([Bell Fibe TV VIP7802:93](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/bell-fibe-tv-vip7802/debloat.txt#L93),
  [XGIMI Vibe One:68](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xgimi-vibe-one/debloat.txt#L68)),
  0 note across **3 unique profiles** (Bell Canada, TCL, XGIMI; Android TV 11,
  Fire OS 8.1.8.5 / Android 11, Google TV 11; 3 total lines; 0 unindexed exact-ID
  hits, plus 2 `tv.json` prose mentions and 1 `debloat.txt` prose mention). The
  exact [Crave Play Store listing](https://play.google.com/store/apps/details?id=ca.bellmedia.cravetv)
  (Bell Media Inc.), [crave.ca](https://www.crave.ca/) and
  [bellmedia.ca](https://www.bellmedia.ca/) establish Bell Media's live unified
  Android and Android TV Play Store package (distinct from `ca.bellmedia.crave`
  already in `common.json` with `play_store: false`). Disabling does not cancel a
  Crave, STARZ or Bell TV subscription or delete an account; regional Play Store
  availability (Canada) applies, Fire TV has no Play Store and Fire TV stays
  `not_supported` in `device-support.json`. Category `streaming`, `play_store: true`.
- **`de.prosiebensat1digital.seventv` (`Joyn`)** — 1 active
  ([Philips 65PUS9435:95](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65pus9435/debloat.txt#L95)),
  2 commented
  ([TCL 75P8K:98](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-75p8k/debloat.txt#L98),
  [TCL Q7C Google TV:171](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L171)),
  2 note
  ([Philips 50PUS8517:99](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L99),
  [Philips 65OLED706:144](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-65oled706/debloat.txt#L144))
  across **5 unique profiles** (Philips, TCL; Android TV 11/12, Google TV 12/14;
  5 total lines; 0 unindexed exact-ID hits, plus 1 `tv.json` and 9 `debloat.txt`
  prose mentions). The exact
  [Joyn Play Store listing](https://play.google.com/store/apps/details?id=de.prosiebensat1digital.seventv)
  (ProSiebenSat.1 Digital GmbH / Joyn), [joyn.de](https://www.joyn.de/) and
  [prosiebensat1.com](https://www.prosiebensat1.com/) establish Joyn's German
  live TV and on-demand streaming app (formerly 7TV, distinct from Joyn Austria
  `com.zappntv`). Some preinstalled builds ship a v0.1 stub that links to Play
  Store; full builds may also supply Joyn home screen rows. Disabling does not
  cancel a Joyn+ subscription or delete a Joyn account; regional Play Store
  availability (primarily Germany) applies. Category `streaming`, `play_store: true`.
- **`com.curiosity.curiositystream.androidtv` (`Curiosity Stream (TV)`)** — 1
  active
  ([TCL 50EP680:96](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L96)),
  1 commented
  ([Sony BRAVIA 4K VH2:82](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh2/debloat.txt#L82)),
  0 note across **2 unique profiles** (Sony, TCL; Android TV 11, Google TV 12;
  2 total lines; 0 unindexed exact-ID hits). The exact
  [Curiosity Stream (TV) Play Store listing](https://play.google.com/store/apps/details?id=com.curiosity.curiositystream.androidtv)
  (CuriosityStream Inc.) and [curiositystream.com](https://curiositystream.com/)
  establish CuriosityStream's standalone Android TV documentary streaming client
  (distinct from mobile `com.curiosity.curiositystream`). Disabling does not
  cancel a Curiosity Stream subscription or delete account watchlists or history.
  Category `streaming`, `play_store: true`.
- **`au.com.ninenow.ctv` (`9Now`)** — 1 active
  ([Sony BRAVIA 4K VH21:109](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21/debloat.txt#L109)),
  1 commented
  ([Sony KD-65X82L:125](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-65x82l/debloat.txt#L125)),
  0 note across **2 unique profiles** (Sony; Google TV 12; 2 total lines; 0
  unindexed exact-ID hits, 1 `debloat.txt` prose mention). The exact
  [9Now Play Store listing](https://play.google.com/store/apps/details?id=au.com.ninenow.ctv)
  (Nine Network Australia Pty Ltd) and [9now.com.au](https://www.9now.com.au/)
  establish Nine Network's standalone Australian live TV and catch-up streaming
  app for Android TV. Disabling does not delete a Nine account or cross-device
  watch history; regional Play Store availability (Australia) applies. Category
  `streaming`, `play_store: true`.
- **`ru.more.play` (`Okko`)** — 3 active
  ([Sber Salute TV PB766:55](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sber-salute-tv-pb766/debloat.txt#L55),
  [Vityas HiTV 50 M7332:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/vityas-hitv-50-m7332/debloat.txt#L42),
  [Xiaomi TV A43 2025:40](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-tv-a43-2025/debloat.txt#L40)),
  0 commented, 1 note profile (1 note line:
  [Sber Salute TV PB766:15](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sber-salute-tv-pb766/debloat.txt#L15))
  across **3 unique profiles** (Sber, Vityas, Xiaomi; Android TV 11, Google TV 11,
  StarOS 1.103 / Android 11; 4 total lines; 0 unindexed exact-ID hits, plus 2
  prose mentions). The live official
  [RuStore listing](https://www.rustore.ru/catalog/app/ru.more.play) (Okko LLC /
  ООО «Окко») and [okko.tv](https://okko.tv/) directly bind exact package ID
  `ru.more.play` to Okko (distinct from `ru.okko.android` and `tv.okko.androidtv`),
  resolving the upstream "More Play" gloss on `vityas-hitv-50-m7332:42`. Enters
  with **`play_store: false`** (Disable-only, `defunct` unset) because current
  Play Store distribution on Android TV is unverified for `ru.more.play`.
  Disabling does not cancel an Okko subscription or delete an account; on Sber
  StarOS firmware (`ru.sberdevices.services`), the TV may re-enable or re-install
  `ru.more.play` after reboot. Category `streaming`, `play_store: false`.

## Held exact identities (8)

- **`com.sony.dtv.b2b.hotelmode`** — 17 active, 2 commented, 7 note profiles (8
  note lines) across **23 unique Sony profiles** (27 total catalog lines; Android
  TV 7.0–12, Google TV 10/12, Android 12 no Play Store; 0 unindexed exact-ID
  hits). Multiple upstream Sony profiles explicitly warn that
  `com.android.tv.settings` (`MainFragment`) reads its `hotelsettings` /
  `hotel_mode` provider and Settings goes blank without it
  ([Sony KDL-55W805C:19](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kdl-55w805c/debloat.txt#L19),
  [Sony KDL-43W950D:17](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kdl-43w950d/debloat.txt#L17),
  [Sony KDL-43W800D:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kdl-43w800d/debloat.txt#L66),
  [Sony KD-55X8000C:22,71](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-55x8000c/debloat.txt#L22)),
  and newer models record `PERSISTENT` process survival across reboots
  ([Sony X9000H CN:30,75](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-x9000h-cn/debloat.txt#L30),
  [Sony XR-65X90J CN:33,79](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-xr-65x90j-cn/debloat.txt#L33)).
  No Play Store listing or primary Sony cross-firmware dependency/recovery
  contract exists; firmware-specific scope cannot be enforced in `common.json`.
  Hold until `2027-01-29` or earlier on material new primary evidence.
- **`com.sony.dtv.demomode`** — 17 active, 0 commented, 0 note across **17 unique
  Sony profiles** (17 total catalog lines; Android TV 7.0/9; 0 unindexed exact-ID
  hits). Official Sony support documents turning Retail/Demo mode off natively in
  TV Settings (`Retail mode settings`), not ADB disabling of
  `com.sony.dtv.demomode`; no Play Store listing or primary Sony
  manifest/dependency/recovery contract exists. Note `com.sony.dtv.demomode` is
  referenced as an unreviewed telemetry fixture in
  `v2/mobile/src/lib/demo-mock.ts:727` (`seedUnreviewedApps()`), which remains
  accurate while held. Hold until `2027-01-29` or earlier on material new primary
  evidence.
- **`com.tcl.gallery`** — 17 active, 7 commented, 22 note profiles (30 note
  lines) across **44 unique TCL profiles** (including `semp-tcl-50p8m`; 54 total
  catalog lines; Android TV 9/11, Google TV 11/14; 0 unindexed exact-ID hits).
  Upstream profiles document firmware-dependent `TV_INPUT_HARDWARE` grants
  ([TCL G03 Google TV:83,125,302](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g03-google-tv/debloat.txt#L125)),
  explicit permission-scan safety refusal
  ([TCL BeyondTV4 UK:12](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv4-uk/debloat.txt#L12)),
  USB photo viewing
  ([TCL BeyondTV2 Android 11:125](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-beyondtv2-android-11/debloat.txt#L125)),
  and TCL built-in screensaver ownership
  ([TCL 55Q7D Pro Google TV:102](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55q7d-pro-google-tv/debloat.txt#L102)).
  No Play Store listing or primary TCL exact-ID dependency/recovery contract
  exists; firmware-specific scope cannot be enforced in `common.json`. Hold until
  `2027-01-29` or earlier on material new primary evidence.
- **`com.tcl.gamebar`** — 17 active, 16 commented, 8 note profiles (8 note lines)
  across **38 unique FFalcon/TCL profiles** (41 total catalog lines; Android
  11/14, Android TV 12, Google TV 11/12/14; 0 unindexed exact-ID hits). Nearly
  half of observed profiles keep or comment it out for HDMI console Game Mode /
  VRR / ALLM overlay
  ([TCL 43C645:94](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43c645/debloat.txt#L94),
  [TCL 65C735:116](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c735/debloat.txt#L116),
  [TCL 65QM8L Google TV:88](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65qm8l-google-tv/debloat.txt#L88),
  [TCL G08 AU Android 14:53](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g08-au-android14/debloat.txt#L53)).
  No Play Store listing or primary TCL exact-ID contract separates the HUD
  overlay from HDMI gaming controls across firmware. Hold until `2027-01-29` or
  earlier on material new primary evidence.
- **`com.tcl.hearaid`** — 17 active, 5 commented, 12 note profiles (13 note
  lines) across **29 unique TCL profiles** (35 total catalog lines; Android 14,
  Android TV 11/12, Google TV 11/12/14; 0 unindexed exact-ID hits). Upstream
  profiles describe it as an accessibility / hearing-aid / hearing-test /
  audio-adaptation service linked to sound settings and TCL wireless speakers
  ([TCL 55P8LS:17](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55p8ls/debloat.txt#L17),
  [TCL C755 Google TV:13](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-c755-google-tv/debloat.txt#L13),
  [TCL C635:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-c635/debloat.txt#L66),
  [TCL Q7C Google TV:92](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L92)).
  Accessibility and system audio routing packages require strict primary
  dependency/recovery proof; no Play Store listing or primary TCL exact-ID
  contract exists. Hold until `2027-01-29` or earlier on material new primary
  evidence.
- **`com.emotn.browser`** — 2 active
  ([Xiaomi MiTV MFTR0:39](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-mftr0/debloat.txt#L39),
  [Xiaomi MiTV MFTR0 Android 14:54](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-mftr0-android14/debloat.txt#L54)),
  0 commented, 0 note across **2 unique Xiaomi profiles** (HyperOS TV 2 / Android
  11 CN, HyperOS TV 3 / Android 14 CN; 2 total lines; 0 unindexed exact-ID hits).
  Bounded primary search on `play.google.com` and `emotn.com` found no live Play
  Store listing and no primary `emotn.com` document directly binding exact
  package ID string `com.emotn.browser` (only third-party software mirrors). Hold
  until `2027-01-29` or earlier on material new primary evidence.
- **`com.tencent.qqmusictv`** — 3 active
  ([FFalcon R34A0 CN:48](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/ffalcon-r34a0-cn/debloat.txt#L48),
  [Sony KD-55X8000C:35](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-55x8000c/debloat.txt#L35),
  [XGIMI Z9X China:65](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xgimi-z9x-china/debloat.txt#L65)),
  0 commented, 1 note
  ([Philips 50PUF7099 T3:79](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50puf7099-t3/debloat.txt#L79))
  across **4 unique profiles** (FFalcon, Philips, Sony, XGIMI; Android 5.1.1,
  Android TV 7.0/9, Android 12; 4 total lines; 0 unindexed exact-ID hits; distinct
  from `com.sony.dtv.qq` and `com.tencent.qqmusicjimisdk`). Bounded primary
  search on `play.google.com`, `y.qq.com`, `qq.com` and `tencent.com` found no
  live Play Store listing and no primary Tencent/QQ Music document directly
  binding exact package ID string `com.tencent.qqmusictv` (only third-party APK
  mirrors). Hold until `2027-01-29` or earlier on material new primary evidence.
- **`com.peacock.peacockfiretv`** — 2 active
  ([Amazon Fire TV Stick 4K 2018:123](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/amazon-fire-tv-stick-4k-2018/debloat.txt#L123),
  [Toshiba Fire TV AFTHA004:56](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/toshiba-fire-tv-aftha004/debloat.txt#L56)),
  0 commented, 0 note across **2 unique Fire TV profiles** (Amazon Fire TV,
  Toshiba; Fire OS 6.7.1.1 / Android 7.1, Fire OS 7 / Android 9; 2 total lines; 0
  unindexed exact-ID hits). Bounded primary search on `amazon.com`,
  `peacocktv.com` and `play.google.com` found no live Play Store listing and no
  primary Amazon Appstore or Peacock page directly binding exact package ID
  string `com.peacock.peacockfiretv` (only third-party APK mirrors). Android TV
  sibling `com.peacocktv.peacockandroid` is already curated in `common.json`, and
  Fire TV remains `not_supported` in `device-support.json`. Hold until
  `2027-01-29` or earlier on material new primary evidence.

## Review and validation scope

All 237 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all six accepted
entries (129 reviewed fixture entries total). Existing protected/caution,
last-HOME, setup/network, user-0, confirmation and async identity gates remain
unchanged; the imported CleanYourTV snapshot stays unreviewed and non-actionable
with all MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus
`OPTIMIZE_CATALOG_FOCUS=it.mediaset.infinitytv`) and attached to the PR; no
physical TV, hardware removal, native packaging, deployment or release work is
claimed. Raw pending queue moves from 1,741 to 1,727 (`148` curated, `52`
current-pin holds). Next useful unreviewed candidates include system leads
`com.xiaomo.tv.milegal`, `android.autoinstalls.config.xiaomi.amelie`,
`com.amazon.client.metrics.api`, `com.amazon.hybridadidservice`, and
`com.amazon.kso.blackbird`, plus consumer installed-app gaps such as
`com.discovery.dplay`, `br.com.claro.now.smarttvclient`, `tv.okko.androidtv`,
`tv.sweet.tvplayer`, and `com.rma.speedtesttv`.
