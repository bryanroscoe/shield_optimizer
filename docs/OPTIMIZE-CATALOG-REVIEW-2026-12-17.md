# Optimize catalog review — 2026-12-17

Eight previously unreviewed exact package IDs assessed: **accepted 5 (optional Caution), held 3**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-optimize-catalog-batch-2`) started at
`d216ae96ae3fa6b56acb0ce44feced1acc82a7d1`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space measured at start: 41 GiB on `/System/Volumes/Data`;
checkout: 45 MiB; durable task root: 191 MiB.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`, `executedModel: gemini-4-neon-high`)
independently verified repository absence, exact CleanYourTV observations and counts,
primary developer/vendor/AOSP/Google Play evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all eight dispositions,
including the reviewer's refinements locking `com.internet.tvbrowser` to
`Browser (browser-app.com)` with in-app subscription and app-settings wording,
clarifying `com.graymatrix.did`'s Live TV guide (`TvInputService`) copy and 21-line
ledger links, tightening `com.mercadolibre.android.mplay_tv`'s Meli+ non-cancellation
copy, adding the official Meta Newsroom URL and regional/device Play availability note
for `com.instagram.airwave`, noting dedicated shortcut and variant distinctions for
`com.tencent.qqlivei18n`, citing `philips-75pus8505:60-64` and shorthand counts on
`org.droidtv.candeebug`, and recording the unindexed shorthand mention `hotspot2.osulogin`
at `tcl-g03-google-tv:269`.

## Accepted optional Caution entries (5)

Per the active scheduled batch rules, all five exact IDs enter
`v2/crates/core/data/app-lists/common.json` as optional **Disable suggestions**
(`risk: medium` → Caution, `method: disable`, `review: true`,
`default_optimize: false`, `default_restore: false`, initial Keep). All five have
verified live Android TV / Google TV Google Play listings (`play_store: true`),
allowing the UI's existing explicit Uninstall option alongside Disable (Disable
suggestions, not Disable-only controls). No Safe verdict, default action,
source-profile matching or model/firmware/hardware certification is added.

- **`com.internet.tvbrowser` (`Browser (browser-app.com)`)** — 4 active
  ([AiPro4K:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/aipro4k/debloat.txt#L64),
  [Karbonn SWTV-20AE:70](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/karbonn-swtv-20ae/debloat.txt#L70),
  [TCL 32L5A:21](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32l5a/debloat.txt#L21),
  [TCL 43P615:95](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43p615/debloat.txt#L95)),
  0 commented, 2 note
  ([Skyworth SWTV-24AE-4K-NF:50](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/skyworth-swtv-24ae-4k-nf/debloat.txt#L50)
  kept by owner,
  [Tesla Q55E655GUS:25](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tesla-q55e655gus/debloat.txt#L25)
  re-enabled because owner uses it) across **6 unique profiles** (6 total lines;
  Android TV 10/11/14 and Google TV 14 across AiPro4K, Karbonn, Skyworth, TCL,
  Tesla; 0 unindexed mentions). The exact
  [Browser Play listing](https://play.google.com/store/apps/details?id=com.internet.tvbrowser)
  and [browser-app.com](https://browser-app.com/) establish an optional Android TV
  remote-navigated web browser with pop-up/redirect blocking, cookie banner hider,
  incognito mode, PIN-protected bookmarks and optional in-app purchases/upgrades —
  distinct from Android System WebView, TCL BrowseHere (`com.tcl.browser`), and
  `tvbrowser.app`. Category `utilities`, `play_store: true`.
- **`com.graymatrix.did` (`ZEE5`)** — 3 active
  ([Impex evoQ 4K:69](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/impex-evoq-4k/debloat.txt#L69),
  [Xiaomi MiTV-AXFR1:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axfr1/debloat.txt#L58),
  [Xiaomi MiTV-MOOR2:156](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-moor2/debloat.txt#L156)),
  7 commented
  ([Hisense HiSmart 2K ATV4:59](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-hismart-2k-atv4-hamamatsucho/debloat.txt#L59)
  noting its `TvInputService` for its own channels,
  [Sony BRAVIA VU2:81](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-vu2/debloat.txt#L81),
  [TCL 65C725:79](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c725/debloat.txt#L79),
  [TCL G09 Google TV:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g09-google-tv/debloat.txt#L66),
  [Xiaomi MiTV-AXFR2:63](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axfr2/debloat.txt#L63),
  [Xiaomi MiTV-AXSO1:52](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axso1/debloat.txt#L52),
  [Xiaomi MiTV4I Magnolia:62](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv4i-magnolia/debloat.txt#L62)),
  and 8 note profiles (11 note lines, including
  [TCL G09 Google TV:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g09-google-tv/debloat.txt#L64)
  clarifying it is ZEE5 rather than analytics,
  [Xiaomi MiTV-AXSO2:25](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axso2/debloat.txt#L25)
  distinguishing it from legacy OEM stub `com.zee5.xiaomiTV`, and
  [TCL 50EP680:15](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50ep680/debloat.txt#L15) /
  [TCL 65EP640:19](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65ep640/debloat.txt#L19)
  noting factory-disabled builds) across **16 unique profiles** (21 total lines;
  Android TV 9/10/11/14 and Google TV 11/12/14 across Haier, Hisense, Impex,
  Karbonn, Sony, TCL, Xiaomi; 0 unindexed mentions). The exact
  [ZEE5 Play listing](https://play.google.com/store/apps/details?id=com.graymatrix.did)
  and [zee5.com](https://www.zee5.com/) establish Z5X Global FZ LLC / Zee
  Entertainment Enterprises' optional South Asian streaming and live TV app.
  Consequence copy explicitly covers ZEE5 channels integrated into Android TV's
  Live TV guide (`TvInputService`), dedicated remote buttons/shortcuts, factory-disabled
  non-regional builds, and non-cancellation of ZEE5 subscriptions or bundled telecom
  plans. Category `streaming`, `play_store: true`.
- **`com.mercadolibre.android.mplay_tv` (`Mercado Play`)** — 3 active
  ([Hisense SmartTV 4K FFM Lushan:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-smarttv-4k-ffm-lushan/debloat.txt#L64),
  [Kalley R10G:82](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kalley-r10g/debloat.txt#L82),
  [TCL 65C7K Google TV:68](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c7k-google-tv/debloat.txt#L68)),
  3 commented
  ([RCA AI PONT:130](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/rca-ai-pont/debloat.txt#L130),
  [TCL 43S5K:192](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-43s5k/debloat.txt#L192),
  [TCL G07 Google TV:220](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g07-google-tv/debloat.txt#L220)),
  2 note
  ([Indurama Google TV 4K:53](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/indurama-google-tv-4k-ktc-hongkong/debloat.txt#L53)
  kept by owner,
  [Kalley R10G:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/kalley-r10g/debloat.txt#L42))
  across **7 unique profiles** (8 total lines; Android 14 and Google TV 11/12/14
  across Hisense, Indurama, Kalley, RCA, TCL; 0 unindexed mentions). The exact
  [Mercado Play Play listing](https://play.google.com/store/apps/details?id=com.mercadolibre.android.mplay_tv)
  and [play.mercadolibre.com](https://play.mercadolibre.com/) establish Mercado
  Libre's optional free ad-supported streaming app for Android TV / Google TV in
  Latin America. Disabling does not affect a Mercado Libre / Mercado Pago account
  or cancel any Meli+ subscription. Category `streaming`, `play_store: true`.
- **`com.instagram.airwave` (`Instagram for TV`)** — 3 active
  ([ASUS M1G:50](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/asus-m1g/debloat.txt#L50),
  [BenQ GV32:55](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/benq-gv32/debloat.txt#L55),
  [Epson LS800:80](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/epson-ls800/debloat.txt#L80)),
  3 commented
  ([Hisense U75 Hengshan Android 14:85](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-u75-hengshan-android14/debloat.txt#L85),
  [Philips 24NA-4K:76](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-24na-4k/debloat.txt#L76),
  [TCL 65QM8L Google TV:103](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65qm8l-google-tv/debloat.txt#L103)),
  0 note across **6 unique profiles** (6 total lines; Android TV 11/14 and Google
  TV 14 across ASUS, BenQ, Epson, Hisense, Philips, TCL; 0 unindexed mentions).
  The exact [Instagram for TV Play listing](https://play.google.com/store/apps/details?id=com.instagram.airwave),
  [Meta Newsroom Instagram for TV announcement](https://about.fb.com/news/2026/06/instagram-for-tv-gets-bigger-with-new-ways-to-watch-together/)
  and [instagram.com](https://www.instagram.com/) establish Meta's optional living-room
  TV app for Reels, creator channels, videos, multi-account TV viewing and mobile-to-TV
  casting. Copy discloses that disabling does not delete or affect an Instagram/Meta
  account, regional and device Play availability applies, and Play setup auto-installers
  may re-offer it after a reset (`asus-m1g:50`). Category `streaming`, `play_store: true`.
- **`com.tencent.qqlivei18n` (`WeTV`)** — 3 active
  ([AQUA MatrixTV EE 50:66](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/aqua-matrixtv-ee-50/debloat.txt#L66),
  [SHARP 2T-C32GH3000I:72](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sharp-2t-c32gh3000i/debloat.txt#L72),
  [TCL G06 Indonesia:64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g06-google-tv-indonesia/debloat.txt#L64)),
  0 commented, 1 note
  ([Haier HR9216EU:13](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/haier-hr9216eu/debloat.txt#L13)
  noting factory-disabled on EU build) across **4 unique profiles** (4 total lines;
  Google TV 11/14 across AQUA, Haier, SHARP, TCL; 0 unindexed mentions). The exact
  [WeTV Play listing](https://play.google.com/store/apps/details?id=com.tencent.qqlivei18n)
  and [wetv.vip](https://wetv.vip/) establish Image Future Investment (HK) Limited /
  Tencent's optional international Asian drama/movie/anime streaming app with
  dedicated Android TV / TV Edition support, distinct from regional or separate TV
  variants (`com.tencent.qqlivei18n.tw`, `com.tencent.qqlivei18n.us`,
  `com.ktcp.tvvideo`). Disabling does not cancel a WeTV VIP subscription. Category
  `streaming`, `play_store: true`.

## Held exact identities (3)

- **`org.droidtv.candeebug`** — 21 active, 1 commented
  ([Philips 55OLED820:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled820/debloat.txt#L58)),
  3 note profiles (4 note lines:
  [Philips 50PUS8517:26,260](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L26),
  [Philips 55OLED708:47](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled708/debloat.txt#L47),
  [Philips 55PUS7503:50](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55pus7503/debloat.txt#L50))
  across **22 unique Philips profiles** (26 total catalog lines; Android TV
  7.1.2/8.0/11/12/14 and Google TV 12/14; 0 unindexed exact-ID mentions, plus 37
  shorthand `candeebug` prose/comment mentions within the same 22 Philips profiles).
  No TP Vision / Philips primary manifest, Play listing or vendor documentation
  establishes exported services, callers or cross-firmware isolation. Upstream
  profiles explicitly document that `org.droidtv.gel` runs inside
  `android:process="org.droidtv.candeebug"`
  ([Philips 50PUS8517:259–263](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-50pus8517/debloat.txt#L259-L263)),
  22 TV processes bind its `CollectionService`
  ([Philips 55OLED708:47](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled708/debloat.txt#L47),
  [Philips 75PUS8505:60–64](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-75pus8505/debloat.txt#L60-L64)
  naming `channels`, `playtv`, `settings`, `tptvservice`, `tvpowermanagerservice`,
  `usbbreakin` and others), and disabling causes periodic `TvStorageCULLogger`
  binder errors. Hold until `2027-01-16` or earlier on material new primary evidence.
- **`com.android.hotspot2.osulogin`** — 20 active, 3 commented
  ([Nonete H726:81](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nonete-portable-projector-h726/debloat.txt#L81),
  [TCL 55S450G:106](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-55s450g/debloat.txt#L106),
  [TCL Q7C:126](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L126)),
  2 note
  ([NVIDIA SHIELD 2015:29](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nvidia-shield-tv-2015/debloat.txt#L29),
  [TCL 32S5400A:100](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32s5400a/debloat.txt#L100))
  across **25 unique profiles** (25 total catalog lines; 19 brands across Android
  11/13/14, Android TV 11, Google TV 11/14, Fire OS 8.1.8.5 / Android 11; 0
  unindexed exact-ID mentions plus 1 unindexed shorthand prose mention
  `hotspot2.osulogin` at
  [TCL G03 Google TV:269](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g03-google-tv/debloat.txt#L269)).
  Present in `v2/crates/core/data/app-lists/known-names.json` (`Passpoint Sign-up`).
  Primary [Android Passpoint documentation](https://source.android.com/docs/core/connect/wifi-passpoint)
  and AOSP [`packages/modules/Wifi`](https://android.googlesource.com/platform/packages/modules/Wifi/)
  (`OsuLogin`) establish this as a core Wi-Fi Mainline system package handling
  Passpoint / Hotspot 2.0 Release 2 Online Sign-Up provisioning (`directBootAware`,
  `defaultToDeviceProtectedStorage`). Upstream `tcl-32s5400a:100-101` warns it can
  matter on hotel or enterprise Wi-Fi, and `nvidia-shield-tv-2019:103-105` notes no
  RAM is saved. Hold until `2027-01-16` or earlier on material new primary evidence.
- **`com.tiktok.tv`** — 3 active
  ([OK. AI PONT Ikebukuro:61](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/ok-ai-pont-ikebukuro/debloat.txt#L61),
  [TCL 50P615:85](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-50p615/debloat.txt#L85),
  [Vision 2024VISION43STV:76](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/vision-2024vision43stv/debloat.txt#L76)),
  1 commented
  ([TCL ES560:92](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-es560/debloat.txt#L92)),
  0 note across **4 unique profiles** (4 total lines; OK., TCL, Vision across
  Android TV 9/11 and Android 13; 0 unindexed mentions). Official Sony support
  documentation confirms TikTok announced May 15, 2025 that the TikTok TV service
  would be discontinued on June 15, 2025, and no live primary Google Play Store
  listing exists for `com.tiktok.tv` nor a primary TikTok-authored notice pinning
  exact package ID `com.tiktok.tv` across all regions. Hold rather than guess
  `play_store` or `defunct` until `2027-01-16` or earlier on material new primary
  evidence.

## Review and validation scope

All 176 prior ledger entries remain untouched; unchanged old-pin holds resurfaced
in the raw queue were not re-reviewed. Synchronized `v2/src/lib/demo-apps.json`
and `v2/tests/fixtures/reviewed-optimize-packages.json` cover all five accepted
entries (97 reviewed fixture entries total). Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged; the
imported CleanYourTV snapshot stays unreviewed and non-actionable with all MIT
notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.graymatrix.did`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,804 to
1,796 (`114` curated, `17` current-pin holds). Next useful unreviewed candidates
include system leads `com.smartdevice.recommendation`, `com.tcl.interactive`,
`org.droidtv.gel`, and `tv.anoki.acr.controller`, plus consumer installed-app gaps
such as `com.apowersoft.mirror.tv`, `cm.aptoidetv.pt`, `com.jio.web.androidtv`,
and `ru.more.play`.
