# Optimize catalog review — 2026-12-12

Six previously unreviewed exact package IDs assessed: **accepted 4 (optional Caution), held 2**.
Pinned CleanYourTV source commit: `4f3576552871be4485e3e093220687adbc576028`.
Remote `main` and this T3-managed checkout (`t3/1933ba7e`) started at
`fecf9be685b9122087b47fad340d0a6477f112b5`. No open catalog PR, competing active
project thread/child or catalog process was found. Sole ownership is recorded in
the durable task manifest. Free space: 43 GiB; checkout: 43 MiB.

The implementation agent and exactly one independent read-only reviewer
independently verified repository absence, exact CleanYourTV observations and
counts, primary developer/vendor/AOSP evidence, dependencies, removal/recovery
consequences and enforceable applicability. Both agree on all six dispositions,
including reviewer wording adjustments folded into the accepted entries below.

## Accepted optional Caution entries (4)

All four exact IDs enter `v2/crates/core/data/app-lists/common.json` as optional
**Disable suggestions** (`risk: medium` → Caution, `method: disable`,
`review: true`, `default_optimize: false`, `default_restore: false`, initial
Keep, `play_store: true`). Because `play_store: true` allows the UI's existing
explicit Uninstall option alongside Disable, these are Disable suggestions, not
Disable-only controls. No Safe verdict, default action, source-profile matching
or model/firmware/hardware certification is added.

- **`com.nousguide.android.rbtv` (`Red Bull TV`)** — 7 active, 2 commented, 0
  note across 9 unique profiles (Android TV 9/10/11 and Google TV 14 across
  Formovie, Hisense, Philips, Sanyo, Sony, TCL and Xiaomi). The exact
  [Red Bull Play listing](https://play.google.com/store/apps/details?id=com.nousguide.android.rbtv)
  establishes free live events, 24/7 streams, on-demand sports/documentaries,
  saved-library favorites and Cast support with no paywalls or subscriptions.
  Pinned observations include [Hisense FFM:90](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/hisense-smarttv-4k-ffm/debloat.txt#L90)
  (active) and [Philips TA1:175](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-google-tv-ta1/debloat.txt#L175)
  (commented choice). Applies to this exact ID only; Fire TV uses separate
  `com.redbull.rbtv`. Re-enable requires the installed package and does not
  restore deleted data, sign-in or saved library settings.
- **`com.iqiyi.i18n.tv` (`iQIYI Video (Android TV)`)** — 7 active, 4 commented,
  3 note across 12 unique profiles (`kalley-r10g` and `tcl-g07-google-tv` appear
  in both active and note forms; Android 11 and Google TV 11/12/14 across
  AiPro4K, CHiQ, Haier, Hisense, Kalley, Philips, Skyworth, TCL and Toshiba).
  The exact [iQIYI Play listing](https://play.google.com/store/apps/details?id=com.iqiyi.i18n.tv)
  establishes international Android TV streaming of dramas, movies, variety
  shows and anime, with paid VIP subscriptions managed separately
  ([Google Play billing](https://support.google.com/googleplay/answer/7018481) or
  `iq.com`). Applies to this exact TV ID only (distinct from mobile
  `com.iqiyi.i18n` and China TV variants). Pinned observations record partner /
  Play Store auto-install ([TCL G07:216](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g07-google-tv/debloat.txt#L216)),
  factory-disabled shipping ([Haier HR9216EU:13](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/haier-hr9216eu/debloat.txt#L13))
  and `/data/app` placement ([Philips 55OLED820:68](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/philips-55oled820/debloat.txt#L68)),
  so auto-installers may reinstall or re-offer it after reset or sign-in.
- **`com.boosteroidtv.streaming` (`Boosteroid Cloud Gaming TV`)** — 6 active, 2
  commented, 3 note across 10 unique Philips/TP Vision profiles (4 note lines;
  `philips-google-tv-ta1` appears in both commented and note forms; Android TV
  11/12 and Google TV 12/14). The exact
  [Boosteroid Play listing](https://play.google.com/store/apps/details?id=com.boosteroidtv.streaming)
  and [Boosteroid Help Center](https://help.boosteroid.com/) establish remote-GPU
  cloud PC game streaming on Android TV with a paired controller and linked
  third-party PC game stores. Disabling stops streaming through this TV app and
  does not cancel a Boosteroid subscription (managed via Boosteroid My Account,
  Google Play or third-party billing).
- **`au.com.stan.and` (`Stan.`)** — 5 active, 10 commented, 16 note profiles
  (21 note lines) across **30 unique profiles** (`tcl-c845x2-google-tv` appears
  in both active L74 and note L16; TCL and Hitachi Android TV 9/11 and Google TV
  11/12/14). The exact
  [Stan Play listing](https://play.google.com/store/apps/details?id=au.com.stan.and)
  and Stan documentation establish Australian SVOD streaming of TV series,
  movies, Stan Originals and Stan Sport live/on-demand coverage. Offline
  downloads apply to mobile/tablet rather than Android TV, so TV copy covers
  live and on-demand viewing only. Disabling also stops a dedicated Stan remote
  button from opening it and does not cancel a Stan subscription (which must be
  cancelled via `my.stan.com.au` or third-party billing such as Apple/Optus
  SubHub, not inside the TV app). Pinned observations preserve that many
  non-Australian or Basic-TV-mode TCL builds ship Stan already disabled at the
  factory where shell may not alter its state
  ([TCL 65C735:140](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-65c735/debloat.txt#L140),
  [TCL G08 AU:23](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-g08-au-android12/debloat.txt#L23)),
  and some TCL firmware can re-enable promo packages via `com.tcl.overseasappshow`.

## Held exact identities (2)

- **`com.android.cts.ctsshim`** — 24 active, 0 commented, 0 note across 24
  unique profiles (Fire OS 8.1.8.5, Android TV 7.1.1/9/11/14 and Google TV
  11/14). Pinned AOSP source
  ([`CtsShim/build/shim/AndroidManifest.xml`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/CtsShim/build/shim/AndroidManifest.xml),
  [`CtsShim/build/Android.bp`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/CtsShim/build/Android.bp))
  establishes a `/system` Compatibility Test Suite shim (`hasCode="false"`,
  `sharedUserId="com.android.cts.ctsshim"`, `<restrict-update>`, stub
  `com.android.cts.ctsshim.shared_library`) distinct from privileged
  `com.android.cts.priv.ctsshim` and APEX `com.android.apex.cts.shim`. Disabling
  offers no verified user or RAM benefit while OTA/APEX/PackageManager
  compatibility and recovery effects remain unverified. Hold until `2027-01-11`
  or earlier on material new primary evidence.
- **`com.android.backupconfirm`** — 23 active, 2 commented
  ([Nonete H726:82](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/nonete-portable-projector-h726/debloat.txt#L82),
  [TCL Q7C:115](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-q7c-google-tv/debloat.txt#L115)),
  1 note ([TCL 32S5400A:98](https://github.com/Gathin23/cleanyourtv/blob/4f3576552871be4485e3e093220687adbc576028/examples/tcl-32s5400a/debloat.txt#L98),
  explicitly excluded from recommended list) across 26 unique profiles. Pinned
  AOSP source
  ([`BackupRestoreConfirmation/AndroidManifest.xml`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/packages/BackupRestoreConfirmation/AndroidManifest.xml),
  [`UserBackupManagerService.java`](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/services/backup/java/com/android/server/backup/UserBackupManagerService.java))
  confirms a core system confirmation UI holding `BACKUP` and `CRYPT_KEEPER`,
  gated by `CONFIRM_FULL_BACKUP`, and invoked directly by `UserBackupManagerService`
  for full backup/restore authorization and encryption prompts. Hold until
  `2027-01-11` or earlier on material new primary evidence.

## Review and validation scope

All 119 prior ledger entries remain untouched; unchanged old-pin holds
resurfaced in the raw queue were not re-reviewed. Synchronized
`v2/src/lib/demo-apps.json` and `v2/tests/fixtures/reviewed-optimize-packages.json`
cover all four accepted entries. Existing protected/caution, last-HOME,
setup/network, user-0, confirmation and async identity gates remain unchanged;
the imported CleanYourTV snapshot stays unreviewed and non-actionable with all
MIT notices and proprietary license intact.

Affected desktop and mobile Optimize captures and regenerated galleries are
verified on simulated fixtures (focus `OPTIMIZE_CATALOG_FOCUS=au.com.stan.and`)
and attached to the PR; no physical TV, hardware removal, native packaging,
deployment or release work is claimed. Raw pending queue moves from 1,831 to
1,825. Next useful unreviewed candidates include `com.android.cts.priv.ctsshim`,
`com.android.sharedstoragebackup`, and consumer app gaps such as
`com.sonypicturescore` and `tv.airtel.xstream.tvapp`.
