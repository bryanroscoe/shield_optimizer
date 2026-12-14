# Optimize catalog review — 2026-12-14

Six previously unreviewed exact package IDs assessed: **accepted 4 (optional Caution), held 2**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/expand-optimize-package-coverage-2`) started at
`a197bc14d169cd7a47b2c472231552a71c428731`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space: 53 GiB; checkout: 43 MiB.

The implementation agent and exactly one independent read-only reviewer (both
Antigravity Gemini 4 Neon with `thought_level=high`) independently verified
repository absence, exact CleanYourTV observations and counts, primary
developer/vendor/AOSP evidence, dependencies, removal/recovery consequences and
enforceable applicability. Both agree on all six dispositions, including
reviewer OS-range precision fixes and wording refinements folded into the
entries below.

## Accepted optional Caution entries (4)

All four exact IDs enter `v2/crates/core/data/app-lists/common.json` as optional
**Disable suggestions** (`risk: medium` → Caution, `method: disable`,
`review: true`, `default_optimize: false`, `default_restore: false`, initial
Keep, `play_store: true`). Because `play_store: true` allows the UI's existing
explicit Uninstall option alongside Disable, these are Disable suggestions, not
Disable-only controls. No Safe verdict, default action, source-profile matching
or model/firmware/hardware certification is added.

- **`com.sonypicturescore` (`SONY PICTURES CORE`)** — 7 active, 1 commented
  ([Sony KD-65X82L:110](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-65x82l/debloat.txt#L110)),
  4 note ([Sony BRAVIA 4K VH2:20](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh2/debloat.txt#L20),
  [VH21 SA:21](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21-sa/debloat.txt#L21),
  [VH21:15](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-bravia-4k-vh21/debloat.txt#L15),
  [KD-55X85J:18](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/sony-kd-55x85j/debloat.txt#L18))
  across **11 unique profiles** (12 total lines; `sony-bravia-4k-vh2` appears in
  both note L20 and active L284; Sony BRAVIA Google TV 10/12/14). The exact
  [SONY PICTURES CORE Play listing](https://play.google.com/store/apps/details?id=com.sonypicturescore),
  [sonypicturescore.com](https://www.sonypicturescore.com) and Sony BRAVIA
  support documentation establish the rebrand from BRAVIA CORE to SONY PICTURES
  CORE, Pure Stream (up to 80 Mbps), IMAX Enhanced, DTS:X/Dolby Atmos, bundled
  TV movie credits and streaming packages, Sony Account sign-in and dedicated
  BRAVIA CORE / SONY PICTURES CORE remote buttons on eligible BRAVIA models.
  Applies to this exact TV ID only (distinct from mobile
  `com.sonypicturescore.xperia`). Pinned observations record that several
  regional Sony BRAVIA builds ship it already disabled at the factory.
- **`tv.airtel.xstream.tvapp` (`Airtel Xstream Play (Android TV)`)** — 5 active,
  0 commented, 0 note across **5 unique profiles** (Impex, Karbonn, Nokia,
  OnePlus and Redmi across Android TV 10/11 and Google TV 14, India; e.g.
  [OnePlus TV Cebu:84](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/oneplus-tv-cebu/debloat.txt#L84),
  [Impex evoQ 4K:71](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/impex-evoq-4k/debloat.txt#L71)).
  The exact [Airtel Xstream Play Play listing](https://play.google.com/store/apps/details?id=tv.airtel.xstream.tvapp),
  [airtelxstream.in](https://www.airtelxstream.in) and
  [airtel.in](https://www.airtel.in) establish Bharti Airtel's Android TV
  multi-OTT streaming aggregator (movies, web series, live TV and partner OTT
  catalogs), distinct from mobile/legacy Airtel Xstream packages such as
  `tv.accedo.airtel.wynk`. Copy preserves an operator-box caveat (keep if an
  Airtel operator/Xstream box relies on it) and notes that disabling does not
  cancel an Airtel Xstream Play subscription or bundled Airtel plan.
- **`com.cbs.ca` (`Paramount+ (International)`)** — 4 active, 4 commented,
  2 note across **9 unique profiles** (10 total lines; `kalley-r10g` appears in
  both note L36 and active L79; Android TV 8.0/11/12, Google TV 11/14 and
  Fire OS 8.1.8.5 / Android 11 across Australia, Canada, Europe and Latin
  America; e.g. [Hitachi 65QLEDSM20:53](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hitachi-65qledsm20/debloat.txt#L53),
  [TCL Q7C:223](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L223),
  [Philips TPM191E:120](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-tpm191e/debloat.txt#L120)).
  The exact [Paramount+ Play listing](https://play.google.com/store/apps/details?id=com.cbs.ca)
  and [Paramount+ Help Center](https://help.paramountplus.com) establish the
  international Paramount+ app outside the United States (distinct from the US
  Android TV package `com.cbs.ott` already in `common.json` and mobile
  `com.cbs.app`). Note that upstream [XGIMI Vibe One:69](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xgimi-vibe-one/debloat.txt#L69)
  mislabeled it `# CTV / Paramount+ Canada`; primary Play evidence confirms it
  is strictly Paramount+. Disabling stops streaming, profiles/watchlists and any
  dedicated Paramount+ remote button, and does not cancel a subscription.
- **`com.sonyliv` (`Sony LIV`)** — 4 active, 4 commented, 1 note across **9
  catalog-indexed unique profiles** (Android TV 9/11 and Google TV 14 across
  Acer, Hisense, Nokia, TCL and Xiaomi, India; e.g.
  [Nokia R4:58](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nokia-r4/debloat.txt#L58),
  [Xiaomi MiTV-AXSO2:25](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axso2/debloat.txt#L25),
  [Acer AR32AP2841HDFL:42](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/acer-ar32ap2841hdfl/debloat.txt#L42)).
  Two additional raw upstream files mention keeping Play Store `com.sonyliv`
  inline while disabling legacy Xiaomi partner copy `com.xiaomitv.sonyliv`
  ([Redmi MiTV-MOOQ3:72](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/redmi-mitv-mooq3/debloat.txt#L72),
  [Xiaomi MiTV-AXSO2 Android 11:71](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/xiaomi-mitv-axso2-android11/debloat.txt#L71)).
  The exact [Sony LIV Play listing](https://play.google.com/store/apps/details?id=com.sonyliv)
  and [sonyliv.com](https://www.sonyliv.com) establish Culver Max Entertainment's
  live sports, originals, TV shows, movies and live TV channels streaming app.
  Applies to exact Play Store ID `com.sonyliv` only; disabling stops playback
  and any dedicated Sony LIV remote button and does not cancel a Sony LIV
  subscription or bundled operator plan.

## Held exact identities (2)

- **`com.android.cts.priv.ctsshim`** — 23 active, 0 commented, 0 note across
  **23 unique profiles** (Android 9/11, Android TV 7.1.1/9/11/14, Google TV
  11/14, and Fire OS 8.1.8.5 / Android 11). Pinned AOSP source
  ([`CtsShim/build/shim_priv/AndroidManifest.xml`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/CtsShim/build/shim_priv/AndroidManifest.xml),
  [`CtsShim/build/Android.bp`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/CtsShim/build/Android.bp))
  establishes a privileged `/system/priv-app` Compatibility Test Suite shim
  (`privileged: true`, `hasCode="false"`, `<restrict-update>`), the privileged
  counterpart to held `com.android.cts.ctsshim` and distinct from APEX
  `com.android.apex.cts.shim`. Because it contains no executable code, disabling
  offers no verified user or RAM benefit while OTA/APEX/PackageManager
  compatibility and recovery effects remain unverified. Hold until `2027-01-13`
  or earlier on material new primary evidence.
- **`com.android.sharedstoragebackup`** — 21 active, 3 commented
  ([Nonete H726:83](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nonete-portable-projector-h726/debloat.txt#L83),
  [RCA Lasalle:63](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/rca-2k-android-tv-lasalle/debloat.txt#L63),
  [TCL Q7C:122](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L122)),
  1 note ([TCL 32S5400A:98](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32s5400a/debloat.txt#L98),
  explicitly excluded from recommended list) across **25 unique profiles**
  (Android 9/11/14, Android TV 9/10/11/14, and Google TV including 11/12/14).
  Pinned AOSP source
  ([`SharedStorageBackup/AndroidManifest.xml`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/SharedStorageBackup/AndroidManifest.xml),
  [`SharedStorageAgent.java`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/SharedStorageBackup/src/com/android/sharedstoragebackup/SharedStorageAgent.java),
  [`FullBackupObbConnection.java`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/services/backup/java/com/android/server/backup/fullbackup/FullBackupObbConnection.java))
  confirms a core AOSP backup subsystem package declaring `SharedStorageAgent`
  and exported `ObbBackupService` with `WRITE_MEDIA_STORAGE` guarded by
  `CONFIRM_FULL_BACKUP`, directly bound by system server's
  `FullBackupObbConnection`. Hold until `2027-01-13` or earlier on material new
  primary evidence.

## Review and validation scope

All 125 prior ledger entries remain untouched; unchanged old-pin holds
resurfaced in the raw queue were not re-reviewed. Synchronized
`v2/src/lib/demo-apps.json` and `v2/tests/fixtures/reviewed-optimize-packages.json`
cover all four accepted entries. Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged;
the imported CleanYourTV snapshot stays unreviewed and non-actionable with all
MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=com.sonypicturescore`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,825 to
1,819. Next useful unreviewed candidates include `com.tcl.UpdatePeripheral`,
`com.tcl.android.webview`, and consumer app gaps such as
`com.jio.media.stb.ondemand` and `com.mxtech.videoplayer.television`.
