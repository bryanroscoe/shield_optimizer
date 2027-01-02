# v2 — current state

Built-in desktop ADB (PR #268, merged 2026-11-09, shipped as default in 2.6.0): see
[DIRECT-ADB.md](DIRECT-ADB.md) for how it works, its limits and remaining hardware acceptance
(historical pre-2.6.0 notes are archived as `v2/NATIVE-ADB-HANDOFF.md` in `docs/ARCHIVE-INDEX.md`).

v2 is a shipping desktop app. Latest **published** version: **2.6.1** (2026-12-15). Before it, 2.6.0
(2026-11-30) shipped built-in Rust ADB as the default desktop engine, and 2.5.1 (2026-11-20) was cut
from `release/2.5.x`: 2.5.0 plus the confirmations fix and the AppImage update-signature fix. The
`v2-2.4.0` tag's build failed, so 2.4.0 was never published.

Installers for macOS/Linux/Windows are built on every `v2-*` tag push via
`.github/workflows/v2-release.yml`; macOS is also distributed via the Homebrew tap
(`bryanroscoe/homebrew-shield-optimizer`, cask `atv-optimizer`).

## Preparing 2.7.0

- Windows now creates new app data folders with the current account as owner, including during migration. Existing permissions and keys stay untouched. Settings distinguishes missing platform-tools from a working fallback. For #578, check the first failure detail in the connection excerpt on an affected PC. The original reports truncated the cause, so the share attributable to ownership or long paths is unknown.
- Install APK marks the TV companion experimental. Package query failures no longer imply an absent or enabled app. A separate TV APK and a physical TV are needed to check installation. Fire TV remains unsupported.
- Keep the notes under Unreleased until tagging. Run the physical script, including the new checks below its existing scenarios, against the candidate.

## 2.6.1 (2026-12-15)

**2.6.1 shipped without the hands-on device script, at Bryan's direction (2026-12-15).** It brings
multi-network and IPv6 Scan LAN (#491, #492), Ubuntu/Debian built-in ADB key and Linux AppImage
symlink fixes (#457, #464), 537 bundled CleanYourTV profiles, hardened core-package and Home-handler
guards, the in-app debugging-off reminder (#471), Health retry (#452), experimental screen view on
Remote (#473), 9 reviewed optional apps (#489, #496, #497), and 32 additional Beta TV rules (#273,
#478) into the shipped desktop build. The physical script gaps from 2.6.0 below remain open.

## 2.6.0 (2026-11-30)

**2.6.0 shipped without the hands-on device script, at Bryan's direction (2026-11-30).** `npm run
e2e` passed locally and on CI, and a backend smoke test of the built-in engine on two Shields
(no prompts; connect, the parallel Health burst, package lists, a disable and re-enable, file
round-trips, screenshot and logs) gave evidence for N2, N6, N9, N10 and S10 without the UI. The
rest of N1–N18 and S1–S10 in `../docs/DEVICE-TEST-SCRIPT.md` is unverified on hardware. New
changelog entries go under `## Unreleased`. The changes with consequences for this release:

- **Built-in ADB is the default desktop engine** (PR #268, merged 2026-11-09); Settings › ADB ›
  ADB engine switches to platform-tools. See below and `DIRECT-ADB.md`.
- **Snapshot schema remains 4** (PR #353): snapshots retain catalog apps that weren't installed,
  but restore leaves those entries unchanged and names them as skipped. The saved TV's hardware
  identity is unverified; matching device type or transport address cannot authorize turning off
  target-only apps. Explicitly recorded disabled apps still restore with the existing safety/Home
  guards. 2.5.1 and earlier refuse v4 files as newer than they support.
- Review rows suggest reversible Disable until installer provenance is verified. `pm list
  packages -3` includes sideloaded store apps and does not prove Play origin. Default Keep,
  curated bulk defaults and explicitly chosen Uninstall are unchanged; see
  `AppEntry::suggested_method`.

`v2-2.5.0` (2026-11-04) shipped the rename (identifier `com.atvoptimizer.app`, data
folder `ATVOptimizer`, binary `atv-optimizer`, crates `atv-optimizer` / `atv_optimizer_lib` /
`atv-optimizer-core`, Homebrew cask `atv-optimizer`) and the desktop connection work below; its
notes are in `v2/CHANGELOG.md`.

**2.5.0 shipped without the physical device script, at Bryan's direction.** The `v2 Upgrade Tests`
workflow passed on `1bd204a`, the commit under the version bump (all 16 jobs: NSIS, MSI and macOS
bundle upgrades from 2.2.0 and 2.4.1, Homebrew-managed, retries), and `v2-tests.yml` passed there on
all three OSes. Nothing has been run on real hardware: the R steps ("Upgrades across the 2.5.0
rename") and D10–D12 (macOS Local Network) in `../docs/DEVICE-TEST-SCRIPT.md` are still open, so
real in-app updates, Dock, Login Items, the Local Network prompt, `brew upgrade` through the rename
(R7) and Linux (R9) are unverified. Treat reports in those areas as likely real.

Desktop connection recovery: Add by IP, Scan LAN and restart verify transport readiness, and the
confirmed restart can retry one unchanged failed address. On macOS, an adb server left running by
the previous version is cut off from the network once the new version opens; the app restarts it
when it can reach a TV that adb can't (`src-tauri/src/adb/server_repair.rs`). The subprocess driver
was the desktop default through 2.5.0. PR #268 (merged 2026-11-09) made the built-in Rust ADB (the
mobile transport, `crates/direct-adb` and vendored `adb_client`) the default engine, with Settings ›
ADB › ADB engine switching back to platform-tools (Bryan, 2026-11-05). Bryan ran the packaged macOS app on 2026-11-08 for scans,
Request approval and engine switch; 2.6.0 shipped on 2026-11-30 without the rest of Bryan's
hardware batch, `../docs/DEVICE-TEST-SCRIPT.md` N1–N18 and S1–S10, which is still open. Bryan's decisions (2026-11-05): 2.5.0 shipped without #268 on purpose, and
`server_repair.rs` stays for the platform-tools path and its fallback even once native is the
default. Reporter #235 has not
confirmed a fix. Put a change's entry under `## Unreleased` in `v2/CHANGELOG.md`; `tests/notes-seen.mjs` expects
that heading to stay. Before tagging, run the physical script in
[`../docs/DEVICE-TEST-SCRIPT.md`](../docs/DEVICE-TEST-SCRIPT.md) and `npm run e2e`.

Native Scan LAN now separates discovery from TV approval: owned, bounded connection
jobs continue after the scan returns, and ready TVs appear through serialized status
refreshes. Status polling does not re-query unchanged device properties and stops on
completion, backend unavailability, navigation, or its deadline. Pending handshakes
alone are not reported as unauthorized. Regression coverage is in `tests/native-scan-progress.mjs`
and the native driver/scan unit tests.

Built-in ADB also keeps the optional grouped IPv4/IPv6
address picker in collapsed Scan details. Scan tries alternative mDNS routes
serially and suppresses redundant routes after a ready connection or observed
AUTH; actual TV cards still merge only on verified hardware identity. The exact
624fd2f candidate passed seven CI jobs and the two-Shield duplicate-route,
explicit IPv6 selection and endpoint Retry/Forget checks. See the native handoff
above for its merge-ref provenance and remaining hardware acceptance.

macOS native builds declare their Local Network purpose and ADB Bonjour services in
`src-tauri/Info.plist`. Keep separately installed development apps on a distinct local
bundle identifier and sign the complete development bundle; `--no-sign` leaves only
the linker's executable signature. Local Network permissions can become ambiguous
when multiple unsigned versions share an identifier. A zero-result scan accompanied
by `No route to host` while the same address is reachable outside the app requires
checking app-specific Local Network permission, not resetting TV authorization keys.
The shipping identifier stays unchanged. Apple-issued signing remains a release task.

LAN sweep hits now start connecting as each responder arrives, before the remaining
subnet probes or mDNS observation window finish. Scan diagnostics record subnet
detection, first responder, sweep admission and mDNS elapsed times to distinguish
cold-network delays from authorization waits.
Built-in connections never offer the public key by themselves (2026-11-08, Bryan:
scanning must not pop the prompt on every TV). A TV that refuses every signature is
listed `unauthorized` as Not allowed yet, named by its Cast name, with Request
approval; only that button sends `AUTH_RSAPUBLICKEY` and it waits up to 10 minutes
(`APPROVAL_WAIT`), or until Cancel, Forget, an engine switch or quit. See
`DIRECT-ADB.md` › Approval. Failed or unidentified offline network addresses stay in
Scan details with exact-endpoint retry, Forget and diagnostics; they are not
additional identified devices. Test discovery with no previously approved TVs, not
just successful reconnections. The Android app still offers its key on connect
(follow-up). Request approval opens `src/lib/components/ApprovalDialog.svelte`, a pop-up with
a pulsing TV that closes itself once the TV connects; under platform-tools the same compact
row and pop-up replace the old instruction box (Request approval redials through the adb
server and watches that one transport for 10 minutes). The PR's native test packages set
`ATVOPT_TEST_BUILD` and `ATVOPT_TELEMETRY_URL`: Send logs works there, each upload is
marked `-dev` and "Test build <merge commit> (merge commit; PR head <head>)" (the merge
commit is what was built, as in the window title), and automatic reports stay off.

Native connection attempts use one handshake deadline (20 seconds quiet, the approval
wait for Request approval; the Android app keeps 30 seconds) and interrupt
their owned socket when canceled or superseded. Forget/retry and mobile cancellation
must not leave an old authorization read running until its per-response timeout.
The deadline is detached after successful authentication so it cannot later close
a live TV connection. Loopback transport regressions cover cancellation before AUTH,
cancellation while awaiting approval, timeout, and the first shell probe after success. Explicit TLS certificate-trust rejections
now point to Pair PIN and the separate connect port, rather than legacy AUTH prompts.

Native sync transfers now parse DATA/DONE/FAIL as a byte stream across ADB packets.
A real read-only system-file download exposed a permission rejection being written
into the local file before a misleading trailer error. Failure text is now an error,
never file data. Upload success requires an explicit sync OKAY, and STAT responses
are acknowledged and may be fragmented. Loopback tests cover these boundaries;
read-only physical download acceptance passed on the labeled Download Recovery Fix
app at 3e2f6ce. Upload/install acceptance remains outstanding. A current-binary denied pull exposed
another failure: it evicted the main session and left an empty local file. Native
downloads now use the existing bounded, hardware-verified dedicated connection
and publish a temporary file only after success; denial leaves the original TV
connection and any existing local destination intact. Uploads also consume early or
mid-transfer FAIL replies, including fragmented replies interleaved with a transport
ACK. They stop when rejection is observed and never replay or accept success before
DONE; the same total transfer deadline bounds incomplete error replies.

The current integration also retains main's Settings and privacy controls. Native
mode is identified as built-in in diagnostics, without probing a host server or
live TV sessions for scan reports. Scan statistics count the existing streaming
probes, and pending handshakes do not become failed-connection reports. Settings
keeps host-server installation/restart controls inactive in native mode.
Subprocess status distinguishes a missing binary from a failed availability probe;
timeout/startup/I/O failures retain their diagnostic and Restart recovery instead
of being labeled "ADB not found".

## Things the next reader needs that the code does not say

- **Optimize catalog expansion**: reviewed source leads live in `crates/core/data/app-lists/common.json` as optional Disable-if-unused suggestions on both apps, with default Keep and no automatic Restore (129 reviewed fixture entries across `v2/tests/fixtures/reviewed-optimize-packages.json`). See `../docs/OPTIMIZE-CATALOG-REVIEW-2026-11-05-BATCH-2.md` through `../docs/OPTIMIZE-CATALOG-REVIEW-2026-12-30.md` for the two-agent reviews and `../docs/OPTIMIZE-CATALOG-REVIEW-PROCESS.md` for the continuing batch process. The imported source catalog remains unreviewed; it is not loaded into the action planner. Latest [2026-12-30 batch](../docs/OPTIMIZE-CATALOG-REVIEW-2026-12-30.md) adds exact optional Caution Disable suggestions for Mediaset Infinity Italia TV (`it.mediaset.infinitytv`), Crave (Google Play) (`ca.bellmedia.cravetv`), Joyn (`de.prosiebensat1digital.seventv`), Curiosity Stream (TV) (`com.curiosity.curiositystream.androidtv`), 9Now (`au.com.ninenow.ctv`), and Okko (`ru.more.play`, `play_store: false`), and holds `com.sony.dtv.b2b.hotelmode`, `com.sony.dtv.demomode`, `com.tcl.gallery`, `com.tcl.gamebar`, `com.tcl.hearaid`, `com.emotn.browser`, `com.tencent.qqmusictv`, and `com.peacock.peacockfiretv`.

- **Source catalog** (`shared/components/ProfileCatalog.svelte`, desktop `/catalog`, mobile More → Device & app catalog) exposes the MIT source snapshot under `catalogs/cleanyourtv/`. It is research information with original source/profile context and the full MIT notice. Package-detail links prefill an identity but require explicit source-profile selection. The view never reads or matches the connected device and has no action or safety-classification imports. Core app lists, safety and support tiers remain the action authorities. `test:profile-catalog` and mobile `profile-catalog.test.mjs` cover source isolation and navigation.

- **Connection setup by brand** (`catalogs/connection-setup/connection-setup.json`, read by `shared/connection-setup.ts`; desktop `BrandSetupHelp.svelte` inside Connection help and Pair PIN's Help with pairing, mobile `BrandSetupGuide.svelte` in Find your TV's "How to turn on debugging" sheet). Menu paths adapted from CleanYourTV owners' notes (MIT, notice beside the data). Every model group names its sources; a step no source gives falls back to the generic steps, and Fire OS opts out of Android TV's generic unlock. Edit rules are in that folder's README; `test:connection-setup` and mobile `connection-setup.test.mjs` check them. tellyscope-devices was checked and has no menu paths.

- **RojasNet requests** (#258–#262): Shell bookmarks can be edited and include the requested user-0 package presets; App List has enabled/disabled filtering; both snapshot lists expose confirmed local deletion; app-report notes prefill GitHub Details from the redacted preview. App inventory and post-disable verification target user 0, matching package actions (#233). These changes are unreleased. Focused regressions are `test:shell-bookmarks`, `test:app-state-filter`, `test:snapshot-delete`, and `test:app-report`.

- **Desktop Settings** (`src/routes/settings/`, the header gear) holds every app-wide preference.
  Its switches are the same state as their other copies, not duplicates: the report setting
  lives in `src/lib/reports.svelte.ts` (also the Report a bug dialog), theme and auto-update in
  `src/lib/ui-prefs.svelte.ts` (the header theme switch), Stop ADB when quitting in
  `src/lib/stop-adb-on-quit.svelte.ts` (Devices). Its Updates and About rows drive the layout's
  own update flow and dialogs through `src/lib/app-shell.ts`. Support ID and Send logs need the
  backend's `support_id` and `upload_diagnostics`. Settings explanations open from question-mark
  controls (`HelpTip.svelte`); keep routine explanatory copy collapsed. The diagnostics Worker
  and migration 0003 were deployed and verified with a synthetic upload and readback on 2026-11-03.

- **The rename to ATV Optimizer (2.5.0).** `src-tauri/src/rename.rs` runs first in `run()`,
  before logging and before any webview. It copies the old `ShieldOptimizer` data folder
  (everything except `platform-tools/`) and the old WebView profile (`~/Library/WebKit/<id>` on
  macOS, `<local data>/<id>` on Windows and Linux, caches and lock files skipped) into
  `<name>.migrating-<pid>`, checks that the source did not change meanwhile (else it retries
  once), writes `.atvoptimizer-migrated` into the copy and renames it into place. A folder
  without that marker is unfinished: an unmarked data folder is merged into (old entries it
  lacks, plus the old `telemetry.json`, so the install id and opt-out survive); an unmarked
  profile is renamed to `<id>.unmigrated-<time>` and copied again. If the data copy fails, the
  session runs on the old folder, so nothing creates the new one and the next launch retries.
  The profile is copied once: `.webview-profile-migrated` in the data folder stops it being
  refilled after a user or an uninstaller deletes it. Unreadable non-essential files are
  skipped and listed; snapshots, `telemetry.json`, `disabled-home-handlers.json` and the
  localStorage store must copy. The old data is never moved or deleted, and failures are
  logged without failing the launch. Old `shield-optimizer.*.log` files are renamed in the copy
  so rotation covers them. The old downloaded adb is still found where it is
  (`adb_path_in_legacy_install_root`). localStorage keys keep their `shieldopt.*` names: the
  origin did not change, so the copied profile is read as is. Pinned on purpose, never to change:
  the WiX `upgradeCode`, `bundle.publisher` (`shieldoptimizer`, the value the old identifier
  derived, which NSIS and WiX use for `Software\shieldoptimizer\<product>` and the install-folder
  lookup), the updater `pubkey` and endpoint, the repo name and the `v2-*` tags.
  Windows: `src-tauri/windows/hooks.nsh` closes a running `shield-optimizer-v2.exe` before the
  install (asking first unless silent or passive), then removes a leftover "Shield Optimizer"
  install from 2.2.0 or earlier (files by name, shortcuts that still point at it, the Uninstall
  and `Software\shieldoptimizer\Shield Optimizer` keys). It creates an "ATV Optimizer" shortcut
  where it removed an old one and none exists, points taskbar pins at `atv-optimizer.exe`, and
  gives this install's shortcuts the new AppUserModelID. It never touches app data or runs the
  old uninstaller. The MSI has no hooks: MSI users were always major-upgraded in place.
  macOS: a bundle still named `Shield Optimizer.app` is renamed to `ATV Optimizer.app` at
  `RunEvent::Exit` (never on an update restart), unless it is translocated, the name is taken,
  or a `shield-optimizer*`/`atv-optimizer*` cask is installed and the bundle is in
  `/Applications` or `~/Applications`, where renaming it would break `brew upgrade`. The log is
  flushed at exit so that line survives.
- **Launchers are data**: `crates/core/data/app-lists/launchers.json`, parsed once in
  `loader.rs`. The Launcher list shows HOME handlers only. Don't add a `LEANBACK_LAUNCHER`
  query: every TV app's launch activity carries that category, so it lists every TV app as a
  Home app. `launcher-rows` and a Rust test guard this. The last-HOME-handler guard counts HOME
  handlers alone.
- **Stock takeover is its own step.** `set_home_any` (Launcher › Advanced) enables a package and
  asks Android to make it Home, then reports whether Android accepted it. It never disables
  stock. Disabling stock is the separate `disable_stock_launcher` command behind its own
  confirmed button. Both stay gated by `is_last_enabled_home_handler`, so the TV always keeps a
  Home screen.
- **Fire OS launcher switching (#499, untested on Fire TV hardware).** Pure Fire OS detection
  (`engine/detection.rs`: `fire_os_evidence`) counts a model starting `AFT` or
  `com.amazon.tv.launcher` installed; maker `Amazon` alone is not evidence (Fire tablets and
  Echo devices are Amazon-made). Unreadable properties or a failed/empty package read return
  `Unknown`, never `NotFireOs`. When Fire OS detection fails or returns `Unknown`, both apps
  show a Retry notice and withhold Play Store / stock-disable / Advanced launcher controls until
  detection succeeds. Telemetry keeps its own stricter `is_fire_tv` (maker Amazon AND model
  `AFT*`). `launchers.json` carries a `fire_os` block (currently Projectivy only) with its exact
  accessibility service component, pinned APK signing certificate SHA-256 digest(s), and
  official release page URL. The app never downloads APKs itself: the user picks the APK,
  `engine/apk_verify.rs` verifies every present APK Signature Scheme block (v2, v3, v3.1;
  duplicate scheme IDs are rejected) against the pinned certificate digest **before** lazily
  parsing `AndroidManifest.xml` for the package ID (bounded pre-copy staging on desktop and
  single-file 512 MiB `launcher_apk` SAF import on mobile; desktop sweeps abandoned staging
  files at startup). Before enabling, `enable_fire_os_launcher` also pulls `base.apk` from the
  TV via `pm path` and runs the same signature/package check so a repackaged sideload cannot
  receive an accessibility grant. Amazon's stock launcher (`com.amazon.tv.launcher`) and core
  Fire OS packages (`com.amazon.tv.settings.v2`, `com.amazon.firehomestarter`,
  `com.amazon.tv.ime`, `com.amazon.webview.chromium`) are on `NEVER_DISABLE`. Fire OS enable
  and undo serialize per TV (`fire_os_mutation_lock`), persist `accessibility_enabled`
  ownership exclusively under verified hardware IDs (never an IP/transport address), fail
  closed if the tracking file is corrupt/unwritable, re-read live services on rollback so
  intervening services are preserved, re-disable the package on rollback if enable ran
  `pm enable`, and expose `registered_launchers` and `restore_pending_launchers` alongside
  `active_launcher` so registered-but-inactive and pending-global-restore states always offer a
  free **Turn off** / **Finish undo** action. `disable_fire_os_launcher` removes only the
  launcher component, skips redundant writes when already absent, permits component-only
  removal even when `accessibility_enabled` is unreadable or the TV has no verified hardware
  ID, and restores `accessibility_enabled 0` only when we turned it on for that verified
  hardware ID, no other services remain, and none of the system accessibility features
  (magnification, color correction, inversion, high-contrast text, captions, accessibility
  shortcut + target) reads on or unreadable. Fire TV stays `not_supported` in
  `device-support.json` until hardware evidence exists. Snapshots never capture or restore
  accessibility settings and skip ordinary Home switching on confirmed Fire OS targets.
- **Fire OS tools, safety, and Play Store / animation guards.** Pure helpers live in
  `crates/core/src/engine/fire_os.rs` and `v2/shared/fire-os.ts`; host commands live in
  `crates/core/src/commands/fire_os.rs` (`open_app_details`, `open_fire_os_setting`,
  `list_fire_os_uninstallable_apps`, all Free). `NEVER_DISABLE` also protects
  `com.amazon.tv.settings`, `com.amazon.device.settings`, `com.amazon.tv.oobe` (owns Wi-Fi
  provisioning), and `com.amazon.tv.keypolicy`; `HIGH_RISK` covers Amazon Appstore
  (`venezia`/`tigris`), Alexa voice (`vizzini`), `notificationcenter`, `logan`, `dcp`, `tcomm`,
  `whisperlink.core.android`, and OTA packages. `devices.rs` reads `ro.build.version.name` so
  Fire TVs display their `Fire OS` version without guessing from Android SDK level. On confirmed
  Fire OS TVs (no Google Play Store), `Optimize` and App List downgrade Play-Store-only
  `Uninstall` to reversible `Disable`, replace Play Store links with native App Info on TV
  (`APPLICATION_DETAILS_SETTINGS`), keep Optimize animation scales at `1×` (avoiding the Fire OS
  8 `0.5×` side-menu bug), and surface allowlisted Fire TV Settings shortcuts plus Fire OS 8's
  `SystemAppUninstall` list on the Launcher screen (`FireOsToolsPanel.svelte` /
  `FireOsToolsSection.svelte`). Untested on physical Fire TV hardware (`docs/DEVICE-TEST-SCRIPT.md`
  F1–F9).
- **Launcher setting on old Android.** Android 8 has neither `cmd package query-activities` (9+)
  nor `cmd role` (10+), so every way of setting Home shares one setter ladder that falls back
  past them (#87).
- **Snapshot semantics.** `engine/snapshot.rs` keeps `schema_version == 4` and now records the TV's
  verified `hardware_id` (`ro.serialno`, optional additive field; older v4 files load with `None`).
  `compute_snapshot_drift` / `check_snapshot_drift` strictly require matching verified hardware IDs
  (never IP addresses or transport serials), reporting re-enabled apps, reverted tracked settings,
  and Home app changes plus TV update context (`ro.build.date.utc` / `ro.build.version.security_patch`)
  when present. `engine/snapshot.rs` receives the current launcher in `ApplyPlanInputs` and sets
  `launcher_to_set` only when the snapshot's launcher differs from it; `apply_snapshot` skips the
  launcher ladder entirely when it is `None`. Editable restore previews (#459) pass an optional
  `SnapshotRestoreSelection` filtered through `filter_apply_plan`, which re-verifies every disable
  against `safety::classify` / `is_never_disable` / `ActiveRoles` and Home-screen guards (treating
  user-skipped packages as staying enabled so paired setup helpers stay on too). Settings already at
  the snapshot's value are carried as "already set", so the preview's Now column is real. A
  restore disables the selected recorded apps and writes the selected settings back; it never
  uninstalls, re-enables, or reinstalls anything, and `absent_packages` remain skipped.
- **One label source, one recommendation source.** `src/lib/safety.ts` owns every verdict label
  (Protected, Caution, Safe to remove, Unknown, Checking…, Safety unavailable).
  `src/lib/recommendation.ts` owns `effectiveMethod`, `recommendation`, `canOfferUninstall` and
  the review labels; the App List, Optimize defaults and Health's Suggestion column all call it.
  Uninstall is recommended only when the app is reinstallable (`play_store || defunct`), and
  never labelled "Remove". Don't add a mapping inline in a component; `recommendation-labels`
  checks the screens agree.
- **Demo catalog**: `src/lib/demo-apps.json` is `common.json` followed by `shield.json`, copied
  verbatim. Regenerate it whenever those change, or the demo drifts from the product.
- **Pairing and discovery.** A successful `adb pair` never implies a connect port; the user
  enters the separate Connect port from the Wireless debugging screen. Scan reads
  `adb mdns services`, so a random wireless-debugging port is discoverable. There is no Android
  version gate anywhere (#88).
- **adb working directory.** Every adb spawn is pinned to a stable directory. The adb server
  outlives the app, so inheriting the launch cwd left a process pinning a DMG's `/Volumes/...`
  path and triggered repeated macOS removable-volume prompts (#89).
- **Remote paste** works through an `onpaste` handler on the focused remote element plus a Paste
  button; a focused non-editable element receives `clipboardData` in both Chromium and WebKit, so
  no clipboard plugin is needed (#91).
- **Volume note** in Remote: shown only when a streamer reports HDMI-CEC or its volume control off
  (`engine/volume_route.rs`, `VolumeRouteNote.svelte`, `shared/volume-route.ts`). Unset or
  unreadable shows nothing. See `mobile/HANDOFF.md` for the shared behavior.
- **Stop ADB when quitting** (`src-tauri/src/commands/quit.rs`, `crates/core/src/adb/lifetimes.rs`)
  is off by default because the adb server is shared by every tool on the machine. Even when on,
  quit leaves the server running while any operation lease or adb process is outstanding after
  a short drain (an open Remote session holds a lease), when the app restarts for an update, and
  when adb points at a server the app cannot target. The app never infers that a server is its
  own. The platform-tools installer holds an operation lease from before download through driver
  replacement. Framework limits behind this design (Tauri 2.11.2, updater plugin 2.10.1):
  `ExitRequestApi::prevent_exit` ignores restart requests, and the updater's Windows install
  path calls its synchronous `on_before_exit` hook and exits directly, so an async exit listener
  cannot be assumed to run there. Keep updater integration separate from the quit path. Real
  macOS/Windows/Linux checks with other adb clients, the updater restart and custom servers have
  not been run.
- **Logs tab** (`crates/core/src/commands/logcat.rs`; desktop's Logs tab and the phone's
  More › Device logs, both polled by `v2/shared/log-poller.ts`) takes finite, read-only logcat snapshots, not a stream: each read replaces the last,
  entries can repeat between reads, and high-volume traffic can roll out of the window. Reads
  start only on an explicit click. Severity, one exact tag and an optional package constrain
  the device-side read; package filtering resolves the running main PID per snapshot and fails
  rather than falling back to unfiltered logs. Every call goes through the bounded driver (30 s,
  256 KiB per stream), one read at a time. Auto-refresh waits three seconds after each read and
  stops on error, tab departure, device-page reset, document hiding or Stop. Tags cannot start
  with a hyphen or carry shell/filter syntax, and nothing clears buffers, resizes them or writes
  settings. Logs are never saved, uploaded or added to bug reports.
- **App logs**: `<data_dir>/logs/`, daily rotation, 7 kept. Debug level is per-crate, not
  global, so adb lines are not buried under hyper. `collect_diagnostics` formats in the engine
  (pure) and reads the device in core `commands/diagnostics.rs`, shared with mobile; desktop's
  `src-tauri/src/commands/diagnostics.rs` adds the adb binary path and its log tail.
- **Install outcome** (`engine/install_outcome.rs`, pure): the `Success`-line check, the
  `INSTALL_FAILED_*` hints and the strict `pm path` parser, shared by desktop sideload, backup and
  clone and by the phone's APK backups.
- **Support tiers and telemetry** (both apps, shared core). `Device.support` comes from the pure
  `engine/support.rs` matching `crates/core/data/device-support.json` (or a validated fetched copy
  cached as `<data_dir>/support-tiers.json`). Tiers are copy only: they never feed
  `engine::safety`, and `not_supported` adds a warning before destructive actions but never blocks
  enable, restore or Recovery. Anonymous reports are on by default, opt-out, and a no-op unless
  the build sets `ATVOPT_TELEMETRY_URL`; payload and redaction are pure
  (`engine/telemetry.rs`), the queue and upload are `crates/core/src/telemetry.rs`, and the
  frontends report outcomes from their single invoke wrapper via `shared/telemetry.ts`. Error
  codes shown to users and sent in reports come from one table, `shared/errors.ts`. Schema 2
  (2026-11-02) adds `diagnostic` events for scans and TVs that found nothing (`diag` built by the
  pure `engine/telemetry_diag.rs`), desktop-only redacted log excerpts (`engine/log_redact.rs`,
  20 a day), the support ID (`support_id` in `telemetry_settings`, the install id while reports
  are on) and desktop Send logs (`upload_diagnostics` → `POST /v1/diagnostics`, works with reports
  off). Report a bug › Send to developer (`send_bug_report`, 2026-11-22) posts the same body as
  schema 2 `kind: "bug"` with the user's description scrubbed by `log_redact::redact_note`; the
  pure builder is `engine/bug_report.rs`, the post `telemetry::post_upload`. The phone app sends no
  logs: its Play Data safety form doesn't declare them. Its Report a bug sends a description and a
  short summary only (`mobile/DATA-INVENTORY.md`). Find a user's
  data with `telemetry-worker/scripts/support-lookup.sh <support-id>`. See
  `v2/README.md` "Telemetry and support tiers". The backend has been live since 2026-11-01
  (`telemetry-worker/README.md` "Production"). `device-support.json` is the only tier list: the
  `support-tiers-sync` workflow pushes it to the Worker on merge, and a weekly workflow rewrites
  the "Device support report" issue with suggested moves. Change a tier only by a PR to that
  file with today's `updated` date and a `support.rs` test (`../docs/DEVICE-SUPPORT.md`).
- **TV evidence** is a three-way value (`tv | not_tv | unknown`); only `not_tv` blocks a row. Do
  not re-introduce "unknown means phone" — that was #120.
- **5-tier safety & package guidance (2026-12)**: `engine::safety` classifies apps across five
  tiers (`NeverDisable`, `HighRisk`, `Caution`, `Safe`, `Unknown`), and every entry in
  `crates/core/data/app-lists/*.json` carries an explicit `AppCategory`. Both desktop and mobile
  group TV features separately (`Caution & High risk`, collapsed by default on mobile), use calm
  neutral badges on `Caution`, and compute a lazy `"No recent use"` chip from `dumpsys usagestats`
  (`v2/shared/usage.ts`).
- **Android TV Remote v2, mDNS & Wake-on-LAN (2026-12, mobile)** — mobile adds
  `v2/crates/atv-remote2` for no-ADB Remote-only setup/control (`mobile/HANDOFF.md`), mDNS
  rediscovery on verified `ro.serialno`, and offline Wake-on-LAN (`wake_device`).
- **On-TV Companion APK Phase 1 (#490, untested on physical TV hardware)** — pure engine rules
  live in `crates/core/src/engine/tv_companion.rs` (zero I/O) and shared commands in
  `crates/core/src/commands/tv_companion.rs` (`companion_status`, `launch_companion_on_tv`,
  `verify_companion_apk_file`). Desktop `SideloadTab.svelte` (`install_companion_apk` with TOCTOU-safe
  staging, full-file SHA-256 verification, and `com.atvoptimizer.mobile` manifest check) and mobile
  `Sideload.svelte` offer one-tap companion install and launch on a connected TV. Android
  `ATVOPT_DISTRIBUTION=tv-sideload` merges `src/tvSideload/AndroidManifest.xml` (optional Leanback,
  `LEANBACK_LAUNCHER`, 320×180 `tv_banner.png`) while leaving `ATVOPT_DISTRIBUTION=play` untouched.
  Mobile detects `UI_MODE_TYPE_TELEVISION` (`DeviceFormFactor.kt` + `tv_runtime_info`), activates
  the 10-foot landscape D-pad UI (`tvMode.svelte.ts` + `TvNavRail.svelte`), and wires local self-ADB
  (`wireless_connect_self` on `127.0.0.1:5555` / Wireless Debugging port; explicitly refused on Fire
  OS). Architecture notes: [`docs/TV-COMPANION-RESEARCH.md`](../docs/TV-COMPANION-RESEARCH.md).

## Roadmap

- Open backlog and feature ideas: [GitHub issues](https://github.com/bryanroscoe/shield_optimizer/issues) (including [#459](https://github.com/bryanroscoe/shield_optimizer/issues/459) and [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460)).
- ATV Optimizer for Android: [`mobile/HANDOFF.md`](mobile/HANDOFF.md).

## Known deferred items

- **Screen recording and mouse mode** — tracked in [#459](https://github.com/bryanroscoe/shield_optimizer/issues/459).
- **Code signing and update-key custody** — builds are unsigned on macOS and Windows. The
  reasoning is in the root `CLAUDE.md`; setup notes are at the top of
  `.github/workflows/v2-release.yml`.
- **Frontend audit** — `npm audit` reports one low advisory, `cookie` 0.6.0 via SvelteKit
  (GHSA-pxg6-pf52-xh8x). The fix needs `cookie` ≥0.7.0, outside SvelteKit's supported range, so
  don't force an override; re-audit before each release.

## Invariants + release process

See **`CLAUDE.md`** (or `AGENTS.md`, a symlink to it) at the repo root — architecture
invariants, safety-gate rules, release script usage, and MSI versioning notes are all there.
