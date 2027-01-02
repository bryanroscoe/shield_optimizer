# ATV Optimizer (mobile) — HANDOFF

Read this top-to-bottom before doing any mobile work. It is the authoritative description of the
current state. Open tasks live in
[GitHub issues](https://github.com/bryanroscoe/shield_optimizer/issues) (including
[#459](https://github.com/bryanroscoe/shield_optimizer/issues/459) and
[#460](https://github.com/bryanroscoe/shield_optimizer/issues/460)). Companion docs in this directory:

- [`LIFECYCLE-EVIDENCE.md`](LIFECYCLE-EVIDENCE.md) — the app-restart report (#105): host matrix and
  the physical evidence still needed.
- [`PAIRING-PLAN.md`](PAIRING-PLAN.md) — the Android 11+ code-pairing protocol and its manual test.
- [`RELEASE.md`](RELEASE.md), [`LICENSING.md`](LICENSING.md),
  [`ANDROID-DEPENDENCIES.md`](ANDROID-DEPENDENCIES.md), [`DATA-INVENTORY.md`](DATA-INVENTORY.md) —
  signing, offline license keys, Android notices and the privacy-disclosure inventory.
- [`BILLING-IMPLEMENTATION-PLAN.md`](BILLING-IMPLEMENTATION-PLAN.md),
  [`BILLING-COMMAND-MATRIX.md`](BILLING-COMMAND-MATRIX.md) — Play billing (v1 built) and the current
  Free/Pro gate of every command.
- Export/import storage behavior is in [`DATA-INVENTORY.md`](DATA-INVENTORY.md) (archived pre-ship
  docs are listed in [`docs/ARCHIVE-INDEX.md`](../../docs/ARCHIVE-INDEX.md)).

## Status

Preparing 0.2.0. The Play notes are staged and hidden from earlier builds. Automatic reconnects use saved signatures without offering a public key. A tap can still request approval. For #442, confirm on SHIELD after a network change and a cold launch. This prevents an automatic offer but doesn't explain why the TV rejected a saved key.

Diagnostics refreshes after reconnects and switches, including with Live off (#580). Remote names the ADB TV when the selected Wi-Fi remote has no verified link to it (#583). Recheck both with two TVs. The experimental companion needs a separate APK and a physical installation check.

Authorization diagnostics now distinguish an RSA public-key offer from the TV accepting a
signature/TLS certificate or accepting a connection after an offer. A bounded app-private
`adb-auth-history.json` remembers local public-key and verified-TV digests across restarts;
only fixed continuity/auth/source/result values reach `adb_auth_offer`, `adb_auth_result` and
`adb_auth_reauthorization` support events while reports are enabled. Recovery and auxiliary
connection origins are labeled separately. An offer is not proof that a TV displayed a prompt,
and accepting it is not proof that “Always allow” was selected or persisted. See
`../telemetry-worker/README.md` authorization diagnostics for interpretation and limits.

Saved-TV reconnects verify a known hardware serial on the candidate socket before it becomes active.
Manual PIN pairing can finish without a connect port and point the user to discovery or manual connection.
Support and privacy is available during setup. Public reports include app/platform data and recent
connection outcomes. Full reports and debug logs are for private support.

Discovery shows a current, unambiguous advertised name above a differing saved label, marked
“Advertised · saved as …”. Saved names/storage and connection identity are unchanged. The extra
label requires all current adverts to match the saved hardware serial and no conflicting live
identity at that host, including a different port. Missing/conflicting/lost metadata removes the
extra label; it is never identity proof. Fixture upgrade tests cover legacy “Android TV” labels
and intentional room labels. Physical post-update discovery remains to be checked.

Manual retained-candidate runtime QA is implemented in `.github/workflows/mobile-16kb-runtime.yml`.
It verifies the provenance and APK/AAB hashes of a successful signed main or mobile release build,
then tests the unchanged APK on an Android 16 x86_64 emulator reporting actual 16384-byte pages. It records native
loading and rendered onboarding on cold launch/restart, without Play credentials or publication.
The workflow itself is not a runtime pass; inspect a successful exact-candidate receipt. ARM64,
Play splits, physical phone/TV and purchase gates remain separate. See `RELEASE.md` for dispatch,
cost bounds and fail-closed KVM/disk/license prerequisites.

Google Play rollout is authorized (2026-11-03). Public support/privacy contact:
`bryanroscoe+atv@gmail.com`. More → Privacy links the Worker's `/privacy` policy and shows a
copyable installation Support ID while reports are on. `npm run store-assets` produces the
Play listing's eight captioned portrait screenshots, icon, feature graphic and a review sheet in `store-listing/`, with
copy and alt text in `listing.json`. Verify the deployed policy, signed Android artifact,
Console setup and physical/purchase matrix separately; these changes do not clear those gates.

Fire OS launcher switching (#499) is wired on mobile alongside desktop: `fire_os_launcher_status`
and `install_verified_launcher_apk` (using the single-file 512 MiB `launcher_apk` SAF picker —
never downloading APKs in-app, per Play policy) are Free; `enable_fire_os_launcher` checks Pro
(`LauncherTakeover`) before showing the explicit accessibility consent dialog and verifies the
installed APK's signature on the TV before granting access; and `disable_fire_os_launcher`
(undo / Finish undo) stays Free whenever the component is registered, settings are unreadable,
or a global accessibility restore is pending. When Fire OS detection itself is unknown or fails,
the Launcher screen pauses with Retry instead of falling back to Google TV controls; when
accessibility settings can't be read, it says so with Retry, marks no launcher active and offers
only the free Turn off. Tracking persists strictly by verified hardware ID (never IP/address).
Fire TV stays `not_supported` and remains untested on real Fire TV hardware; snapshots do not
capture accessibility settings and skip Android Home switching on confirmed Fire OS targets.
Fire OS tools (`open_app_details`, `open_fire_os_setting`, `list_fire_os_uninstallable_apps`,
all Free) are mounted in `Launcher.svelte` via `FireOsToolsSection.svelte`; `Optimize.svelte`
skips `0.5×` animation scaling on Fire OS (avoids the Fire OS 8 side-menu bug), and Apps /
`AppDetailSheet` suppress Play Store links and Play-only uninstalls in favor of reversible
Disable and native App Info on TV.

2026-11-22, Bryan: "It's all been managed on a real phone I'm in open beta testing. Assume that everything has been tested at this point." The per-gate notes below were not individually updated; treat their "not yet verified on hardware" wording as predating that statement.

The latest Android tag is `mobile-v0.1.8`: its
[run](https://github.com/bryanroscoe/shield_optimizer/actions/runs/47613596542) verified and
submitted versionCode `1027` from `7209fc41` to Internal and Closed testing on 2026-12-06, with the
What's new in `store-listing/whats-new/0.1.8.txt`. Tag runs take the next free versionCode, since `mobile-internal`
builds use codes between releases. Play `0.1.1` / `1001`
(binary source `33a215d`) was installed from Google Play on
a Pixel 10 Pro running Android 17 on 2026-11-05. Native startup and discovery of four LAN
endpoints passed. Phone-to-TV authorization, connected features and Play billing acceptance
remain incomplete. A physical SHIELD received authorization requests without displaying its
dialog. An owner-approved restart completed; a fresh connection is still unverified. Do not
describe the connection as fixed.

2026-12-07: production access applied for in Play Console, after the closed test Google requires
of a new personal account ran on the closed track `alpha` (tester Google Group
`atv-optimizer-testers`). Google granted it on 2026-12-08, and the production rollout went live on
2026-12-15. The release path is unchanged: every `mobile-v*` tag still goes to Internal and
`alpha`, so the closed testers keep getting each build first, and production gets a release only
when the owner asks: an agent promotes the tested build over the Play API (mode `promote` of
`mobile-play-release.yml`; `RELEASE.md`, "Production releases"). Public
copy no longer recruits testers; the user guide is [`SETUP-GUIDE.md`](SETUP-GUIDE.md) (formerly
`TESTER-GUIDE.md`), published at <https://bryanroscoe.com/atv-optimizer/testing/>.

A real arm64 debug APK compiled on
2026-11-03 with JDK 21, SDK 36 and NDK 28.2, including the Kotlin Play Billing plugin. That
qualification predates the new privacy UI bundle and is not a signed Play candidate or device
acceptance. The resolved Android runtime graph and upstream notices are now captured in
`android-runtime-inventory.json` / `android-runtime-notices.md`; compare the final release.

**The full phone/TV acceptance matrix remains open.** Play 1001 covered startup and discovery.
The current candidate needs its own connected-behavior evidence. Earlier device
sessions (a Pixel 10 Pro against two Nvidia Shields) proved the transport, the fast-remote channel
and legacy network-debugging connect, but they predate most of today's code. Everything else
described here rests on host evidence: Rust unit tests, and a browser suite that drives the real
Svelte screens against a mocked Tauri layer. That is worth a lot, but it is not a device. Never
describe a mobile behavior as device-verified unless a physical session actually exercised it.

The open physical gates are GitHub [#93](https://github.com/bryanroscoe/shield_optimizer/issues/93)
(saved-TV discovery and reconnect), [#105](https://github.com/bryanroscoe/shield_optimizer/issues/105)
(the app-restart report), and [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460)
(code pairing, fast-remote Phase 4, and remaining mobile verification).

Optimize recognizes reviewed package identities from shared `common.json` as optional Disable-if-unused suggestions (129 reviewed fixture entries across `v2/tests/fixtures/reviewed-optimize-packages.json`). Each retains default Keep and explicit Restore selection; no source-profile matching is involved. Reviews follow the [review process](../../docs/OPTIMIZE-CATALOG-REVIEW-PROCESS.md) from [initial two-agent review](../../docs/OPTIMIZE-CATALOG-REVIEW-2026-11-05-BATCH-2.md) through the latest [2026-12-30 batch](../../docs/OPTIMIZE-CATALOG-REVIEW-2026-12-30.md), which adds optional Caution Disable suggestions for Mediaset Infinity Italia TV (`it.mediaset.infinitytv`), Crave (Google Play) (`ca.bellmedia.cravetv`), Joyn (`de.prosiebensat1digital.seventv`), Curiosity Stream (TV) (`com.curiosity.curiositystream.androidtv`), 9Now (`au.com.ninenow.ctv`), and Okko (`ru.more.play`, `play_store: false`), and holds `com.sony.dtv.b2b.hotelmode`, `com.sony.dtv.demomode`, `com.tcl.gallery`, `com.tcl.gamebar`, `com.tcl.hearaid`, `com.emotn.browser`, `com.tencent.qqmusictv`, and `com.peacock.peacockfiretv`.

## 1. What this is

A phone/tablet app (**Tauri 2 + Rust + Svelte 5**, in `v2/mobile/`) that drives an **Android TV
over wireless ADB** with no PC: debloat, optimize, launcher, tweaks, snapshots, files, APK
backups, remote and diagnostics. Product name **ATV Optimizer**. It is distributed **freemium as
source-available software with distribution rights reserved**, which constrains the transport (§2). It shares the audited engine
(`v2/crates/core`) with the desktop app (`v2/src-tauri` + `v2/src`); the rule is *reuse the
desktop, keep core aligned, never fork it*.

Mobile has desktop parity for Optimize (search, app sheet, desktop's recommendation defaults; no
Select all, Keep all, Restore's Re-enable all disabled, a per-row note on how an uninstalled app
comes back, on-demand `Disable or uninstall` `?` help via `RemovalHelp.svelte` matching desktop's
inline filter help [#459], and a post-run offer to save a snapshot; as of desktop #333, 2026-11-08),
Diagnostics (Suggestion column; a process counts as an app only once the TV confirms the package is
installed), Snapshots (marked Beta; Preview restore with a Now column that names a skipped Home app
and packages kept on for Home with the core's reasons; Delete names the snapshot), Apps (Recognised
section, storage details, Report this app, long-press menu, on-demand `Disable or uninstall` `?`
help [#459]), Launcher (Setup Wraith card, set any
app as Home, a separate confirmed Disable stock launcher step that stays off while the Home app is
unknown, source links on every launcher, re-read after every action), Tweaks, and Files (find app
backups via shared core `commands::files`, copy to phone, TV-side delete under `/sdcard`). Every
app sheet (Apps, Optimize, Diagnostics) shows the TV's support-tier warning before a removal and
offers Report this app, Research sources and Back up APK (into app-private storage, listed on
Backups; no export). A scan that finds nothing opens connection help.
Save a copy and Share (2026-11-08) export one screenshot (Dashboard preview) or one pulled file
(Files › Copied this session) through Android's create-document picker or share sheet:
`src-tauri/src/export_commands.rs` confines the source to `screenshots/` and `downloads/`, and the
atv-adb Kotlin plugin runs the system UI. The FileProvider now maps only `cache/exports/`. Not yet
run on a phone (`DATA-INVENTORY.md`, [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460)).
Import (2026-11-09) is the other direction: Files › Upload to this folder and More › Install APK
open Android's open-document picker (`AdbPlugin.pickDocuments`), which copies the picked files into
`cache/imports/import-<n>/` (32 files, 64 GiB; 2 GiB for APKs). `src-tauri/src/import_commands.rs` names and checks
the copies, hands the screen an opaque batch id, pushes one file at a time into the `/sdcard` folder
being browsed (asks before replacing a file, never replaces a folder, checks the size on the TV),
and installs an APK set with `install -r` / `install-multiple -r` through the helper Backups restore
uses, judged by core `install_outcome`. Install APK shows the native-code ABIs (read from the ZIP
directory by core `engine::apk_abis`, which desktop's `inspect_apk` rule now shares) against the
TV's, and links to the shared popular-sideloads list. It can't show the package id: that needs the
binary manifest decoder desktop uses, a new Rust dependency on the phone. Free. Not yet run on a
phone.
Routine explanations sit behind help controls, per the repo's "disclose help on demand" rule:
screen-wide help in `HelpSheet` (a "?" bottom sheet) and a row's own explanation in `Unfurl`
(Optimize's "If you remove it", which unfurls in place and opens by itself when someone chooses
to remove a Caution or Unknown app).
Links open in the phone's browser through `tauri-plugin-opener`, scoped to http/https.
Device logs (More › Device logs) reads the same bounded logcat snapshot as desktop's Logs tab
through core `commands::logcat::read_device_logs` and the shared `v2/shared/log-poller.ts`; it never
saves or uploads them. More › Shell (`src/screens/Shell.svelte`, Pro, 2026-11-22) is desktop's Shell
tab: core `commands::shell::run_shell` with the same lexical gate and bounds, the presets from
`v2/shared/shell.ts`, local bookmarks, and Run enabled only after a per-TV risk acknowledgment
kept by hardware id. A TV without a verified id can't use it: the phone's ADB refuses to run
commands there, so the box stays off. The debug log redacts the command. Not
yet run on a phone.

More › Help › Report a bug (`BugReportSheet.svelte`) offers three routes. Send uploads the
previewed description and redacted summary without logs. Email opens a draft with the private
report, including a debug log excerpt. GitHub opens a public issue form with the limited public
report. Sending unreviewed preinstalled apps for catalog review is a separate opt-in upload.
See [the data inventory](DATA-INVENTORY.md) for the fields each route shares. The bug report
upload still needs a physical phone check.

Not on mobile yet, and why: export of APK bundles and snapshots needs its own format and privacy
decisions; Install APK can't read an APK's package id or say whether it is already installed (see
above). Desktop's Send logs upload
(`upload_diagnostics`) is not offered on the phone (owner decision); Report a bug sends a
description and summary, never a log. What's New (`WhatsNewSheet.svelte`, `src/lib/whatsNew.ts`)
bundles `store-listing/whats-new/*.txt`, opens once after an upgrade, and is reachable from
More › About › What's new.

## 2. Transport

- **`WirelessAdb`** (`src-tauri/src/wireless_adb.rs`) implements the shared `AdbDriver` trait on top
  of the vendored, MIT-licensed, pure-Rust **`adb_client`** (`v2/vendor/adb_client`, upstream by
  Corentin Liaud / `cocool97`; every local change is listed in its `SHIELD-OPTIMIZER-PATCH.md`).
  It talks straight to the TV's adbd: no adb binary, no adb server. Blocking calls run on
  `spawn_blocking`.
- Capabilities: `shell` (shell-v2 framing for real stdout/stderr/exit status, chosen by the
  negotiated `shell_v2` feature, shell-v1 fallback for older devices), `raw_bytes` (`exec:` when
  v2 is missing), synthesized `devices`/`disconnect`/`reboot`, push/pull and
  `install`/`install-multiple` through `raw_transfer`, and dedicated byte-stream services (used by
  the fast remote). `forward`, `connect`, `pair` and `spawn` through `raw` are unsupported.
- Auxiliary ADB connections (transfers, bounded shells, Remote and screen services) use signatures
  only. If the TV no longer trusts the key they fail with approval guidance instead of raising
  surprise TV prompts. Explicit connection requests can still ask for approval.
- A persistent RSA key is generated in `app_data_dir` (`ensure_adb_key`, PKCS#8 PEM). The first
  connect prompts "Allow debugging" on the TV; later connects are silent.
- Every read is bounded: 30 s shell inactivity (180 s for installs/clears), a 120 s safety net
  inside the vendored crate, a 5 s TCP connect. Only socket-level errors evict the connection; a
  missing remote file does not. Readers skip a bounded number of stray packets from finished
  streams, locks recover from poisoning, and the device identity is mirrored outside the device
  mutex so status calls never wait behind a running command.
- Every connection, dedicated streams included, runs its whole CNXN/TLS/AUTH handshake under one
  30 s deadline and negotiates features and the payload limit from the TV's CNXN
  (`ADBTcpDevice::connection_info()`). Sockets get `TCP_NODELAY` and keepalive, so a vanished TV
  fails a silent read after about 30 s. Only an explicit TLS alert refusing our key is
  `TlsAuthRejected`, shown as pairing guidance; a hang-up during or right after the TLS handshake
  is `TlsConnectionClosed`, whose message only suggests pairing again if it keeps happening.
  Details: `vendor/adb_client/SHIELD-OPTIMIZER-PATCH.md` (2026-11-04).
- Hot read paths (health, apps, optimize, launcher, display) are one sentinel-batched shell each
  (`crates/core/src/adb/batch.rs`).
- **The Kotlin plugin (`tauri-plugin-atv-adb/`) is mDNS discovery plus a network-change watch**
  (Android `NsdManager` and `ConnectivityManager`, no third-party native libraries). Below API 34
  it resolves one service at a time (NsdManager rejects concurrent resolves with
  FAILURE_ALREADY_ACTIVE), with a 1 s per-resolve timeout and retries; API 34+ uses one
  `ServiceInfoCallback` per service. Results are keyed by instance name and type, prefer IPv4,
  keep IPv6-only TVs as bracketed hosts, and drop this phone's own advert. A scan requested while
  one runs joins it. Below T-extensions 7 (Android 12 and below, un-updated 13) a scan holds a Wi-Fi
  multicast lock, which the NsdManager docs require there. A discovery type that fails to start is
  reported as an error when nothing was found, never as "no TVs". On Android 14+ optional Cast
  discovery (`_googlecast._tcp`, TXT `fn`) supplies current-scan friendly display names by intersecting
  resolved addresses with an ADB advert; Cast-only services never become connection targets or
  count as found TVs. Missing, malformed or conflicting names show "Name unavailable". Raw ADB
  instances remain intact for serial recognition, and advertised labels never establish saved-TV
  identity. Lost services and completed scans reject late updates; Cast discovery failure does
  not report an ADB discovery failure. Older phones browse only ADB services: an optional Cast
  lookup could otherwise hold their single resolve slot and hide TVs. They retain saved or
  meaningful ADB names, with the same honest fallback. Before authorization, the selected name stays visible with
  its endpoint through connection progress and errors.
  `wireless_discover` then fills any missing `friendly_name` from the TV's Cast endpoint
  (`GET http://<host>:8008/setup/eureka_info`, `core::net::cast_display_name`, parser in
  `engine::cast_name`): LAN IPv4 only, 1.2 s per host and 1.5 s in total, only `name` is read,
  display only, never overwriting an advertised name. The TVs reject HTTP/1.0 and keep HTTP/1.1
  connections open, so the reader stops at the end of the body.
- **Legacy network debugging (`:5555`, no code) is the proven path.** Android 11+ code pairing is
  implemented in the vendored crate (`vendor/adb_client/src/message_devices/tcp/pairing/`) and wired
  through `WirelessAdb::pair`. It passed against the Android TV 14 emulator's real adbd on
  2026-11-04 (pair, wrong code, TLS connect with no prompt) but not yet on physical hardware or
  from the app UI. Onboarding keeps pointing users at Network debugging as the fallback until
  `PAIRING-PLAN.md`'s manual test passes on a Pixel and a Google TV.
  BoringSSL's SPAKE2 is a bespoke variant that is wire-incompatible with the RustCrypto `spake2`
  crate, so it is implemented directly on `curve25519-dalek`.
- **No GPL code, anywhere in the transport.** The app is source-available with distribution rights
  reserved (not GPL-compatible), so GPLv3 libraries such as `libadb-android` are out. Google's prebuilt platform-tools `adb` is not an option
  either: it is a host binary (no Android arm64 build), and the Android SDK License Agreement
  (§3.4) bars redistributing it. Pairing was written clean-room from Apache-2.0 sources (AOSP
  `packages/modules/adb`, BoringSSL `spake25519.cc`) and permissive crates. `cargo about`
  generates the notices (`scripts/gen-notices.sh`); rerun it when adding a crate and keep the GPL
  family out. These licensing conclusions are engineering judgment, not legal advice; have counsel
  confirm them before public sale.
- **Phone volume keys** control the TV only on the live Remote screen, while focused and without
  a modal or text input. Native interception expires after 1.6 seconds without a frontend renewal
  and clears on pause. Presses use the normal bounded queue and session generation checks.
  Simulated and JVM tests do not establish physical phone/TV acceptance.
- **Volume note** (`components/VolumeRouteNote.svelte`, desktop's own copy in `src/lib/components/`,
  shared polling in `v2/shared/volume-route.ts`): volume keys reach the TV or receiver only when the
  streamer forwards them over HDMI-CEC. `volume_route` reads that over ADB (pure rules in
  `engine/volume_route.rs`), and a note under the volume buttons says when it is reported off, with
  **Volume setup** (`open_volume_setup`, the Shield's infrared or HDMI-CEC choice) or Settings on
  other streamers. An unset or unreadable value shows nothing. The phone shows it only while ADB is
  connected to the TV on screen, whichever transport sends the keys, and reads again every 5 seconds
  while it shows. The reading came from one real Shield; the note and button aren't verified on a TV.
- **Fast remote**: a scrcpy control-only channel over its own authenticated connection, with
  transparent same-request fallback to `adb shell input`. Android keeps the channel through a
  30-second background grace (remaining Phase 4 device checks tracked in
  [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460); archived plan in
  `docs/ARCHIVE-INDEX.md`).
- **Android TV Remote Protocol v2 (`v2/crates/atv-remote2`)**: clean-room Google Polo pairing (TCP
  6467) and Remote v2 control/IME/app-link channel (TCP 6466) over `tokio-rustls` + `ring` (zero
  `aws-lc-sys`, zero GPL). Each TV is identified by its TLS Server SPKI SHA-256 fingerprint
  (`r2:...`), persisted alongside client identity in `remote2_manager.rs` (kept out of Android
  backup/transfer in `res/xml/data_extraction_rules.xml`), and discovered via `_androidtvremote2._tcp.`
  in `tauri-plugin-atv-adb`. All 15 `remote2_*` commands are Free-gated. When an ADB session is
  also connected, `remote2_verify_adb_link` proves same-hardware identity via a host-initiated ADB
  loopback/SPKI check before merging TV Switcher rows; `remote_lifecycle.rs` calls
  `Remote2Manager::suspend()` on background transitions.
- **Opening apps from Remote**: `PinnedAppsDock.svelte` shows up to eight pins (`MAX_PINS` in
  `v2/shared/remote-shortcuts.ts`, shared with desktop) and `AppsSheet.svelte` opens or pins any app.
  `src/lib/tvApps.ts` keeps the last list read over ADB in `atvopt.tvApps.v1` (8 TVs, 400 apps each,
  256K characters), filed only under the hardware id the TV reports again after the read. The Wi-Fi
  remote shows that list with its date when the saved TV has a verified `adbLink`; otherwise it shows
  `COMMON_TV_APPS` without claiming they are installed. The list is only read when the sheet is opened
  or a pin needs a name. Remote v2 doesn't confirm a launch, so the app never says "Opened" for it.
  Simulated tests only; not yet run on a phone and TV.

## 3. Behavior that must not regress

- **Saved-TV identity.** A verified hardware id is the only identity that crosses endpoints;
  never merge, rename or forget on IP evidence alone. `normalizeHardwareId` in `lib/identity.ts`
  (trim; empty or `unknown` in any casing is no id, matching desktop's `idKey`) is the one rule.
  Scan rows are one per stored TV, never per address. An id-less row gets its own random `localId`
  and matches only its exact endpoint. When two or more id-less rows share the connecting endpoint,
  `rememberDevice` writes nothing, because which one reconnected is unknowable. Id-less rows carry a
  soft `fingerprint` (model/manufacturer/codename/friendly name); a clear model or manufacturer
  disagreement records the connection as a new row and raises `session.identityNote` ("A different
  device is now at this address."), shown globally from `App.svelte`. A fingerprint can only rule a
  match out, never verify one, and a missing field is unknown rather than a mismatch.
  `savedDeviceIsLiveConnection` is the one check for "this saved row is the live connection". The
  silent one-shot recovery runs the same identity check as an explicit reconnect.
- **Mobile data alone.** Setup (Find your TV, pairing, connecting, the saved-TV picker), Devices
  and the lost-TV banner show a nonblocking note when the phone reports `cellular_only`: connect
  phone and TV to the same Wi-Fi, or another local network they share. The plugin's
  `PhoneNetworkWatcher.kt` tracks every network (VPNs included) with `ACCESS_NETWORK_STATE` only,
  never the Wi-Fi name or location; `PhoneNetworkClassifier` warns only when the default and every
  other network are mobile data alone and no other interface has a private address (a hotspot or
  tether). Wi-Fi or Ethernet beside mobile data, a VPN, offline and anything unreadable say
  nothing. Pushed as `phone-network`, read fresh by `phone_network` on launch, resume and setup
  screens (`lib/phoneNetwork.svelte.ts`), and every 10 s while shown (a hotspot started from the
  notification shade fires no callback). Entering cellular-only waits 2 s for a Wi-Fi handover.
  Nothing is blocked, and billing never shows it. Tests: `PhoneNetworkClassifierTest.kt`,
  `tests/cellular-setup.test.mjs` (browser, simulated).
- **Connection lifecycle.** Any error carrying the backend's "Connection to the TV was lost"
  prefix flips the session (`lib/connectionEvents.ts`): one silent redial of the same TV, then the
  global `ConnectionBanner` (Retry / Switch TV). A 45 s heartbeat probes while the app is visible,
  and so does a change of the phone's default network (`network-changed`, from the plugin's
  `ConnectivityManager` callback): 1 s after a new network or a lost address, 4 s after the network
  is lost with no replacement, debounced in `lib/networkWatch.ts`. A session that is already lost
  gets one more silent redial when a network comes back (`session.onNetworkChange`), since its
  first redial usually ran with no route; a loss alone, a heartbeat or a resume never spends one.
  A failed Retry while lost keeps the TV as lost (banner, name, network redial); it never turns
  green with no TV.
  Launch shows a saved-TV picker and auto-dials only when exactly one TV is saved and the last
  session wasn't ended by an explicit Disconnect (`atv.autoConnect.v1`), always naming the target
  with Cancel. "Add a TV" is a separate `addtv` route that never dials. The Android back button
  is Tauri's native `back-button` event (`onBackButtonPress`), registered only while Back has
  something to do (a pushed screen, a screen's own step back, an apply to swallow) and removed at
  the root so Android backgrounds the app with its state kept. Never go back through webview
  history on the device: Chromium skips entries pushed from `popstate` without a user gesture, so
  the second Back left the app. The spare-history-entry path remains only for the browser tests.
  A font or display size change must not recreate the activity (`fontScale|density` in
  `configChanges`); `MainActivity` passes the new font scale to the WebView's text zoom. Neither
  must a switch to a right-to-left language (`locale|layoutDirection`): recreating the activity
  dropped the TV session.
- **Oldest WebView.** The app needs Android System WebView 88 (`src/lib/webview-support.json`, also
  the Vite build target): Svelte's scoped styles use `:where()`, so older WebViews drop most component
  rules. Builtins newer than that are shimmed in `src/lib/webview-compat.ts` (`.at`,
  `crypto.randomUUID`), and `npm run build` fails when the bundle calls another one
  (`scripts/check-webview-compat.mjs`). Below 88 a plain ES5 script in `index.html` shows an update
  message, reports `unsupported_webview`, and `main.ts` never mounts the app. Before this, Android 11
  phones on their stock WebView 83 opened to a blank screen (`replaceAll` in Svelte's first render).
  `color-mix()` needs WebView 111. Its values use `var()`, so older engines accept them when parsing,
  then reset the property to its initial value when computing styles (transparent toasts, missing
  backgrounds and borders). `scripts/color-mix-fallback.mjs` (a PostCSS plugin in `vite.config.ts`)
  follows each such rule with an `@supports not (color: color-mix(…))` copy holding the same color
  precomputed from the static `:root` tokens. The build fails if a mix can't be computed or a token is
  redefined, and the bundle check fails if a `color-mix()` lacks its fallback. `.screen` falls back
  to `100vh` where `dvh` (108) is missing. Known cosmetic gaps below each version: `accent-color`
  (93; checkboxes and radios use the system accent), `:has()` (105; focus scrolling ignores the tab
  bar), `@container` (105; the tip jar stays two columns) and `overflow-x: clip` (90; onboarding can
  pan sideways on 88–89).
- **Reconnect safety.** The session generation is reactive. Launcher, app sheets and file actions
  discard reads, picker intent, polling and continuations when the generation or liveness changes,
  including a reconnect to the same endpoint. Tweaks keys screensaver originals by verified
  hardware id (falling back to connection generation), and multi-setting writes stop before the
  next write when the connection changes. A write already dispatched cannot be recalled.
- **Transport results claim only what the TV said** (vendored `adb_client`, see its
  `SHIELD-OPTIMIZER-PATCH.md`). An exit status comes only from shell v2 (`ShellExit::Code`); a v2
  stream that closes before its exit packet is `ShellExitUnknown`, never success, shown as "result
  unknown" unless the liveness probe also fails. Only the legacy shell on a
  TV without `shell_v2` is `Unreported`, which `wireless_adb.rs` maps to 0 so the output text is
  judged. Push, pull and install succeed only on the device's `OKAY` or `Success`; a sync `FAIL`,
  an install `Failure`, a stream the TV closes early, a phone-side file error or a v2 stream
  without an exit keep the connection, while lost framing (`ProtocolError` on every use after a
  mid-message failure) evicts it. Restores go through `raw_transfer` `install`/`install-multiple`
  (streamed to the package manager; staged `pm` only on TVs without `cmd`), not shell commands.
- **Never fake data.** Failed loads show an error with retry, never a fabricated healthy device or
  placeholder metrics. Safety tags come only from core `safety_info`; Unknown (uncatalogued) is
  distinct from unavailable (the lookup failed), and Unknown is never auto-selected.
- **Entitlement fails closed.** The default is Free; desktop opts into Pro explicitly. Shared Rust
  gates return `LOCKED:<feature>` before side effects, and `require_pro` runs after the safety
  check.
- Screenshots, pulled files, APK bundles and snapshots all land in app-private storage. Only a
  screenshot or a pulled file can leave, one at a time and only on the user's Save a copy or Share
  (`DATA-INVENTORY.md`). "Saved" is claimed only after the copy was written; Share claims
  only that the share sheet opened. Copy text never claims to have saved a file otherwise.
- **Support tiers claim only what the TV reported.** A tier comes from the connected TV's profile
  (`Device.support`), never from a saved row's address. Unreadable means `unknown` ("not verified"),
  and no tier relaxes a safety gate or blocks enable/restore/Recovery. The list is shared with
  desktop and changes only through `../../docs/DEVICE-SUPPORT.md`; the live copy the app fetches
  is synced from the same file, so never special-case a tier in mobile code.
- **Anonymous reports are opt-out and Rust-built.** The frontend only says what happened; Rust
  decides whether to send and redacts. Never add a field that carries a serial, address, TV name,
  package list or path. Data-safety answers follow `DATA-INVENTORY.md`. The report notice (with
  Turn off) shows during onboarding, before any report can be sent.
- **App data stays out of Android backup and device transfer.** That covers the TV-authorizing ADB
  key, report id, license and purchase cache: `allowBackup="false"` for Android 11 and lower and
  `res/xml/data_extraction_rules.xml` for 12 and up (`AndroidManifest.xml`).
- **Restore keeps a Home app and never re-enables anything.** Core decides; the plan's
  `launcher_disabled` and `packages_kept` and the result's `(kept: …)` entries are shown with their
  reasons. A preview with one of them never says the TV already matches the snapshot.
- **Remote-only onboarding, switcher, and error isolation.** `atv.launch.v1` + pure `bootStack()`
  decide synchronously whether startup lands on `remote` (`remoteAuto: true`) or `onboarding`,
  overridden by `LaunchTargetStore` when launched from the static `"Remote"` App Shortcut
  (`res/xml/shortcuts.xml`). Explicit Disconnect flips `remoteAuto` to `false`. `buildSwitcherRows`
  in `TvSwitcherSheet.svelte` and `linkedAdb()` / `adbFeaturesAvailable()` in `lib/remoteRoute.ts`
  merge or expose ADB features ONLY on verified `adbLink.hardwareId` (never matching IP alone).
  `canFallbackAfterRemote2Error` allows ADB fallback ONLY when `delivered === "not-sent"`, never
  replaying `"written"` or `"unknown"` frames. `isConnectionLostError` ignores every `REMOTE2_*`
  code so Remote v2 failures show only the inline Remote banner and never mount ADB `ConnectionBanner`
  or trigger `wireless_connect` redials.
- **Remote has one header line and never hides the app.** The TV dropdown (`TvSwitcherSheet`) and the
  connection dropdown (`ConnectionSheet`: Auto, Wi-Fi remote, ADB, Compatibility mode) are the only
  places either is chosen. With no ADB session every tab stays in place; `lib/adbGate.svelte.ts` says
  which screens need ADB, `App.navigate` opens `AdbNeededSheet` instead of an empty screen, and the
  router roots tabs under `remote` so Back never lands on an empty Home. Connecting from there keeps
  the transport choice and the launch screen when the ADB TV has the remote's verified hardware id;
  without a verified link the person picks the TV, and an address match is never enough.
- **5-tier safety & mDNS/WOL.** Apps render across 5 safety tiers with neutral `Caution` tags
  under collapsed `TV features · Caution & High risk` plus a lazy `"No recent use"` chip. mDNS
  rediscovery resolves saved TVs by verified `ro.serialno` when IPs change; Wake-on-LAN fires
  on explicit wake/offline-connect.
- **On-TV Companion APK Phase 1 (#490, untested on physical TV hardware).**
  `ATVOPT_DISTRIBUTION=play` stays completely untouched (`src/main/AndroidManifest.xml` keeps zero
  Leanback declarations and zero `VpnService`/daemon code). Building with
  `ATVOPT_DISTRIBUTION=tv-sideload` selects `src/tvSideload/AndroidManifest.xml` (`leanback` and
  `touchscreen` `required="false"`, `LEANBACK_LAUNCHER`, and 320×180 `tv_banner.png`). Runtime
  `UI_MODE_TYPE_TELEVISION` detection (`DeviceFormFactor.kt` → `tv_runtime_info`, Free) drives
  `lib/tvMode.svelte.ts` + `components/TvNavRail.svelte` + `html.tv-mode` 10-foot D-pad styles and
  spatial arrow-key navigation across Dashboard, Optimize, Apps, Diagnostics, and Snapshots (plus
  `?tv=1` and a More › Preferences toggle for verification) without changing the portrait phone
  layout. Local self-ADB (`wireless_connect_self`, Free) connects to `127.0.0.1:5555` (or Android
  11+ Wireless Debugging port) via `WirelessAdb` on stock Android TV / Google TV / NVIDIA SHIELD and
  explicitly refuses Fire OS loopback with a clear LAN-ADB explanation. `Sideload.svelte` offers
  one-tap "Install companion on this TV" (`companion_status`, `install_companion_apk` with
  `com.atvoptimizer.mobile` manifest + SHA-256 verification, `launch_companion_on_tv`, all Free).
- **Snapshot v4 absence is recorded, not applied.** The shared engine leaves every
  `absent_packages` entry unchanged because the saved TV's hardware identity is unverified.
  Preview names skipped apps. Explicitly disabled apps, tracked settings and Home protection
  retain their existing restore behavior; v1–v4 remain readable.
- **Review suggestions use Disable until installer provenance is verified.** `pm list packages
  -3` distinguishes non-system apps, not Play installs from sideloads. Default Keep, curated bulk
  defaults and explicitly confirmed Uninstall remain unchanged.

## 4. Licensing and commerce

- Implemented: signed offline license keys (`ATVOPT-<payload>-<signature>`, Ed25519, verified
  against public keys compiled in; `crates/core/src/license.rs`, `tools/atvopt-license`). The dev
  key `ATVOPT-PRO-2025` works in **debug builds only**. Private signing keys live in `~/.atvopt/`
  outside the repo; back up `~/.atvopt/license-signing-key.prod`. See `LICENSING.md`.
- Play submission (2026-11-01): Pro is $4.99. The $9.99 and $19.99 "Support me" tiers for the
  same Pro (2026-11-08) were retired on 2026-11-23 for a tip jar: consumable `atvopt_tip_2`,
  `_5`, `_10` and `_20` that grant nothing, shown only to Pro owners in Play builds as a quiet
  "Leave a tip" link on More's Licensing card. The tiers were never created in Play Console,
  so nobody bought one; the ids still count as Pro and stay reserved. Ko-fi stays out of the Play app; the README offers a Pro promo code to
  Ko-fi donors. Past Ko-fi supporters get Play promo codes. Since 2026-12-05
  other regions pay purchasing-power local prices (`store-listing/pricing/`); the ~$1 beta offer
  `beta-test-80` ended 2026-12-04. The closed test Google requires before production ran on
  `alpha`; production access was applied for on 2026-12-07 and granted on 2026-12-08 (see Status). Steps: `RELEASE.md`
  and `PLAY-CONSOLE-WALKTHROUGH.md`.
- EU Geo-blocking Regulation (EU) 2018/302 (Play Console notice, 2026-11-22): the app and Pro stay
  available in every EU country, and nothing in the app gates features or purchases on country,
  locale, SIM, network or IP. Checked 2026-11-22: the code has no such check, and the closed track
  `alpha` lists 177 countries including all 27 EU states. Uploads refuse a track missing an EU
  state, and the weekly `play-geo-check.yml` workflow checks every track and active product. Steps:
  `PLAY-CONSOLE-WALKTHROUGH.md` (requirements table, §3.3, §6.2).
- Implemented, not yet run against a real Play account: one-time Play Pro (`atvopt_pro`, or a
  retired support tier in `SUPPORT_PRODUCT_IDS`, which still counts) and consumable tips
  (`TIP_PRODUCT_IDS`, consumed only after verification, never Pro) through
  `tauri-plugin-atv-billing` (Kotlin, Play Billing Library 9.1.0) with on-device SHA1withRSA
  verification in `src-tauri/src/play_billing.rs` and the two-source entitlement in
  `billing_commands.rs`. Play builds (`ATVOPT_DISTRIBUTION=play`) hide offline key entry and the
  backend refuses keys. Build-time inputs and owner steps: `RELEASE.md`.
- Buy Pro and Restore purchases need Google Play, not a TV: setup's Find your TV and saved-TV
  picker (including after a reconnect fails) open the same `PaywallSheet` the Pro gates use, so a
  new install or a phone away from its TV can buy or restore. More's Licensing card is the other
  entry point. In sideload builds the sheet there says to enter a license key once a TV is
  connected instead of opening More, whose tabs lead to screens that need a TV.
- Snapshots post-update drift check & editable restore preview (#459, 2026-12-17): `save_snapshot` records verified `hardware_id` (`ro.serialno`, optional additive field keeping schema v4); `check_snapshot_drift` (Pro `Snapshot` gate, in `BILLING-COMMAND-MATRIX.{json,md}`) compares same-hardware-ID snapshots against the connected TV and refuses cross-device or unverified-ID checks; `Snapshots.svelte` shows **Check for drift** strictly when `normalizeHardwareId(snap.hardware_id)` matches the connected TV's verified `ro.serialno`, renders the drift summary card or clean-match callout with **Preview restore…**, and provides per-row apply/skip toggles in the restore preview modal (passing `SnapshotRestoreSelection` to `apply_snapshot`, filtered server-side through `filter_apply_plan` with `safety` and Home guards). Optimize's Free Restore (`enable_package` / `prepare_optimize`) remains Free.
- Free Optimize preview, Restore and 1 free Safe disable (2026-12-16): `prepare_optimize` is Free so Free users can inspect their TV's Optimize plan and re-enable disabled apps in Restore (skipping Pro animation tweaks). Mobile configures `AppState::with_free_disable_limit(1)` (`free_disable.json`, failing closed if unreadable/corrupt): Free users get one trial `disable_package` strictly for reviewed `Safe` non-launcher catalog apps (never launchers, active Home handlers, `Caution`/`High risk`/`Unknown`, or `uninstall_package`), serialized across concurrent calls and counted only after the TV confirms success.
- Planned, not built: bounded Free undo ([#459](https://github.com/bryanroscoe/shield_optimizer/issues/459)). Until it ships, copy
  promises only that re-enabling apps and emergency recovery are always free. `EntitlementPreview` is an isolated
  test-only reducer and does not authorize anything. `BILLING-COMMAND-MATRIX.json` is checked by
  `tests/entitlement-preview.test.mjs` against the registered commands.

## 5. Repo layout

- `v2/mobile/src/` — Svelte 5 frontend: `screens/` (`RemoteSetup.svelte`, `Onboarding.svelte`,
  `Remote.svelte`, etc.), `components/` (`TvSwitcherSheet.svelte`, etc.), and `lib/` (typed
  `api.ts`/`types.ts`/`remote2Types.ts`, the runes `session.svelte.ts`, `remote2.svelte.ts`, and
  `router.svelte.ts`, `remoteRoute.ts`, `launchMode.ts`, `savedDevices.ts`/`identity.ts`/`discoveryRows.ts`,
  `log.ts` debug ring buffer, `safety.ts`), `app.css` (design tokens + offline `@font-face`).
- `v2/mobile/src-tauri/src/` — `lib.rs` (builder + `generate_handler!`, license persistence),
  `wireless_adb.rs` (transport), `wireless_commands.rs` (`wireless_*`), `remote2_manager.rs` +
  `remote2_commands.rs` (Remote v2 state, SPKI pinning & IPC), `file_commands.rs`
  (remote listing, pull, find/delete via core, APK backup/restore with core
  `engine::install_outcome`, and the startup cleanup of interrupted pulls and manifest-less backup
  bundles), `remote_lifecycle.rs` (Android background grace + Remote v2 `suspend()`), `scrcpy_resource.rs`.
- `v2/mobile/src-tauri/gen/android/` — the generated Android project, tracked **with hand edits**
  (icons, `AndroidManifest.xml`, `strings.xml`, `res/xml/shortcuts.xml`, `build.gradle.kts`
  signing config). Don't rerun `tauri android init`; it would overwrite them.
- `v2/mobile/tauri-plugin-atv-adb/` — the mDNS discovery and network-watch plugin (Kotlin
  `NsdManager`/`ConnectivityManager` + thin Rust). Its pure logic has JVM tests
  (`android/src/test/`); Android smoke and release CI run them and retain JUnit reports.
- `v2/mobile/tauri-plugin-atv-billing/` — the Google Play Billing adapter (Kotlin + thin Rust; no
  entitlement decisions).
- `v2/vendor/adb_client/` — vendored MIT transport, outside the Cargo workspace.
- `v2/tools/atvopt-license/` — license key generator/issuer/verifier CLI.
- `v2/crates/core/` — the shared engine and commands. **Keep `engine/` pure; keep it aligned with
  desktop.**
- Design source of truth: `~/Downloads/Shield Optimizer mobile design (1)/ATV Optimizer Mobile.dc.html`
  (20 screen sections; lime `#C9F24E`, Geist/Geist Mono). The `claude_design` MCP is not available
  here; work from the downloaded folder.
- Launcher icon and in-app BrandMark share one artwork, `src-tauri/icons/icon.svg`: an ink TV outline on
  flat-bottomed feet with three solid fader tracks and pill knobs, on a lime gradient (`#DCFF6E` to
  `#B9E640`). It replaced the filled-TV glyph on 2026-11-23. The gradient is the icon's only; the UI
  accent stays `#C9F24E`.

## 6. Validation

From `v2/`:

```
cargo fmt --check
cargo clippy -p atv-optimizer-core -p atv-optimizer -p atv-optimizer-mobile \
  -p tauri-plugin-atv-adb -p tauri-plugin-atv-billing -p atvopt-license --all-targets -- -D warnings
cargo test -p atv-optimizer-core -p atv-optimizer-mobile -p atvopt-license
cd vendor/adb_client && cargo test --lib      # the vendored crate is outside the workspace
```

From `v2/mobile/`: `npm run check` (0 errors / 0 warnings), `npm run build`, `npm test` (the
browser suite: real screens, mocked Tauri). `node --test tests/lifecycle/reproduce.mjs` runs the
lifecycle matrix. CI (`.github/workflows/v2-tests.yml`) runs the Rust workspace, the vendored
tests and the mobile check/build/test. The separate `mobile-play-release.yml` smoke job builds
the four-ABI Android artifacts and runs Kotlin JVM tests for mobile/shared input changes on
PRs and `main`. It uses throwaway signing inputs and never uploads. Real release jobs repeat
the Kotlin tests before upload; neither workflow replaces physical-device or Play billing QA.

Android-target clippy works with the NDK clang exported as `CC_aarch64_linux_android` /
`CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER`. If you add a Material Symbols icon name, rerun
`scripts/subset-material-symbols.py` (needs `fonttools` + `brotli` in a venv) or the icon renders as
literal text. If you add a crate, rerun `scripts/gen-notices.sh`.

Hot files that parallel agents must not edit at the same time: `wireless_adb.rs`,
`remote2_manager.rs`, `session.svelte.ts`, `remote2.svelte.ts`, `App.svelte`, `router.svelte.ts`,
`api.ts`, `types.ts`, mobile `lib.rs`. One lead owns those while parallel agents take disjoint screens.

## 7. Device playbook

Device sessions need the owner's go-ahead. A session must first identify the installed build and
rediscover current wireless endpoints: wireless-debugging ports rotate, so never reuse a recorded
one. Don't mark pairing or fast-remote Phase 4 complete from host tests or logs alone.

Env: `ANDROID_HOME=~/Android/sdk`, NDK `28.2.13676358`, tauri-cli 2.11.x, the four Android Rust
targets installed. Test phone: **Pixel 10 Pro**. A phone or TV emulator can stand in for parts of
this; see `v2/tools/emulator/README.md`.

- **Deploy to the phone over wireless ADB, never USB** (the owner's rule). It sometimes
  auto-connects through mDNS (`adb-<serial>._adb-tls-connect._tcp`); otherwise
  `adb pair <phone-ip>:<pairport> <6-digit code>` (the owner reads the code and port off the phone's
  Wireless debugging screen), then `adb connect <phone-ip>:<connectport>`. The phone sleeps off USB
  power and drops the connection; when it goes offline, wait or ask the owner to wake it.
- **Build the APK** (2-4 min, run it backgrounded): `cd v2/mobile && PATH="$ANDROID_HOME/platform-tools:$PATH"
  NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358" npx tauri android build --apk --debug --target aarch64`.
  Run `gradlew clean` first if stale native libs linger. Kotlin only compiles in this build.
- **Install/launch**: `adb -s <serial> install -r -d <apk>`; `adb -s <serial> shell am start -n
  com.atvoptimizer.mobile/.MainActivity`. The first launch after install may need a second `am start`.
- **Screenshots**: `adb -s <serial> exec-out screencap -p > shot.png`. Nothing gets past the secure
  lock screen, so ask the owner to unlock. The WebView is opaque to `uiautomator`, so blind
  `input tap` by pixel coordinates is unreliable; let the owner drive flows that need the TV's
  "Allow" prompt.
- **Debug logging**: Rust `tracing` goes to logcat tag `RustStdoutStderr` and to `debug.log` in the
  app data dir (pull with `run-as com.atvoptimizer.mobile`); the More screen shows it through
  `read_debug_log`. macOS has no `timeout`; quote logcat tag filters in zsh (`'Tag:V' '*:S'`).

## 8. Invariants and conventions

From the repo `CLAUDE.md`: the engine (`crates/core/src/engine/`) stays pure. One `AdbDriver` seam
(built-in ADB by default on desktop, `SubprocessAdb` for platform-tools, mobile `WirelessAdb`).
`engine::safety` gates every curated disable path. App lists
live in JSON, not code. Tauri commands return `Result<T, String>`. Svelte 5 runes only. Command
argument names are camelCase in TS and Tauri maps them to snake_case.

## 9. What remains

Open items are tracked in [GitHub issues](https://github.com/bryanroscoe/shield_optimizer/issues):

1. Physical device verification: [#93](https://github.com/bryanroscoe/shield_optimizer/issues/93),
   [#105](https://github.com/bryanroscoe/shield_optimizer/issues/105) (`LIFECYCLE-EVIDENCE.md`),
   and [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460) (code pairing,
   fast-remote Phase 4, SAF export/import, Play billing checks, connect-lock narrowing), plus the 6
   Remote v2 `P0-verify` physical-TV checks:
   - `FEATURES` mask (`615` vs `622`) accepted by real TVs (`atv-remote2/src/machine/control.rs`).
   - Ping cadence & 45 s idle timeout vs real TV ping interval (~5 s).
   - `RemoteImeBatchEdit` replace vs append behavior on real TV text fields.
   - `market://launch?id=<pkg>` app launching on Google TV, SHIELD, and Sony TVs (`core/src/engine/remote_links.rs`).
   - IME focus / blur signal (`RemoteImeShowRequest` / `RemoteTextFieldStatus`).
   - Standby / deep-sleep reachability on TCP 6466 and `_androidtvremote2._tcp.`.
2. Feature & UX backlog: [#459](https://github.com/bryanroscoe/shield_optimizer/issues/459)
   (bounded Free undo, unused `Feature::FileManager` / `Feature::BackupClone` gates), plus planned drag-to-reorder and edit mode for pinned apps on `Remote` (`PinnedAppsDock.svelte` keeps an ordered `string[]` array keyed by verified hardware ID so reordering can be added later without changing storage).
3. Release & Play Console checks: [`RELEASE.md`](RELEASE.md).
