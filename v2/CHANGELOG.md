# Changelog — ATV Optimizer v2

This file is the authoring surface for v2 release notes. The release workflow
(`.github/workflows/v2-release.yml`) looks for a section matching the tag
being released (e.g. `## v2-0.1.0-beta`) and uses its contents as the body of
the GitHub Release. If no section is found, the workflow falls back to
auto-generated notes from `git log`.

Tag conventions:

- `v2-0.1.0` — stable release.
- `v2-0.1.0-beta`, `v2-0.1.0-beta.2`, `v2-0.1.0-rc1`, `v2-0.1.0-alpha`,
  `v2-0.1.0-preview`, `v2-0.1.0-pre` — auto-flagged as **prerelease** by the
  workflow.

When you add a new section, put it at the top; older releases go below.
Put the release date after the version in each section heading, separated by
an em dash (for 2.3.0 that reads `v2-2.3.0 — 2026-09-30`): the app bundles
this file and shows the newest few sections, dated, from its version button.

---

## Unreleased

- Android: **Remote picks the TV and the connection on one line.** Two dropdowns replace the mode button: one for the TV, one for **Auto**, **Wi-Fi remote** or **ADB**, each showing whether it's connected and setting itself up from the same tap. Compatibility mode moved there from the bottom of Remote, and the separate setting in More is gone.
- Android: **The rest of the app stays visible on the Wi-Fi remote.** Home, Apps and Tweaks, and the tools in More, are grayed out until ADB is connected instead of hidden. Tapping one offers to connect ADB, then opens it. Find remote is a bell now, so it doesn't look like the connection.
- Desktop and Android: **Pin up to eight apps on Remote**, up from three. On the phone the shortcuts are a compact grid, and pinned apps sit at the top of the app sheet with an **Unpin** button. Without ADB, the sheet lists the apps last read from that TV over ADB, with the date, instead of common TV apps. The list stays on the phone under the TV's hardware ID. Opening an app over the Wi-Fi remote now says "Asked the TV to open …", because the TV doesn't confirm it.
- Desktop and Android: **Remote says when volume can't reach your TV.** A streamer passes volume to the TV or receiver over HDMI-CEC, so a Shield whose remote controls volume by infrared ignores the app's volume buttons. When the streamer reports that HDMI-CEC or its volume control is off, a note under the volume buttons says so. **Volume setup** opens the Shield's volume control setup on the TV; other streamers get **Open Settings**. The note clears once the setting is switched, and nothing shows when it can't be read. On the phone the TV must be connected over ADB, because the Wi-Fi remote can't read the setting.
- Desktop and Android: **Apps you use are no longer up for review.** An app the TV recorded in use in the last 30 days doesn't get the "Review: disable if unused" suggestion any more. You can still disable it yourself.
- Desktop: **Layout fixes.** Launcher rows keep their buttons on one line in windows 1024px and wider, process IDs under **Health › Top memory users** line up when a long name wraps, and Optimize no longer scrolls sideways. **Restore previous** under **Tweaks › Screensaver** is off when that screensaver is already set.
- Android: **The Diagnostics title stays in one piece** on small phones with large text.
- Desktop and Android: **Seven more apps in the catalog, and clearer sources.** Launch Manager for Android TV (Caution), Projectivy Launcher, SmartTube and its beta packages, Overseerr TV and the Overflight wallpaper plugin for Projectivy are now listed as optional, with Keep as the default. Entries that gave the repo's git history as their source now name the Shield Optimizer catalog instead.
- Android: **What's New pop-up and mobile UI polish.** After an update the app shows that version's Play "What's new" notes once, and **More › About › What's new** opens them anytime. A new install doesn't show them. If the anonymous reports notice is still unread, they wait for the next launch. Home's main button is now **Optimize**, the paid Pro **Licensing** card is smaller, and help on More, Launcher, Backups, Files, Install APK, Logs, Shell and Snapshots sits behind a `?`. Turning on Performance & memory tuning offers **Open in Tweaks**, and **TV mode** warns first on a device that isn't a TV. After switching launcher, the app offers to disable the stock launcher, and reads the Home app again before it disables anything. Apps says `Enabled` or `Disabled` instead of `ON` or `OFF`, and running apps show their RAM use again.
- Desktop and Android: **Tighter Diagnostics and plainer health messages.** On the phone, RAM, storage and temperature now fit on one screen, with **Trim RAM** and **Clear caches** inside their own cards, **Disabled app updates** in its own card with the data-loss warning always visible, and **About this TV** folded away. Help in Diagnostics, Tweaks, Apps and Optimize moved behind a small `?` in each header, the Apps filters are one scrolling row, and these screens' controls are full 44px touch targets. RAM, cache, update-removal, network-check and temperature messages on both apps are in plain English, and a failed cache clear still gives the TV's own reason.
- Desktop and Android: **WireGuard and Tailscale now carry the always-on VPN warning.** Like the other VPN apps in the catalog, their descriptions say to turn off always-on VPN first, because the TV and this app's connection to it can lose network access.
- Android: **Remote v2 UX polish, mode switching, centered Remote tab, and pinned apps dock with real TV icons.** Fixed pairing code box sizing and rejected non-hex input cleanly in `RemoteSetup.svelte`; fixed stale `remote2` targets surviving an ADB connect, and connecting over ADB now leaves "Remote only" instead of showing Offline; kept Remote key failures visible while the TV is also connected over ADB; let the ADB link check fall back to pairing port `6467`, and moved the link to the new pairing when a TV is paired again; aligned the `Remote` header with an interactive `Mode:` pill and **Connection mode** sheet for switching between Remote mode, ADB mode, and Auto (plus a dismissible ADB-mode prompt and Remote-only footer); moved **Remote** to the prominent center bottom tab (`Home | Apps | Remote | Tweaks | More`) using `settings_remote`; clearly labeled **Recents** (`apps` icon) and the utility row (**Type**, **Tab**, **Settings**, **Wake** with `bolt` icon, **Power**); and added a bottom **Pinned apps** dock (`PinnedAppsDock.svelte`) supporting common TV apps / custom package IDs in Remote-only mode and fetching real launcher icons from installed APKs over ADB (`get_app_icon`, pure `engine::apk_icon` parser, cached per verified hardware ID only, checked again after each read, with monogram fallback).
- Android: **Remote connecting indicator and post-failure network hints.** Remote now shows a pulsing connecting dot and `Connecting…` header badge while dialing, keeps the disconnected banner in place during `Retry` instead of collapsing the layout, formats timeout/unreachable errors plainly, and surfaces offline, mobile-data, and different-Wi-Fi-subnet hints (via `ConnectivityManager` link prefixes, with no new permissions or stored network data) on both Remote and the ADB connection banner.
- Both apps: **Tighter, consistent wording.** Removed status notes and subtitles that restated their heading, replaced em-dash clause joins and "we" wording, and used one term per thing (Play Store, Home app, Couldn't, anytime). Safety labels, privacy notes and billing terms keep their meaning. A copy lint (`npm run copy:lint`) now checks new UI text in CI.
- Android: **Keep Remote v2 connections alive and silently recover transient drops.** Biased the `atv-remote2` event loop to drain queued TV pings before checking the idle timer, raised the idle watchdog from 15 s to 45 s alongside `TCP_USER_TIMEOUT` (10 s on Android/Linux) and 3 keepalive retries, intersected `RemoteConfigure` / `RemoteSetActive` feature masks with the TV's advertised capabilities, fixed native emission ordering, disconnect generation flooring, and background-cleanup-vs-resume races, added bounded silent auto-reconnect (capped against flapping TVs) plus debounced `network-changed` recovery, and logged Remote v2 handshake/close reasons (without PII) to `debug.log`.
- Linux: **Builds for distribution packages can leave updates to the package manager.** A build compiled with `ATVOPT_UPDATE_CHANNEL=package` no longer runs the in-app updater, which cannot replace files a system package manager installed under `/usr`. As in the Flatpak, the Auto-update switch is hidden, and the header and Settings say when a newer version is out and that the package manager delivers it. Official builds are unchanged.
- Desktop and Android: **Telemetry reliability and error classification fixes (#481).** Added a legacy `.addListener()` fallback to `watchOsTheme()` (`v2/src/lib/theme.ts`) so older WebViews don't throw `addEventListener is not a function`; stopped disconnected background-poll cascades in desktop Live Refresh / Store poll / Apps enrichment and mobile Apps enrichment; mapped `"Home moved away from ..."` launcher failures to `launcher_not_switched` even when they mention disconnect causes (#481); classified unpaired wireless ADB and `REMOTE2_*` errors cleanly (`pairing_required`, `wrong_pin`, `timeout`, `unreachable`, `unsupported`); and reported missing-package `app_apk_size` `pm path` empty exits as `package_not_found`.
- Desktop: **Debug logging records sessions with the built-in ADB engine again.** Since 2.6.0 made that engine the default, the local session file (`logs/sessions/`) stayed empty of adb calls.
- Android: **Show installed app version in-app.** Added the installed app version under **More → About** and inside **Support and privacy** on the connection screen (and noted both locations in `v2/mobile/SETUP-GUIDE.md`).
- Android: **The Snapshots Save button stays on screen** on small phones with large text.
- Desktop and Android: **On-TV Companion APK Phase 1 (#490, untested on physical TV hardware).** Added a dedicated non-Play `ATVOPT_DISTRIBUTION=tv-sideload` Android build flavor (`android.software.leanback` and `android.hardware.touchscreen` `required="false"`, `LEANBACK_LAUNCHER`, and a 320×180 TV banner; Google Play builds stay untouched), runtime `UI_MODE_TYPE_TELEVISION` detection (`tv_runtime_info`), a 10-foot landscape D-pad Svelte UI mode (`tvMode.svelte.ts` + left navigation rail + spatial arrow-key navigation across Dashboard, Optimize, Apps, Diagnostics, and Snapshots), local self-ADB connect (`127.0.0.1:5555` / Wireless Debugging port on stock Android TV, Google TV, and NVIDIA SHIELD; explicitly refused on Fire OS where Amazon blocks loopback ADB), and one-tap **Install companion on this TV** push with SHA-256 and package verification plus auto-launch from both desktop and mobile **Install APK**.
- Desktop and Android: **Snapshots post-update drift check and editable restore preview (#459).** Snapshots now record the TV's verified hardware ID (`ro.serialno`) without bumping schema version 4. Same-hardware-ID snapshots offer **Check for drift** (desktop Snapshots page, device Snapshot tab, and mobile Snapshots) to detect re-enabled apps, reverted tracked settings, and Home app changes alongside TV update context (build date / security patch when reported), refusing cross-device or unverified-ID drift checks and linking directly into **Preview restore…**. Restore previews on both desktop and Android now include per-row apply/skip toggles (with select-all/skip-all controls and live change counts), while keeping every disable strictly gated through the do-not-disable list, active role checks, and Home-screen guards (never uninstalling or re-enabling apps).
- Docs: **Auto-generated public device compatibility table (`docs/COMPATIBILITY.md`).** Generated deterministically from `v2/crates/core/data/device-support.json` (`v2/scripts/render-compatibility-table.mjs`, verified in CI by `npm run compatibility:check`), grouping every rule truthfully under **Fully Supported**, **Beta**, and **Not Supported** with verbatim notes and linked from `README.md`.
- Android: **Disable-vs-Uninstall `?` help on Apps and Optimize (#459).** Added on-demand `Disable or uninstall` help sheets (`RemovalHelp.svelte`) matching desktop's inline filter help to **Apps** and **Optimize** (hidden in Restore mode), verified across click, touch, keyboard, 390×844, and 275px at 150% text.
- Android: **Free Optimize plan preview, Free Restore, and 1 free Safe disable.** Opening **Optimize** without Pro now loads your TV's real Optimize plan (safety ratings, RAM in play, categories, and CleanYourTV lists) instead of a lock screen, and **Restore** runs free to re-enable disabled apps without changing animation scales. Free users also get **1 free reversible disable** scoped strictly to reviewed `Safe to remove` non-launcher catalog apps (counted only after the TV confirms success; launchers, active Home handlers, `Caution`/`High risk`/`Unknown` apps, uninstalls, full Optimize plans, and animation tweaks stay Pro).
- Desktop and Android: **Reviewed catalog additions for 36 user-reported apps (#501–#520, #522–#537; #521 held pending accessibility-service scope review).** Added 34 Google Play streaming/utility apps and 2 sideloaded third-party stores (`org.fdroid.fdroid`, `com.aurora.store`, `play_store: false`) as optional Safe Disable-if-unused suggestions (`review: true`, default Keep) in `common.json`, promoted `org.fdroid.fdroid` and `org.pbskids.video` from `known-names.json`, and updated demo/app-report fixtures accordingly.
- Desktop and Android: **Performance & memory tuning in Tweaks (Beta, opt-in).** Turn it on in **Settings › Experimental** (desktop) or **More › Settings** (Android) to reveal live-verified controls for real background process caps (`device_config activity_manager max_cached_processes`), app compaction (`use_compaction`), independent slow service restarts and background CPU limits (`activity_manager_constants` key composition), and fewer background wake-ups (using the Android-version-appropriate backends — `global.alarm_manager_constants` and `global.job_scheduler_constants` on Android 10–11, or `device_config alarm_manager` and `jobscheduler` on Android 12+ — verified against `dumpsys alarm` and `dumpsys jobscheduler`), with Android version detection and Phenotype caveats.

### Per-app background restriction and boot/background discovery

- Desktop and Android: **Per-app background restriction (`Keep asleep`, `Strict block`, `Wake up`, untested on TV hardware).** Each app's details panel/sheet reads its background `appops` state (`RUN_ANY_IN_BACKGROUND`, `RUN_IN_BACKGROUND`, `WAKE_LOCK`, `START_FOREGROUND`) and verifies every write with read-back. `Keep asleep` restricts `RUN_ANY_IN_BACKGROUND`; `Strict block` restricts all four ops and stops background processes with `am kill` (Pro-gated on Android via `Feature::AppPermissionWrite` and guarded against protected system packages and active roles); `Wake up` restores defaults. Older Android builds lacking `RUN_ANY_IN_BACKGROUND` (Android 8 and earlier) report unsupported cleanly.
- Desktop and Android: **Boot and recent background activity discovery.** App lists filter by `Starts at boot` (`cmd package query-receivers --components -a android.intent.action.BOOT_COMPLETED`) and `Ran in background` (`dumpsys procstats --hours 3`) and show `BOOT`/`BG` and `ASLEEP`/`STRICT` indicators (Desktop) or chips (Android), verified so far against simulated TV profiles and demo fixtures.

### Fire TV launcher support and safety guards (#499)

- Desktop and Android: **Fire OS launcher switching via accessibility service (untested on Fire TV hardware).** On detected Fire OS devices (an `AFT*` model or `com.amazon.tv.launcher` installed; unreadable stays unknown and pauses launcher controls with Retry until detection succeeds, and Fire tablets don't count), the Launcher screen leaves Amazon's launcher enabled and untouched, links to the developer's official release page instead of the Play Store (the app never downloads APKs itself), verifies picked and already-installed launcher APKs against pinned package IDs and every present APK Signature Scheme block (v2, v3, v3.1) before sideloading or granting accessibility access, and enables the launcher's accessibility service (starting with Projectivy Launcher) only after an explicit confirmation and read-back check. A failed enable rolls back only the changes made by this operation while preserving other services. Undo removes only that component, stays available and free when a service is registered-but-inactive or waiting to finish restoring the master switch, and restores `accessibility_enabled` only for verified hardware IDs where ATV Optimizer turned it on, no other services remain, and no system accessibility feature (including the accessibility shortcut target) is on or unreadable. Mobile checks Pro before showing consent and keeps undo and APK install free. Fire TV stays **Not supported** until tested on hardware; Snapshots never capture accessibility settings and skip Home switching on Fire OS targets.
- Desktop and Android: **Fire OS safety guards and clearer protected-package messages.** `com.amazon.tv.launcher`, `com.amazon.tv.settings.v2`, `com.amazon.firehomestarter`, `com.amazon.tv.ime`, and `com.amazon.webview.chromium` are now on the do-not-disable list, and Fire OS `"Cannot disable/enable a protected package"` refusals during Optimize or app actions now show a clear explanation (including when the TV exits with status 0).
- Desktop and Android: **Fire TV setup guide and post-Optimize offer updated.** Setup help notes that newer Fire TVs running Vega OS aren't Android and can't be reached over ADB; Optimize's post-run home screen link now reads "Switch home screen" and hides on Fire OS when a custom launcher's accessibility service is already active or unreadable.
- Desktop and Android: **Fire OS tools, safety guards, and Play Store / animation safeguards.** Added legacy Fire TV Settings, device settings, OOBE/Wi-Fi provisioning, and remote key policy (`com.amazon.tv.settings`, `com.amazon.device.settings`, `com.amazon.tv.oobe`, `com.amazon.tv.keypolicy`) to the do-not-disable list and Fire OS companion services (Amazon Appstore, Alexa voice `vizzini`, Notification Center, accessibility `logan`, DCP/TCOMM, Whisperlink, and OTA packages) to High Risk. Confirmed Fire OS TVs now display their `Fire OS` version from `ro.build.version.name`, downgrade Play-Store-only Uninstall suggestions to reversible Disable, replace Play Store links with native **App Info on TV**, keep Optimize animations at `1×` (avoiding the Fire OS 8 `0.5×` side-menu bug), and gain allowlisted **Fire TV Settings shortcuts** plus Fire OS 8's **Amazon uninstallable system apps** list on the Launcher screen (all Free). Fire TV stays **Not supported** until verified on hardware.

## v2-2.6.1 — 2026-12-15

Maintenance release with multi-network and IPv6 discovery fixes, Linux built-in ADB and AppImage fixes, stronger boot-protection and Home-screen guards, 537 bundled CleanYourTV device lists, and the experimental screen view on Remote.

### Desktop and shared fixes

- Desktop: **Scan LAN checks every network the computer is on** (#492), up to four, starting with the default gateway's. VPN, virtual machine, bridge and container adapters are left out (on Windows, any adapter Windows doesn't mark as hardware), and Settings › ADB › Scan LAN networks can pick any one network, those included. With a full-tunnel VPN on, the computer's own networks are still checked, and the VPN's network is skipped unless its adapter looks like ordinary Ethernet and holds the default gateway (then it is swept as the gateway's network, as before). The scan result names the networks it checked. `ATV_OPTIMIZER_SUBNET` overrides both.
- Built-in ADB: **Scan LAN connects over IPv4 when a TV advertises it, and IPv6 works** (#491). A TV heard on two network adapters is no longer skipped over IPv4, ULA and global IPv6 addresses no longer get an interface zone (Windows refused them with os error 10049), and a TV reached on one address no longer leaves failed rows for its others. An address still connecting, and any open connection, is left alone.
- Desktop and Android: **Add by IP accepts IPv6** (#491): `fd00::1` or `[fd00::1]`, and on desktop `[fd00::1]:5555`. A zone such as `%17` is kept on a link-local `fe80::` address and dropped from any other, so a TV saved with one still reconnects.
- Built-in ADB: **Approving a TV no longer blocks other actions, and Disconnect always cancels an in-flight connection** (#460).
- Linux: **The built-in ADB engine starts on Ubuntu and Debian** (#464). Their default settings make the app's data folder writable by the user's own group, which the engine refused, so the app used Google platform-tools instead and Settings said the built-in engine couldn't set up its key. A folder writable by everyone, or by a group other than the user's main group, is still refused.
- Linux: **The AppImage installs in AppImage managers again and shows its icon** (#457). Its `.DirIcon` pointed at a folder that only existed on the build machine, so AppManager refused it with "Symlink target not found". Releases now make every link in the AppImage relative and stop if one would still be broken.
- Desktop: **Retry transient Health app-list failures** (#452). Health retries a failed installed-package lookup once and records the fallback in the debug session log instead of silently labeling running processes as `not a package`.
- **Experimental screen view on Remote** (desktop and Android). Turn it on in Settings › Experimental (desktop) or More › Settings (Android) to see a picture of the TV screen, refreshed about once a second, beside the remote buttons. It works on the same network only, protected video shows black, and it keeps the TV busy while it is open. Off by default.
- Desktop and Android: **Display scaling is labeled advanced and its help explains what it's for.** Most TVs draw their menus at 1080p, and the 4K preset draws them natively for sharper text, mostly useful with a third-party launcher. The help now says the stock launcher and many apps are designed for the device's default and may look wrong at other sizes, instead of presenting lower sizes as a speed-up.

### Safety, catalog and device support

- Desktop and Android: **Stronger boot-protection and Home guards.** Core Android modules (`ext.services`, `ext.shared`, `modulemetadata`, `com.google.android.overlay.modules.*`), SDK sandboxes, `com.android.phone`, core media/telephony providers, and MediaTek TV middleware (`com.cltv.mal`, `com.mediatek.tis`, `com.mediatek.tv.service`, `com.mediatek.tv.agent`) are now hard-protected against disable and uninstall. The last-Home guard also ignores `com.android.provision`, vendor `FallbackHome` stubs, and factory-test screens (`factorytest` / `factory_test` / `factorymode`) so they can never be mistaken for a usable remaining launcher.
- Desktop and Android: **Debugging-off reminder.** The connection setup help in both apps now reminds you to turn debugging back off on the TV when you're finished.
- Desktop and Android: **Newer CleanYourTV lists.** The bundled copy now has 537 device lists (up from 427 in 2.6.0 / 0.1.7), including the 2015 Shield TV, and the lists already there carry their authors' latest notes. Device & app catalog and Optimize use them the same way as before.
- Desktop and Android: **9 more reviewed optional apps in the catalog** (#489, #496, #497): BBC iPlayer for Shield (`com.nvidia.bbciplayer`), Red Bull TV, iQIYI Video, Boosteroid Cloud Gaming TV, Stan., SONY PICTURES CORE, Airtel Xstream Play, Paramount+ (International) and Sony LIV, all starting on Keep.
- Desktop and Android: **32 more TVs show Beta** instead of Not verified from anonymous reports (#273, #478), and standalone report error events no longer inflate unsupported-TV percentages.

### Android app (shipped in 0.1.8 or queued on main)

- **Setup warns when your phone is on mobile data alone.** Find your TV, pairing, connecting and saved-TV reconnect say to put the phone and TV on the same Wi-Fi (or another local network they share) when mobile data is the phone's only network. Nothing is blocked, and Wi-Fi alongside mobile data, a VPN, a hotspot or an unknown network never shows it. It clears as soon as Wi-Fi is back. No new permissions.
- **Buy Pro or restore a purchase before pairing a TV.** Find your TV and saved-TV reconnect link to the same Pro sheet the app uses elsewhere, so a purchase can be bought or restored with no TV connected.
- Setup's radar rings no longer cross the help link above them, and reconnect's cards no longer touch.
- **Disconnect from the Dashboard TV menu now asks first** (#460), matching Devices and More.
- **Send text stays above the keyboard** (#460) on Android 15 and earlier.
- **Scanning no longer lists this phone and calls unconfirmed finds "devices", not "TVs"** (#460).

## v2-2.6.0 — 2026-11-30

ATV Optimizer now connects to your TVs with its own built-in ADB instead of Google's platform-tools. With it, scanning never puts a prompt on a TV, and TVs that already allow this computer connect without asking again. Google platform-tools is still there under Settings › ADB › ADB engine: switch to it for a TV connected by USB, or if a TV doesn't work well with the built-in engine. Snapshots saved by this version can't be opened by 2.5.1 or earlier; older snapshots still load.

### Built-in ADB

- **Desktop now connects to your TVs with its own built-in ADB**, the same Rust code the Android app uses, instead of Google's `adb` and its background server. Nothing to download first. Scan LAN, Add by IP and Pair PIN work as before.
- **The built-in engine runs a TV's commands side by side**, as platform-tools does, instead of one at a time. Screens that load several readings at once no longer wait for each in turn: on a 2019 Shield, the Health tab's readings took 7.6 seconds and now take 3.7, as long as under platform-tools. It opens up to three extra connections to each TV, using only keys the TV already allows, and each must report that TV's hardware ID before it runs anything.
- **No new "Allow USB debugging?" prompt for TVs that already allow Google's `adb` on this computer.** The built-in engine uses platform-tools' key when there is one, and only reads it, and one approval covers both engines.
- **Scanning never puts a prompt on your TVs.** Scan LAN, Add by IP, retries and refreshes only try the keys a TV already allows. A TV that allows none stays in the list as **Not allowed yet**, named by its Cast name when it gives one, with a **Request approval** button. Only that button shows "Allow debugging?" on the TV, and the app then waits up to 10 minutes for you to choose Allow, with **Cancel** to stop. If the wait ends without approval, the row quietly goes back to Not allowed yet.
- **Settings › ADB › ADB engine** switches between Built-in and Google platform-tools at any time, without relaunching, and remembers the choice. Use platform-tools for a TV connected by USB (built-in is network-only) or if a TV doesn't work well with the built-in engine. If the built-in engine can't set up its key, the app uses platform-tools and Settings says why.
- **Request approval opens a pop-up** with the TV's name, a pulsing TV and one instruction: tick Always allow from this computer, then choose Allow. It closes by itself once the TV connects, says so when the wait ends without approval (with Try again), and shows the real error if the TV couldn't be asked. Closing it keeps waiting, and a reopened pop-up says how long is left; only Cancel request (or Forget) stops. The row stays compact, with a "Waiting for Allow" tag and Show request to reopen it, and says how a request ended if the pop-up was closed by then.
- **Google platform-tools looks the same.** A TV that hasn't allowed this computer under platform-tools gets the same compact row instead of the old instruction box. Request approval asks it again and opens the same pop-up, which waits until the TV allows this computer.
- **Switching back to platform-tools doesn't prompt either**: when the app starts the adb server, platform-tools also offers the built-in key, so TVs that allowed only Built-in connect as before.
- **Fast Remote works with the built-in engine.** Presses reach the TV in milliseconds and holding a direction repeats. It falls back to slower shell input only if the fast channel can't start before a press, and never repeats a press whose result is unknown.
- **Pair PIN connects by itself with the built-in engine**, as it does with platform-tools: after pairing, close the pairing dialog and the app waits up to 45 seconds for that TV's connect port. If the TV doesn't say which device it is while pairing, the app asks for the connect port straight away.
- Scan LAN connects to TVs as they answer instead of after the whole sweep, and keeps failed and duplicate addresses in Scan details rather than as extra TV cards. Two addresses are shown as one TV only when the TV reports the same hardware ID.
- Scan details no longer offers addresses for TVs that are already in the list, and addresses from an old scan ask for a new scan instead of each reading "Expired".
- On a Mac, the first scan after installing finds TVs that don't announce themselves even when macOS hadn't let the app onto the local network yet: the subnet sweep runs once more after the network search instead of reporting nothing.
- File downloads that the TV refuses no longer leave a damaged file or drop the connection, and uploads and installs report success only when the TV confirms it.
- Built-in engine: uploading a file to a TV no longer freezes the device list, or that TV, until the upload ends. Uploads use their own identity-checked connection, as downloads and installs do, and a TV busy with a long command is listed as connected instead of waiting for it. Like downloads and installs, an upload needs a TV that always allows this computer, and fails rather than waits if the TV is busy with another command for more than 5 seconds.
- macOS: with the built-in engine, a "No route to host" no longer suggests Restart ADB; a Local Network block says to turn ATV Optimizer on and try again.
- Desktop: ADB status now distinguishes missing platform-tools from timeout and startup errors, keeping the actual diagnostic and Restart recovery.
- Desktop: downloading platform-tools has a timeout, and the new copy is installed only once it is complete, so a failed or interrupted download leaves the working adb in place.
- Desktop: a platform-tools download that finishes after a switch to Built-in no longer switches the app back to platform-tools; it is kept for when you choose platform-tools. Settings › ADB engine can't be switched while Settings is downloading it.

### Saved devices and connections

- Desktop and Android: **Turn on debugging, brand by brand.** The connection help (desktop: Connection help and Pair PIN's Help with pairing; Android: How to turn on debugging on Find your TV) now asks for your TV's brand and, for brands with more than one menu layout, its model group. It then shows where Developer options is, which switch to turn on (Network, ADB, USB or Wireless debugging) and whether to connect by address or pairing code, for 19 brands including Nvidia Shield, Google, Sony, TCL, Hisense, Xiaomi, Philips, onn. and Amazon Fire TV. The steps come from TV owners' notes in CleanYourTV (MIT); where no note gives a step, the general steps show instead.
- Desktop: **Saved devices** (#411). Network TVs are saved when they connect and listed under **Saved** at the top of Devices, above **Other devices**. At launch the app dials each saved address directly, alongside the scan, so a TV that sleeps through a network scan still appears: it shows **Connecting…**, then Online or **Didn't answer** with a **Connect** button to try again, and when it last connected. A saved TV is Online only when the device at its address reports the same hardware ID. If another device answers there the saved row says **Different device**; that device is listed under Other devices without the saved name and isn't saved unless you save it. **Can't confirm** means something answers there that hasn't allowed this computer. The bookmark on a row saves or unsaves it, and an unsaved TV isn't saved again on its next connection. Restart ADB and switching the ADB engine dial saved TVs again. Forget still disconnects; a saved TV stays saved. Each saved TV keeps its last address, name, model and the MAC address of the network interface it was reached on, for Wake-on-LAN; no keys or PINs.
- Desktop: **Connect on a saved TV tries Wake-on-LAN first** (#411). When the app has the TV's MAC address, Connect sends a Wake-on-LAN magic packet (UDP ports 9 and 7, to the network broadcast and the local subnet holding the TV's address), shows **Waking…**, then keeps dialling the saved address for about 30 seconds while the TV starts, one attempt at a time. It's best effort: many TVs ignore it while asleep, especially on Wi-Fi. Only Connect wakes a TV; the launch dial and the redial after Restart ADB or an engine switch never do. Without a MAC, Connect works as before.
- Desktop: with Google platform-tools too, a network TV that hasn't allowed this computer is listed by its Cast name instead of only its address. The name is only shown, never used to identify a TV.
- Desktop: with Google platform-tools, Scan LAN says when looking for TVs that announce themselves on the network failed, instead of reporting that nothing was found. Results from the port 5555 scan are still listed. An adb too old to look (before platform-tools 30, such as some Linux distributions' own) is named as the reason, with Download platform-tools in Settings › ADB as the fix (#368).
- Desktop: Scan LAN no longer port-sweeps the network behind a VPN or other tunnel when that is where the default route goes; it says why it skipped the sweep.
- Desktop and Android: a pairing code that didn't match is reported as a wrong code, and a network search that can't get its port (an mDNS bind failure) says so and suggests entering the TV's IP address. Raw diagnostic text such as OS error numbers, exit statuses and exceptions stays under Details and Copy details. Anonymous reports use the same codes.
- Desktop: refreshing one TV's profile, and previewing, applying or saving a snapshot, no longer waits on the Cast name of every other TV that hasn't allowed this computer. Only the TV being profiled is named; the device list still names them all.

### Optimize and the app catalog

- Desktop and Android: **A better home screen, offered once.** After an Optimize run changes the TV, a TV that is still on its stock home screen shows one quiet line under the results with a link to Launcher. It never shows on connect, after Restore, or when the Home app can't be read or is already one you chose. Dismiss it and that TV isn't asked again; the choice is kept under the TV's hardware id, never its address.
- Desktop and Android: **Optimize starts every app on Disable.** Disabling can always be undone with Restore, so it is now the default for every catalog app, including the seven that used to start on Uninstall (Google Play Movies, Google Play Music and discontinued services such as Stadia, Quibi, Funimation and HBO Now). On those rows desktop marks Uninstall as **Recommended** and Android shows an **Uninstall recommended** chip, with Uninstall in the app's sheet: you choose it yourself.
- Desktop and Android: **CleanYourTV lists ranked after the catalog in Optimize.** For apps ATV Optimizer's own catalog has no record of, Optimize now uses the [CleanYourTV](https://cleanyour.tv) lists that name your TV's device codename, best match first; the first list that mentions an app decides it. Their apps sit under each list's name after the catalog, with the list author's note. They start on Keep, can only be disabled (never uninstalled), and keep the app's own Unknown verdict and safety checks; Restore offers the lists' disabled apps. A card at the top of Optimize shows the sources and lets you pick another list (a model-name match is only ever a suggestion) or turn them off for that TV.
- Desktop: **Optimize no longer has "Select all safe."** Most apps rated Safe to remove are ones someone here installed, so each is now armed by hand. Keep all stays. Restore mode gains **Re-enable all disabled**, which arms Enable on every disabled catalog app, since turning apps back on is the safe direction.
- Desktop: Optimize drops the usage-review and snapshot banners. One line above Run says what can be undone: Disable with Restore mode, while Uninstall can't always be undone. A row set to Uninstall says how to get that app back (the Play Store, a sideload's source site, or nowhere for a discontinued service), and so does its confirmation. The details are under "Undoing a run". Last-used dates stay in each row.
- Desktop: after a run changes the TV, Optimize offers **Save this setup as a snapshot**, for setting the TV up the same way again after a reset. Its help explains that applying it disables every recorded app with no per-app choice and can't undo a run. Run waits while the snapshot saves, and cancelling the name prompt no longer saves an unnamed snapshot (on the Snapshot tab too).
- Desktop: the Optimize and Restore confirmation is an in-app dialog listing each app once under its safety tier, with what can't come back still shown and routine reasons folded. Other confirmations, the Pair form, connection help, the Shell warning and restore results are shorter, with explanations moved behind help.
- Desktop: Optimize shows each app's run result (Done, Skipped, Failed) at the top of its Action cell. The separate Result column could scroll out of sight in a narrower window.
- Desktop and Android: more of the keyboard, WebView and network stack is protected from disable and uninstall. The Shield's Leanback keyboard (`com.google.android.leanback.ime`), the WebView packages, the Network Stack and Wi-Fi Resources join the protected list by package ID, and the keyboard and WebView the TV reports in use are refused too, read from the TV just before each change (when the TV can't say, only the protected list applies). When Google TV's setup helper has to stay on for one of these reasons after the stock launcher is disabled, the result says so instead of reporting it disabled. A snapshot restore names these as protected in its preview, with the reason, instead of failing them. Tethering, network-stack permissions and the updatable-module helpers show Caution with a reason instead of Unknown. Remote Locator shows its name again.
- Desktop and Android: review apps suggest reversible **Disable** while installer provenance is unverified. Android's user-app list includes sideloaded copies of store apps, so it cannot prove the store can restore the same version or data. Review rows still start at Keep. Explicit Uninstall and its confirmation remain available where they were before, and Optimize's curated default picks are unchanged.
- Desktop and Android: 36 apps people install by choice are now marked **remove only if unused**: media players and clients (VLC, Kodi, SmartTube, TizenTube, Jellyfin, Stremio, MX Player, Plex Media Server), game streaming and emulation (Moonlight, Artemis, Steam Link, RetroArch), screensavers (Aerial Dream, Aerial Views), file managers and transfer tools (X-plore, Solid Explorer, Cx File Explorer, Send Files to TV, Downloader), ADB and settings tools (ADB TV, SetEdit, Button Mapper), VPNs (Tailscale, WireGuard, Surfshark), TV Bro, and streaming and sports apps (ESPN, FOX One, Channels, CBS Sports, Hoopla, Kanopy, Movies Anywhere, HDHomeRun, TBS, TNT). They start at Keep with a "Review: … if unused" label. Safety ratings and removal methods are unchanged. See `docs/OPTIMIZE-CATALOG-REVIEW-2026-11-08.md`.
- Desktop and Android: 17 more apps reported from real TVs are now in the catalog, each by its exact package id: ABC News, Amazon Music, HISTORY Vault, AMC+, HISTORY, analiti, BritBox, MLB, STARZ, CBS, iHeartRadio, The CW, discovery+, Discovery GO, MGM+, FRANCE 24 and Local Now. Each is Caution with a Disable suggestion marked "Review: … if unused", and starts at Keep, so nothing is selected or removed automatically. DIRECTV, DisneyNOW and Live Channels stay Unknown until there is enough evidence. See `docs/REPORTED-*.md`.
- Desktop and Android: DIRECTV, DisneyNOW and Live Channels now have reviewed Caution recommendations, starting at Keep. DIRECTV explains the operator-box and subscription caveats; retired DisneyNOW warns that it has no current Play download; Live Channels warns about tuner viewing, its guide and TV input shortcuts. None is selected automatically (#307, #318, #321).
- Desktop and Android: 24 more optional apps are in the catalog, each reviewed against its sources: TIDAL, Puffin TV Browser, Rakuten TV, Deezer, ARTE, Viaplay, atresplayer, Google TV Ambient Mode, ZDF, france.tv, MUBI, YuppTV, CBS News, Bloomberg, TED TV, JioHotstar, TCL Channel, TCL Live, BrowseHere, CANAL+, AccuWeather, Spotify, SmartTV Client for Twitch and Xiaomi TV+. Each is Caution with a "Review: disable if unused" label, starts at Keep, and says what disabling that app stops.
- Desktop and Android: **Device & app catalog** (desktop: Catalog in the header; Android: More › Device & app catalog) browses 427 device lists from CleanYourTV, each with its author's original keep, comment and disable notes and a pinned link to the source. Browsing it selects and changes nothing.
- Desktop and Android: Projectivy's **Source site** opens its Google Play listing again, with its GitHub releases as a second link beside it for people who install that build (#161).
- Desktop: Optimize app names stay readable at narrow widths and enlarged text. The choices table scrolls sideways, also by keyboard, and the device header's actions wrap.

### Snapshots, restore and Home

- Desktop and Android: **restoring a snapshot keeps a Home screen.** Restore sets the snapshot's Home app first and checks the TV's Home apps again before disabling each launcher. A launcher that is the last enabled Home app stays on, and so does any possible Home app when the TV can't list its Home apps; the result names each one and why. Before, a snapshot whose launcher was missing or couldn't be set could leave the TV with no Home screen.
- Desktop and Android: restore never re-enables anything. A snapshot launcher that is installed but disabled on this TV is skipped ("enable it first, then restore") instead of being turned back on.
- Desktop: the restore preview shows a skipped Home app and every package kept on for Home among the unchanged rows, and never calls Home unchanged when it was skipped. The result lists kept packages apart from failures and shows why Home wasn't set.
- Desktop and Android: disabling a launcher, and the last-Home check in App List and Optimize, refuse when the TV's Home apps can't be read instead of guessing. Android 8 can't list them, so on Android 8 a catalog launcher, the stock one included, can't be disabled from the app.
- Desktop: on the Launcher tab, Disable is off for the stock launcher while the TV doesn't report its current Home app, with the reason on its row. The rest of the list still loads.
- Desktop and Android: if Google TV's paired setup helper still holds Home after the stock launcher is disabled, the takeover checks for an enabled replacement, turns off the helper, and selects the replacement again. It attempts to restore both packages if Android still resolves Home to another app (#239).
- Desktop and Android: snapshots still record known apps that were absent when saved, but now leave those apps unchanged on restore. The saved TV's hardware identity is unverified, and an absent app may never have been installed there. Preview lists these skipped apps and the result reports them. Explicitly recorded disabled apps and tracked settings restore with the existing system-app and Home protections. Snapshots saved by this version use format 4: older snapshots still load, but 2.5.1 and earlier can't open the new ones.
- Desktop and Android: restoring a snapshot never writes or resets a setting snapshots don't track. A snapshot file can be edited or shared, so any other setting it names is skipped, the restore preview says how many (the keys are behind its help), and the result lists them as not restored.
- Desktop and Android: saving a snapshot fails when the TV's disabled-app list can't be read, instead of saving one that records none. Emergency Recovery shows that read error instead of "nothing to restore".
- Desktop and Android: one TV that can't be read no longer breaks the device list or snapshots for the others. It keeps its own row, and saving a snapshot fails with the reason instead of recording an unknown device type. Saving never replaces an existing snapshot file.
- Desktop and Android: the one-line result of a snapshot restore no longer counts apps kept on for Home as failures. It now says whether the snapshot's Home app was set, skipped (with the reason) or failed, instead of "unchanged" whenever it wasn't set.
- Desktop and Android: restoring a snapshot, Emergency Recovery and Tweaks report a package or setting as changed only once the TV reads it back that way. A write that exits with an error, or that Android accepts without applying, is listed as failed instead of done.
- Desktop and Android: App List, Optimize, Launcher, snapshots and Emergency Recovery read packages for the main user (user 0), the same user every action changes (#233).
- Desktop: Health no longer shows "No snapshot saved yet — save one before you change anything". A snapshot doesn't protect a change, and the check counted snapshots from every TV.

### Also new

- Desktop and Android: **Open an app from the Remote.** The Remote has an **Open app** key that lists the apps the TV can open, by name where ATV Optimizer's lists know them (otherwise by package id), with search. Open starts the app on the TV, in order with your other presses. Pin up to three apps and they appear as shortcuts on the remote. Pins are kept for that TV under its hardware id, never its address; a TV that can't report one keeps them until you leave the screen. Names only, no logos.
- Desktop and Android: **Files works with USB drives plugged into the TV.** A drive set up as portable storage shows up next to the TV's storage. You can browse it, upload to it from the phone or computer (or drop files on it on desktop), copy files off it, delete files on it and, on desktop, copy a file from it to another connected TV (it lands in that TV's Download folder), with the same checks as the TV's own storage. A read-only drive offers no upload, and deleting a whole drive is refused. A FAT32 drive is recognised and labeled: a file of 4 GB or more is refused before anything is sent, and when the drive's format can't be read, a failed large upload says FAT32 may be why.
- Desktop and Android: **Report a bug** can send your description straight to the developer. On desktop the header's Report a bug dialog has a description box and **Send to developer**, which sends the description with the same redacted summary and recent log Send logs sends; on Android it is a new row in More › Help with a description box, a preview of exactly what is sent and **Send**. The phone's report carries the app version, the phone's Android version and model, the support ID, whether automatic reports are on, the connected TV's make, model and Android version and recent connection steps: no app list, TV names, addresses or serial numbers, and addresses and serials typed into the description are removed too. The result shows the report number and support ID. GitHub stays as the other way to report, now with the description filled in. A build without a report server offers GitHub only.
- Desktop: App List offers **Uninstall** for ordinary catalog apps that are on the Play Store, not only for named sideloads, with the same protected-app checks and confirmation. High-risk system pieces (Google TV Home, Setup Wraith, the voice service), apps the TV ships with, and apps marked Kept still offer only Disable. Its tables scroll sideways at narrow widths and enlarged text, and row actions wrap instead of clipping (#325).
- Desktop: **Force stop** in an app's detail panel (App List and Optimize), as in the Android app sheet. It re-measures afterwards, so RAM reads "Not running".
- Desktop: **The window opens where you left it** (#419): the same size and position, and maximized or full screen if it was when you closed it. The first launch opens centered. A window last on a monitor that is no longer connected opens on a connected one. On Linux under Wayland the window manager still chooses the position.
- Desktop: **Find remote** on the Remote tab for a Shield makes its remote beep. It appears only for a TV that reported itself as a Shield.
- Desktop: **Cmd+Left / Cmd+Right** (or Ctrl, or Alt on Windows and Linux, or Cmd+[ / Cmd+]) go back and forward between screens, as in a browser. Text fields keep their usual caret keys, and nothing moves while a dialog is open.
- Desktop and Android: use the Remote **Tab** button to move focus between fields on the TV.
- Linux: each release now includes a **Flatpak** bundle (`ATV.Optimizer_<version>_x86_64.flatpak`). It doesn't update itself, so the Auto-update switch is hidden there; the header and Settings say when a newer version is out. Install the next release's bundle the same way.
- Desktop and Android: a new app icon. The TV is now an outline on flat-bottomed feet, with three solid fader tracks and rounded knobs, on a lime gradient. The launcher icons, the desktop icon set and the in-app logo all use it.
- Desktop and Android: 16 more TVs show **Beta** instead of Not verified, each matched on its exact manufacturer, model and codename from anonymous reports: Google TV Streamer, Chromecast with Google TV (4K), Google W2, three onn. boxes, two Sony BRAVIA models, the SEI Robotics Box R 4K Plus and seven Xiaomi Mi Box and Mi TV models.

### Fixes and polish

- Desktop and Android: clearer, more consistent wording across both apps, the app catalog and error messages. One term per idea (disable and re-enable, catalog, Home app, Built-in and Google platform-tools for the ADB engines, Support ID), American spelling, fewer command names in messages meant for TV owners, and routine explanations moved behind help. Safety, privacy and consequence text keeps every fact it had.
- Desktop and Android: Private DNS, display scaling and animation-speed changes report success only once the TV reads the new value back. A custom Private DNS host that doesn't work puts the previous setting back. Display scaling shows an error when the TV's current size and density can't be read, instead of blank values.
- Desktop: the Temperature card shows what the TV reports about its reading, as the Android app does: Android's thermal status under the figure, and behind its help button the sensor, the source and that sensor's own throttling and shutdown points. It is coloured only when the TV reports throttling or the reading passes its sensor's threshold, instead of fixed 60 °C and 76 °C bands. A temperature with no status says so.
- Desktop: the Health tab no longer re-requests a failed report in a loop. It shows the error once, and Refresh tries again.
- Desktop: the Playback and Health tabs no longer crash when a TV reports two decoders for one video format or two network interfaces with the same name.
- Desktop: an APK install the TV refuses (for example `INSTALL_FAILED_VERSION_DOWNGRADE`) shows the decoded reason instead of a bare error, for Install APK and Copy to another device.
- Desktop: Install APK shows a bad drop's error and the drag highlight while a folder is listed or a file is staged, not only on the empty tab, and a listed APK reads Installed right after you install it.
- Desktop: APK backup file names are cleaned of anything that isn't a plain file-name character, and every backup stays inside the folder you chose.
- Desktop: Disable and Uninstall on a protected app say Protected and why.
- Desktop: on a kept app in the App List, **Change** (which undoes Keep) is always shown. It used to appear only while the pointer was over the row or the button had keyboard focus, so on touch screens, or at a glance, Keep looked permanent (#324).
- Desktop and Android: **Reinstall** restores the app for the same TV profile shown in App List, even when another profile is active (#233).
- Desktop: an app the TV gives no name for shows its package ID once in App List and Optimize, not twice.
- Desktop and Android: App List shows catalog apps meant for another TV family (a Shield-only app on a Google TV, say) under the other installed apps, instead of in neither section.
- Desktop: fixed clipped and squeezed text. The snapshot restore preview keeps a readable Item column, wraps package ids after their dots, and wraps long values such as the screensaver component instead of cutting off "Will become". A long App List name wraps onto a second line instead of being cut off (past two lines it ends in "…", with the full name on hover). Health's memory table breaks process names at dots and colons.
- Desktop: on narrow Launcher screens, status and actions wrap below the launcher name so takeover feedback stays readable at larger text sizes.
- Desktop: dialogs (Report a bug, release history, snapshot name, approval, Report this app) move focus inside when they open, keep Tab inside, close on Escape and return focus to the button that opened them. Report a bug lists what the report contains.
- Desktop: the explanations behind App List and Health badges open by click, tap or keyboard, not only on hover, and close on Escape.
- Desktop: the App List's per-row badges no longer add a Tab stop per row; the App, RAM and Last used column headers each have a **?** that explains them by keyboard.
- Desktop: question-mark help (in Settings and the macOS local network notice) opens as a small pop-over beside the button instead of pushing the rows below it down. It closes with the button, ×, Escape, or a click or focus elsewhere.
- App reports preserve explicit public HTTP(S) store/developer hostnames, including the reported app's Play Store id, in the preview and GitHub Details. Desktop and mobile share the privacy rules; device identifiers, other package ids, private-network or package-shaped hosts, URL credentials, query keys other than `id`/`hl`/`gl`, other query values and fragments remain redacted (#323).
- Desktop: deleting a file, changing display scaling and copying an app to another TV act only on the TV the confirmation asked about. If the app moves to a different TV while the question is open, nothing happens (#369).
- Desktop: a confirmation that never gets an answer counts as Cancel after ten minutes. Before, it blocked every later confirmation until the app restarted (#369).
- Desktop and Android: anonymous reports are much smaller (#367). A TV that returns no app usage, storage or memory figures is reported once a day as a known state, not as an error each time App List opens. On desktop, an error repeated the same day no longer attaches a log excerpt, scans that find nothing and TVs that haven't allowed the connection no longer attach one, and repeated error reports stop at 30 a day.
- Desktop and Android: Tweaks, snapshot save and restore, and other screens that read many settings at once work with older adb and TVs that refuse a command over 1024 bytes ("bad service name length", "service name too long"). Long reads are now split into several shorter ones.
- Desktop and Android: a Health report that the TV cuts off partway shows the readings that arrived, with the rest as unavailable, instead of failing with a page of raw output. A health error that quoted the TV's display dump is no longer labeled as a protected app.
- Desktop and Android: uninstalling an app that is already removed for the TV's user marks it removed instead of showing "not installed for 0". When a TV's firmware refuses a removal ("is a core application", "This command is illegal") or won't let ADB turn an app back on, the error says so in plain words. A package manager that briefly doesn't answer ("Failure calling service package: Broken pipe") is asked once more before the app reports a failure.
- Desktop: a TV that drops the connection while the device list reads its details ("error: closed") is asked once more before its row is left without details. That error, and "device still authorizing", now get the connection and approval codes in error details and reports.
- Desktop and Android: typing the TV's MAC address where its IP belongs, to connect or to pair, says so and points to the TV's Network settings. Harmless typos in an IP address are fixed instead of refused, and the TV is then listed under the corrected address: a trailing dot (`192.168.1.8.`), a doubled dot (`192..168.1.8`, only when four valid numbers remain) and a port in brackets (`192.168.1.8[5555]`).
- Desktop: Settings › ADB checks that a downloaded Google platform-tools adb actually runs before it replaces the current one. If it can't start, exits with an error or is stopped by the system, the old adb stays; when it was stopped (on a Mac, macOS may block it) the error suggests the built-in engine. One that is only slow to answer, as on a first antivirus scan, is still installed. When macOS or anything else stops adb with a signal, the error now says so and suggests Settings › ADB › ADB engine › Built-in, instead of "exit code None".
- Desktop: Remote under Google platform-tools on Windows no longer fails to copy its helper to the TV when the app's install path was handed over in Windows' long `\\?\` form.
- Desktop: Files shows "No such directory" and "Permission denied" for a folder the TV can't list, instead of a raw adb error.
- Desktop: Disconnect on a network TV that adb already dropped says "Already disconnected." instead of an error.
- Desktop: installing an APK over a copy signed with a different key says "The installed copy is signed differently." and that uninstalling it first removes that app's data.
- Anonymous reports: unauthorized and offline TVs in the device list are no longer reported as TVs with no details; only a connected TV that returns no details is.
- Anonymous reports: a launcher switch that stops to ask before disabling the stock launcher is no longer reported as a failed launcher change, and every failed launcher change now carries its reason and a code.
- Anonymous reports: the report server keeps raw reports for 30 days instead of 90, and its privacy policy and Android's More › Privacy help say so. Per-model totals are kept longer, as before.

### Android app

- **Commands to a TV run side by side**, as on desktop, so screens that load several readings at once (Dashboard, Tweaks, an app's details) no longer wait for each in turn. The app opens up to three extra connections to the TV with the key the TV already allows, and each must report that TV's hardware ID first.
- **Files moves files both ways.** **Upload to this folder** sends files you pick on the phone to the TV folder you are browsing. A file with the same name is replaced only after you choose **Replace**, and an upload that is cut off never replaces the file already there. **Save a copy** and **Share** send a TV screenshot, or a file copied off the TV, to the phone's storage or to another app.
- **Upload to this folder** takes up to 64 GiB at a time (was 2 GiB), so long videos from a phone or tablet fit (Install APK stays at 2 GiB). Uploads get time in proportion to their size (15 minutes plus about a minute per 60 MiB, twice that for a new file, which the TV copies into place) instead of a flat 15 minutes, and a file of 4 GB or more bound for a FAT32 USB drive is refused before anything is copied. The phone needs room for a copy of what you pick, and the TV or drive about twice the file's size while the upload finishes; keep the app open until a large upload is done. Desktop uploads with the built-in ADB engine get the same longer time limit.
- **More › Install APK** installs an APK, or a set of split APKs, picked on the phone. It compares the APK's native code with the TV's processor, and nothing installs until you confirm.
- **More › Device logs** reads the TV's recent system logs, with the same filters and limits as the desktop Logs tab.
- **More › Shell** (Pro) runs `adb shell` commands on the TV, like the desktop Shell tab: the same presets and your own bookmarks, and it refuses obvious commands that would disable a protected system app (a basic check, not a guarantee). Run stays off until you tick the risk warning for that TV, which is remembered for that TV only, and a TV that doesn't report a hardware ID can't use it. Commands stop after 30 seconds, and what you type is kept out of the debug log.
- Optimize matches desktop. **Select all is gone**, so each removal is chosen by hand; Keep all clears every choice. Restore gains **Re-enable all disabled** and still starts with only the apps we recommend bringing back (the same as desktop). A row set to Uninstall says how that app comes back, and so does the confirmation. After a run changes the TV, Optimize offers **Save this setup as a snapshot**. Uninstall confirmations in the app sheet carry the same per-app detail, and the sheet gains **Back up APK**, which saves the APK into the app's private storage on the phone, listed on Backups. The Snapshots help no longer suggests copying a setup to another TV.
- Optimize rows no longer print a paragraph under every app. Each row shows its name, safety tier, action and its choice, and **If you remove it** unfurls what the app does and what removing it costs. A Caution app the plan selects, or a Caution or Unknown app you choose to remove, unfurls on its own, and the Apply confirmation still names every removal with its reason. Routine notes on other screens moved behind their help buttons.
- **More › Settings › Temperature** switches every temperature in the app (Home, Devices and Diagnostics, including sensor thresholds and how far a reading is from them) between °C and °F. Celsius stays the default, and the choice is kept on the phone.
- **The phone's volume buttons control the TV** while Remote is open. They keep their normal phone behavior on other screens and while a help sheet or text field is open.
- Google Play: **Pro sales show as sales.** When a Google Play Console discount on Pro is running, Buy Pro charges the sale price, and More and the Pro sheet show the regular price struck through, the percentage off and when the sale ends, from what Google Play reports. The price is checked again on each launch and resume, and right before the purchase sheet opens, so a sale that starts or ends is the one charged.
- Google Play: **Leave a tip.** Once you own Pro, More's Licensing card has a quiet "Leave a tip" link with $2, $5, $10 and $20 tips at Google Play's local prices. A tip says thanks and unlocks nothing, and you can leave one as often as you like. Buying Pro is now a single $4.99 option; the $9.99 and $19.99 "Support me" prices are gone, and anyone who bought one keeps Pro.
- A Pro purchase or promo code redeemed outside the app (on the Play Store website or in the Play Store app) unlocks Pro as soon as Google Play reports it while the app is open, and on the next launch or return to the app otherwise, with a "Pro unlocked" note. Restore purchases now says it is for exactly that, and when it finds nothing it says a code redeemed on the website can take a few minutes to reach the phone. Buy on an account that already has Pro says it's restored and that nothing was charged, instead of "You already own ATV Optimizer Pro".
- Setup says where Developer options is, and every "Allow debugging?" hint says to tick **Always allow from this computer** so the TV stops asking on each connect.
- Reconnecting to a saved TV checks its hardware ID before sending it anything, PIN pairing says when it worked, and setup offers Privacy and a choice of a public (GitHub) or private diagnostic report.
- The TV list shows each TV's name again on Android 13 and older, where every row said "Name unavailable". The app asks each TV it finds for its Cast name over the local network; the name is only shown, never used to identify a TV.
- A saved TV shows the name it advertises now beside the name it was saved under, including older entries saved as "Android TV". The name is only shown, never used to identify a TV.
- Help (**?**) links open a short sheet over the screen instead of expanding into it.
- The app no longer opens to a blank screen on phones with an old Android System WebView (such as Android 11 phones still on the WebView they shipped with), sheets no longer fail on WebView 88–91, and toasts, warnings and borders keep their colors on WebView 88–110. WebView 88 or newer is needed; an older one shows how to update it in Google Play instead.
- File transfers, the Remote, Shell and the other extra connections to a TV no longer put an "Allow debugging?" prompt on it. If the TV no longer allows the phone, the action stops and says to request approval again and tick **Always allow from this computer**.
- Connection diagnostics now note when a TV asks to allow the phone again after it already allowed the same key, and what started that connection (a reconnect, automatic recovery or an extra connection). The key and the TV's identifiers stay on the phone.
- Tweaks no longer shows **Cached background processes**. It only reported a limit the app can't change, and the old setting it offered to remove had no effect on the tested Shield TV.
- Send Text keeps what you typed when the app silently reconnects to the same TV; it still closes when a different TV answers. A Reboot or Emergency recovery confirmed across a reconnect asks you to confirm again, and a reboot's result is shown even when the TV drops the connection as it goes down.
- The phone's ADB key is written safely in one step, and a damaged key is reported as such instead of being replaced silently, which would have un-paired every TV.
- APK backups are capped at 2 GiB.
- Switching the phone to a right-to-left language no longer drops the TV session.
- Back closes the top dialog or sheet before leaving the screen.
- Google Play pre-launch and Firebase Test Lab devices send no anonymous reports at all, and the TV IP address field no longer autocompletes, capitalizes or spell-checks what you type.

## v2-2.5.1 — 2026-11-20

A fix for confirmations, which didn't stop anything in 2.5.0. Update if you use the desktop app.

- Desktop: **Fixed: confirmations didn't stop anything in the installed app (2.5.0 and earlier).** On macOS, Windows and Linux the "Are you sure?" questions never appeared and every action went ahead as if you had said OK: deleting files or snapshots, reboot, snapshot restore, Re-enable all, Optimize's Run plan, display scaling, uninstall and the rest. They now open a native dialog, and Cancel cancels. Naming a snapshot uses the app's own dialog, so Save snapshot and the Launcher's "Save snapshot first" work on macOS, where they did nothing.
- Linux AppImage: updating in the app works. Each AppImage was repacked after it was signed, so since in-app updates arrived in 2.0.0-beta.14 the app rejected every AppImage update as having an invalid signature and stayed on its version. The release now signs the repacked file and checks every update signature before publishing, so an AppImage from 2.0.0-beta.14 through 2.5.0 can update to this version in the app.

## v2-2.5.0 — 2026-11-04

ATV Optimizer now uses its own name everywhere and moves your settings and snapshots over on first launch. On a Mac, click **Allow** when macOS asks to find devices on your local network. TVs that disappeared after updating on a Mac are found again. Also new: a Settings screen, a support ID and Send logs to developer, each TV's support status, clearer connection errors, and Shell bookmark, App List and snapshot improvements.

### The rename

- **ATV Optimizer now uses its own name everywhere, and moves your data over on first launch.**
  The app identifier is now `com.atvoptimizer.app` and the data folder is `ATVOptimizer`
  (`~/Library/Application Support`, `%LOCALAPPDATA%` or `~/.local/share`). The first launch copies
  your settings, saved snapshots, screenshots, logs and anonymous report ID (with your choice to
  send reports or not) from the old `ShieldOptimizer` folder and the old WebView profile. Nothing
  is moved or deleted, so the old copies stay where they were. If the copy can't finish, the app
  keeps using the old folder and tries again next launch. The adb the app downloaded is not
  copied; the app keeps using it from the old folder until you install platform-tools again.
- macOS: the first launch asks again whether ATV Optimizer may find devices on your local
  network, because that permission belongs to the app identifier. Click **Allow**. System
  Settings › Privacy & Security › Local Network may then list ATV Optimizer twice; the old entry
  is the previous version and can be left alone. Until you allow it, the adb server the previous
  version left running can't reach your TVs; after you allow it, the app restarts that server.
- Windows: installing this version with the `-setup.exe` installer, or updating in the app from
  a setup install, closes and removes a leftover **Shield Optimizer** install (from 2.2.0 or
  earlier) that the 2.3.0 update left beside ATV Optimizer, with its shortcuts and its
  Add/Remove Programs entry, and points your Start menu, desktop and taskbar shortcuts at the new
  program. Your settings and data are not touched. The `.msi` installer doesn't do this; remove a
  leftover Shield Optimizer from Add/Remove Programs yourself (without ticking "Delete the
  application data").
- Windows: if you installed with the `.msi`, a taskbar pin from 2.4.1 or earlier still points at
  the old program, which the upgrade removed, so it no longer opens the app. Unpin it and pin ATV
  Optimizer again. Start menu and desktop shortcuts are updated. The `-setup.exe` installer moves
  pins over itself; if one still doesn't open the app, re-pin it the same way.
- macOS: a copy still named `Shield Optimizer.app` renames itself to `ATV Optimizer.app` when you
  quit it, unless a Homebrew cask manages it or that name is taken. Homebrew users: the cask is
  now `atv-optimizer`, and `brew upgrade` moves you over.
- Linux (`.deb` and `.rpm`): after updating from 2.4.1 or earlier in the app, the app may not
  reopen by itself, because the program is now `atv-optimizer`. Reopen it from your app menu.
- The adb and subnet overrides are now `ATV_OPTIMIZER_ADB` and `ATV_OPTIMIZER_SUBNET`. The old
  `SHIELD_OPTIMIZER_*` names still work.

### Connections

- macOS: TVs no longer disappear after an update. The ADB server the previous version started kept running, and once the new version opened, macOS cut that server off from your network: every connection failed with "No route to host", even by IP, until ADB was restarted by hand. When the app can reach a TV that ADB can't, it now restarts ADB itself and tries again. The app is also signed under its own identifier now, instead of one that changed with every build.
- macOS: the app now asks for Local Network access when it starts, and says why, instead of the request coming from adb partway through the first scan. While macOS is blocking it (every TV then fails with "No route to host", even by IP, though adb in Terminal still works), Devices says so and offers to open Privacy & Security, where Local Network is, and the notice clears once access is on. A "No route to host" connect or pair failure on a Mac suggests Restart ADB, since macOS can cut off an ADB server an earlier version left running after an update, and points at Local Network settings only when the app's own check can't rule a block out.
- Connection help opens automatically when discovery finishes with no devices and recommends Restart ADB, with confirmation before restarting the shared server.
- Desktop: verify the exact ADB transport before reporting Add by IP, Scan LAN or restart reconnection success. Keep authorization prompts distinct from offline failures, retain scan failure details, and retry an unchanged failed Add by IP once after an explicitly confirmed server restart, even if another TV remains offline (#235).

### Added

- Desktop: a Settings screen (the gear in the header) gathers anonymous reports, your support ID to quote when reporting a problem, Send logs to developer, theme, auto-update, ADB and debug logging in one place.
- Desktop and Android: show each TV's support status (Fully supported, Supported, Beta, Not supported, Not verified) with a one-line explanation, and a clear banner on TVs the app doesn't support, such as Amazon Fire TV. The status is informational and never loosens a safety check.
- Desktop and Android: anonymous device and error reports, on by default with a one-time notice and a setting to turn them off. Reports carry the TV's make, model and Android version and which actions worked; never serial numbers, IP addresses, TV names, app lists or file paths.
- Desktop and Android: errors in connect, scan, pairing, app changes, Optimize and snapshot restore now show a plain-language message, a short error code and a Copy details button.
- Desktop and Android: when Scan LAN or wireless discovery finds nothing, or a TV is listed but gives no details (unauthorized, offline, or a blank make and model), the anonymous report now says what the app saw: counts and timings, the adb version and where it came from, what mDNS found and how many network interfaces there are, never an address, serial or name.
- Desktop: a support ID (the first eight characters of the random report ID, such as `7D0B-0B9E`) is shown in Settings › Privacy & diagnostics and in the Report a bug dialog while reports are on, and is included in the bug report, so the developer can find your reports when you ask for help. Failure reports from the desktop app also carry a short, redacted excerpt of its connection log, at most 20 a day.
- Desktop: Send logs to developer, in Settings › Privacy & diagnostics, uploads a redacted summary and the last 256 KB of the app's log under your support ID, only when you press it and confirm. It works with reports off. Logs are deleted after 30 days.
- Desktop: edit the name and command of custom Shell bookmarks, and add built-in bookmarks for uninstalling a package and listing all, enabled, system, or APK-path packages. Package bookmarks target Android user 0 (#259, #262).
- Desktop: filter the App List to enabled or disabled packages, including other installed apps. App inventory now targets user 0 to match package actions (#261, #233).
- Desktop: add clearly labeled Delete controls to both snapshot lists, with confirmation and error handling. Deleting a local snapshot does not change the TV (#260).
- Desktop and Android: include the already-redacted Report this app note in the GitHub form's Details field, while preserving the manual-paste fallback for long reports (#258).

### Changed

- Desktop: move optional explanations into keyboard-accessible help sections while keeping safety warnings, permission consequences and errors visible.
- Settings explanations now open from question-mark help controls, keeping the default screen compact while retaining privacy and ADB warnings at confirmation.
- Log-upload errors no longer assume your internet connection caused a server failure.
- Center snapshot actions against each saved snapshot, keep wrapped actions grouped, and polish snapshot tables, file actions, Shell controls and narrow Settings/header layouts. Remove the duplicate support-badge tooltip that widened narrow windows.

**Known issue — ADB discovery and reconnection:** this batch improves Scan LAN, Add by IP and
restart recovery. Physical confirmation of the SHIELD/macOS failure in [#235](https://github.com/bryanroscoe/shield_optimizer/issues/235) is
still outstanding, so it is not a confirmed fix for that report. The desktop app continues to use
platform-tools; native Rust ADB remains experimental.

## v2-2.4.1 — 2026-10-23

**Known issue added 2026-11-03 — ADB discovery and reconnection:** a SHIELD TV Pro on macOS
running 2.4.1 has been reported missing from Scan LAN, or later appearing OFFLINE, until connected
with standalone ADB and refreshed in the app. In-app Restart ADB did not recover the reporter's
connection. See [#235](https://github.com/bryanroscoe/shield_optimizer/issues/235) for the report and recovery details.
Connection-recovery improvements are merged for the next desktop release and await physical
confirmation; they are not included in 2.4.1.

Google TV launcher switching works properly now: Setup Wraith, Google TV's setup helper, no longer takes the Home button back after you change launchers (#122, #157, #158). Also new: a Logs tab, Stop ADB when quitting, Report this app, app storage details, restart after updating, patch notes on demand, a proper right-click menu, and Ask again for a TV whose debugging prompt was missed. 2.3.1 was prepared but never published, and the 2.4.0 build failed before anything was
published; everything both listed is in this release.

### Added

- Add a read-only desktop Logs tab with severity, tag and main-process filters, bounded recent snapshots, local text search and optional auto-refresh that stops when leaving the view. Raw logs stay out of automatic debug reports.
- Desktop: Stop ADB when quitting, beside Restart ADB on Devices, off by default. The adb server otherwise keeps running after the app closes and holds every network device's connection open, so the TV goes on receiving adb traffic. Turning it on stops that server for every tool on the computer (Android Studio, scrcpy, a terminal), which the setting says. The server is still left running while the app is using adb (an open Remote, a command in progress), when the app restarts for an update, and when adb is pointed at a non-default server.

- **Each catalog entry now records when it was reviewed and why** (#101).
  Entries carry a `reviewed_at` date and their `sources`, plus a
  `device_scope` on the Shield and Google TV lists. All 89 entries were dated
  from git history. Tests reject malformed or future dates, and they reject any
  scope that disagrees with the list the entry lives in. They also require
  every Safe entry to carry a date. The app detail panel shows "Reviewed
  <date>" beside a catalog verdict.
- **A local triage tool for user reports** (#101). `tools/registry-triage`
  reads a folder of mobile diagnostics exports and desktop bug-report
  bundles. It prints the packages they mention, with report counts, device
  scope and today's verdict, for a person to review. It never writes the
  catalog, and a report never makes an app Safe.
- **Report this app** (#100). The app detail panel can report an app that is
  missing from the list, or an entry that looks wrong. You pick a reason, add
  an optional note, and see the exact report: the package and app name, the
  device family and Android version, and the verdict shown with its source.
  The installed and enabled state, RAM and storage go in only if you tick the
  box. It never includes a serial, an IP address or any other app. Nothing is
  sent automatically: you can copy it, save it as a file that `registry-triage`
  reads, or open a prefilled GitHub issue that you submit yourself. A report
  asks for a review and never changes an app's verdict.

- **Patch notes are always one click away.** Click the version next to the app
  name to see the last few releases, newest first, with the installed one
  open and older ones collapsed, plus a link to every release on GitHub. They
  are bundled with the app, so this works offline.

### App details

- **Installed storage, separate from RAM.** Opening any app row now shows the
  app's installed size, its data and its cache, read in one batch from
  Android's `dumpsys diskstats`. Data includes cache, so the two are never
  added together. When diskstats has no row for an app, the panel falls back to
  the size of its APK files and says that data and cache are unavailable.
- **Every figure says where it came from and when.** RAM is PSS from
  `dumpsys meminfo`, storage is from `diskstats`, and last used is from
  `usagestats`, which keeps roughly a year of history. Each one shows the time
  it was read. A read that failed shows "Unavailable" with the reason, never a
  zero. A **Re-measure** button reads all three again.
- **One detail panel everywhere.** The App List, "Everything else" and the
  Optimize wizard all open the same panel with the same numbers. The panel is
  read-only: removing or restoring an app still goes through the row's
  existing, safety-checked buttons.

### Fixed

- **A TV whose debugging prompt was missed could not be asked again.** Android shows the
  prompt once per connection, and Scan counted a TV still waiting on it as connected. Scan now
  reports it as needing authorization, and its row has **Ask again**, which reconnects that one
  TV so it prompts again. No other TV is touched.
- **Uninstall could remove the only enabled launcher**, leaving the TV without a Home screen.
  It now refuses, as Disable already did.
- **Projectivy and the other listed launchers read Unknown in the App List.** They now read
  Caution, as third-party Home screens, with what removing one actually risks.
- **The device tabs and page were cut off in windows narrower than about 1100 px.** The page
  now fits the window, every tab fits at the default size, and the tab strip scrolls with a
  fade where tabs run past it. The Stop ADB when quitting explanation is now its tooltip.

- **Find app backups said a folder "couldn't be searched" when it simply didn't exist**
  ([#86](https://github.com/bryanroscoe/shield_optimizer/issues/86)). SmartTube can keep
  backups in any of three folders, and most TVs only have one of them. A missing folder now
  reads as no matches; only a search that actually failed is reported as not searched.

- Launcher source pages remain available for installed and current-default launchers. Projectivy links to its official GitHub releases; opening the page never uninstalls or changes the current launcher (#161).

- **The Memory table cut off long process names and dropped PIDs**
  ([#97](https://github.com/bryanroscoe/shield_optimizer/issues/97)). Health's Memory
  table now shows each process's full name and its PID.
- **Disabling the stock launcher from the App List or Optimize left Setup Wraith on**
  ([#157](https://github.com/bryanroscoe/shield_optimizer/issues/157)). Every way of
  disabling Google TV's stock launcher now turns Setup Wraith off with it, once another
  launcher holds Home, using the same checks as Disable stock launcher. If no other
  launcher holds Home yet, Setup Wraith is left on and the app says how to finish.
- **"Enable & set default" on the stock launcher left Setup Wraith off**
  ([#158](https://github.com/bryanroscoe/shield_optimizer/issues/158)). Turning the stock
  launcher back on by any route now turns Setup Wraith back on too, on desktop and mobile.

- **Disabling the stock launcher on Google TV now turns off Setup Wraith too, so
  it can't take the Home button back** (#122). Google TV's setup helper
  (`com.google.android.tungsten.setupwraith`) declares a Home screen, and with
  the stock launcher gone it became the fallback Home. The takeover now
  disables it together with stock, only after your launcher is confirmed as
  Home, and checks again afterwards. If anything fails, stock and Setup Wraith
  are both re-enabled, as is re-enabling stock from the Launcher tab. The pairing lives in `launchers.json`, so a Shield, which
  has no Setup Wraith, behaves exactly as before. Emergency Recovery re-enables
  both. The Launcher tab now always says whether Setup Wraith is on or off, warns
  when it is on with stock off, offers a one-click **Turn it off** (guarded and
  verified like the takeover) and a **Re-enable Setup Wraith** button for when
  Google asks you to sign in again or you need to pair a remote. The confirm
  names both effects, and the bug-report bundle records its state.

- **An app report no longer carries state from before an Optimize run**
  (#138). Right after a run, the page re-reads package states in the
  background. A report opened in that window with state included could carry
  the pre-run state. It now reports the state as unknown until the re-read
  lands, then shows the new state.
- **Or from during one** (#147). A report opened while an Optimize run is
  still working through its plan now gives every app's state as unknown, from
  the run's first change until the post-run re-read lands.
- **A report's note redacts more** (#143). A serial is redacted whatever its
  casing, and a serial shorter than four characters is redacted where it
  stands as a whole word. Package ids other than the reported app are
  replaced with `[redacted]` too, so a pasted package list cannot carry other
  installed apps into the report.
- **Opening a device by a second adb address works** (#139). adb can hold one
  device under two keys (its wireless debugging name and `IP:port`), and the
  device list shows it once. Opening the device page by the key the list did
  not keep said "device not found". The key now resolves to that row through
  the hardware id its own connection reported, never through its address, and
  the page moves to the row's key.
- **`registry-triage` says when a mobile export was truncated** (#135). The
  mobile collector drops its oldest records once it reaches its cap and marks
  the export `truncated`. The tool ignored that flag. It now names each
  truncated export in its summary and in `--json` output. While a batch holds
  one, every count is marked as a lower bound, because the capped export
  cannot say which packages it dropped.
- **The Launcher tab named Setup Wraith as the current launcher after a
  successful switch** ([#122](https://github.com/bryanroscoe/shield_optimizer/issues/122)).
  With the stock launcher disabled and Google TV's setup wizard (Setup Wraith)
  still enabled, setting Monet as default worked, but the app kept showing
  Setup Wraith. The app asked Android's intent resolver, which ranks Setup
  Wraith's high-priority Home filter first. It now asks for the Home role
  holder, which is what the Home button opens, and only falls back to the
  resolver on builds without the role command, or when the resolver names an
  enabled stock launcher that overrides the role on that build. The ACTIVE
  tag, the current Home app, snapshots, the restore preview, the stock-launcher step and the
  bug-report bundle all use this one reading. When the two disagree, the
  bug-report bundle says so. Setup Wraith's row now reads "Google TV setup
  helper — not a launcher", has no Set as default button, and its Disable
  button asks first and explains the risk. Setup Wraith also no longer counts
  as a Home screen when the app checks whether disabling a launcher would
  leave the TV with no Home screen.
- **The "what's new" pop-up shows after an update again.** It read the new
  version's notes from GitHub on the first launch and marked the version as
  seen whether or not they arrived, so one slow or failed request (the 2.2.0 →
  2.3.0 update hit exactly that) lost the pop-up for good. The notes now ship
  inside the app, and a version only counts as seen once its pop-up has been
  closed. Anyone the bug skipped sees the 2.3.0 notes on their next launch.
- **Restart after an update.** When an update finishes installing, a prompt
  offers Restart now or Later, and the header keeps a Restart button. Download
  progress is shown as a percentage. If the app can't restart itself it says
  to quit and reopen instead of doing nothing. On Windows the installer closes
  and reopens the app itself, so no second launch is offered there.
- **Right-click no longer shows the webview's own menu** (#129). It offered
  Open Link in New Window, Download Linked File and Share on a device row, none
  of which mean anything here. Device rows now get a small app menu instead:
  Open (or Open anyway), Copy IP, Copy serial, Copy diagnostics and Forget. App
  rows get Copy package name. Text fields, the Shell output and selected text
  keep Copy, and the menu works from the keyboard (arrow keys, Escape to close).
- **The Background Process Limit tweak didn't do anything, so it's gone**
  (#99). It wrote a setting that Android doesn't read. On a Shield TV Pro
  (Android 11), setting it to 1 left Android's limit at 32 cached apps. Tweaks
  now shows the limit Android is actually using and explains how to change it
  in the TV's Developer options. If an earlier version left the setting behind,
  a Remove old setting button deletes it. The rest of the Tweaks text was also
  rewritten in plainer words.

## v2-2.3.0 — 2026-09-30

### Renamed to ATV Optimizer

- **The desktop app is now called ATV Optimizer** — same app, new name and a new
  lime TV icon that matches the mobile companion. Nothing under the hood moved:
  the application identifier (`com.shieldoptimizer.app`), the `ShieldOptimizer`
  data folder holding your snapshots and downloaded platform-tools, and the
  auto-update channel are all unchanged, so this arrives as an ordinary update
  and your saved devices and snapshots are exactly where they were.
- **Windows** upgrades in place: the installer's upgrade code is pinned to the
  one the old name derived, so the MSI replaces the existing install rather than
  asking you to uninstall first.
- **macOS**: Homebrew users get the renamed bundle on the next
  `brew upgrade --cask shield-optimizer` (the tap and cask names are unchanged).
  If you installed from the `.dmg`, the app you already have keeps the filename
  `Shield Optimizer.app` until you reinstall from this release's DMG — after
  that you can drag the old `Shield Optimizer.app` to the Trash.
- **Linux**: the AppImage / `.deb` / `.rpm` filenames now start with
  `ATV.Optimizer` instead of `Shield.Optimizer`.

### Fixed

- **Forget didn't work the first time on a Wireless debugging device.** adb often holds one
  phone or TV under two connections (its mDNS name and its `IP:port`), and Forget dropped
  only the one the row showed, so the row stayed. Forget now drops every connection with
  the same verified hardware id (never matched by address). If the device is still
  advertising Wireless debugging, adb reconnects it within seconds; the app now says so,
  shows it coming back, and explains how to stop that (turn off Wireless debugging, or
  remove this computer under Paired devices on the device).
- **After Pair PIN, the device didn't appear until the pairing dialog was cancelled.**
  After a successful pair the app now asks you to close the pairing dialog, then watches
  mDNS for up to 45 seconds for the device's advertised connect port and connects to it
  by itself. It never guesses a port and never reuses the pairing port. When the device
  connects, the pairing panel closes and the new row is scrolled to, briefly outlined, and
  given an **Open** button (or **Open anyway** with a note for a device that isn't a TV).
  Cancel, or 45 seconds without an advertisement, falls back to the connect box, already
  filled in with the device's address.
- **Pair and connect errors were raw adb text.** A mistyped IP showed "protocol fault
  (couldn't read status message): Undefined error: 0". Unreachable addresses, a wrong PIN
  and a closed or expired pairing dialog now get a plain sentence about what to check,
  with adb's own words under **Details**. The pairing box also warns, without blocking,
  when the address isn't on this computer's network ("typo?").
- **Buttons on a "not an Android TV" row sat above the row's centre line.** Open anyway,
  Copy diagnostics and Forget now line up with the rest of the row.
- **Help text told people to run `adb` in a terminal.** The app bundles its own adb, and a
  different one restarts the shared adb server and drops every connected device. The
  "no authorization prompt" steps now say to wake the TV, use Forget and Add by IP, and
  only then Revoke (which un-trusts every computer). The Wireless debugging "Forget this
  computer" step is offered only for Wireless debugging connections. The pairing and
  Devices copy no longer implies every Android 11+ device needs pairing.
- **A real Android TV was refused as "Not an Android TV"**
  ([#120](https://github.com/bryanroscoe/shield_optimizer/issues/120)). 2.2.0 decided
  from one property (`ro.build.characteristics`) and treated its absence as proof. The
  app now also asks for the `android.software.leanback` feature, and only calls a device
  "not a TV" when it positively says it is a phone, tablet, watch, car or emulator.
  Anything in between opens normally with an "Unconfirmed TV" tag.
- **A device that positively said it is not a TV had no way in at all**
  ([#120](https://github.com/bryanroscoe/shield_optimizer/issues/120)). It now offers
  **Open anyway** behind a short confirm; the choice is remembered by hardware id
  (never by address), so a re-recognized device opens directly next time and keeps a
  muted NOT A TV tag.
- **A successful pairing dead-ended at a Connect IP field that wanted different
  information** ([#88](https://github.com/bryanroscoe/shield_optimizer/issues/88)).
  After Pair PIN succeeds, the connect box is now pre-filled with the paired host and
  a trailing colon and takes focus, with a one-line prompt for the separate port from
  the TV's Wireless debugging screen.
- **Setting a launcher as default could report failure and roll the stock launcher
  back even though the switch had actually worked**
  ([#122](https://github.com/bryanroscoe/shield_optimizer/issues/122); onn 4K Pro).
  Verification now polls for about 5 seconds with backoff instead of ~1.6s, treats
  `cmd role get-role-holders` naming the target as confirmation on its own, and keeps
  polling through a transient HOME holder (Google TV's Setup Wraith) instead of
  treating it as a mismatch. The stock launcher is only re-enabled when it positively
  still holds HOME once the window ends — never just because the resolver hasn't
  caught up yet.
- **Dead-end "Update available" badge after every release**
  ([#119](https://github.com/bryanroscoe/shield_optimizer/issues/119)). The GitHub-API
  check no longer drives a clickable badge; only the in-app updater does. While a
  release is propagating the header says "rolling out" and nothing more.
- **Optimize showed "Safety unavailable" on apps that were already disabled.** The tab
  never asked for their verdict. Every installed row is checked now, so a disabled
  Live Channels Provider reads Caution, as it does on the App List.
- **Shell's Run button ignored the acknowledgement tick.** The tick was re-read from
  storage after every inventory load and, for a TV with no readable hardware id, never
  stored at all. It is resolved once per device and holds for the visit; it is
  remembered across visits only by hardware id, never by address, and a disabled Run
  now says why on hover.
- **Icons sat below their labels** in every button and heading. One global rule fixes
  all of them, and a new test measures every icon-bearing control on every screen.
- **The Launcher tab listed ordinary TV apps as Home apps.** PBS Kids, YouTube, Plex and
  the Play Store all read "HOME APP", because every TV app's launch activity carries the
  leanback category. Only apps that actually declare a Home screen are listed now.
- **A fresh snapshot always proposed a launcher change.** The launcher only counts as a
  change when it differs from the TV's current Home, and restoring skips the launcher
  switch entirely otherwise. The preview's "Now" column shows the value already on the
  TV instead of "—".
- **Health and the App List disagreed about the same app.** Health downgraded a reviewed
  app to Unknown; both now read the one verdict.
- **Optimize offered Uninstall on apps the Play Store can't give back.** Those rows offer
  Disable only. Sideloads such as SmartTube and TizenTube still offer Uninstall, and the
  confirmation names where to reinstall them from and suggests backing up the APK.
- **"Select all safe" armed Caution and Unknown rows.** It now arms only rows rated
  Safe to remove.
- **Forget sat above the chevron** on device rows, and fifteen other rows mixed buttons
  and icons off one centre line. The alignment test now also checks that sibling
  controls in a row share a centre line.
- **Play-installed Amazon and Google apps were filed as system apps** under Everything
  else. Only packages missing from the third-party list count as system now.
- **A file dropped on Files was also staged by Install APK**, which stays mounted while
  hidden. Each tab ignores drops unless it is the one showing.

### Added

- **Report a bug** (the bug icon in the header): a diagnostics bundle you can copy or
  paste into a GitHub issue, with app/OS/adb versions, the selected TV's properties
  and TV evidence, its Home handlers, and the tail of the app log. Nothing is sent
  automatically. A **Debug logging** switch raises the log level for adb calls; logs
  live in the app data folder under `logs/` (Open logs folder is in the same dialog).
- **Copy diagnostics** on any device row the app cannot confirm or open.
- **Monet Launcher** ([#121](https://github.com/bryanroscoe/shield_optimizer/issues/121))
  in the Launcher tab. The launcher catalog now lives in `launchers.json`, each custom
  launcher has a Source site link to its developer's page, and the tab links to the
  issue tracker for the next request.
- **Forget** on every network device row, not only unreachable ones.
- **Set another app as Home…** under Launcher › Advanced: pick any installed app and
  the app asks Android to make it Home, then reports honestly whether Android accepted
  it. It never disables the stock launcher. That is a separate **Disable stock
  launcher** button, enabled only once something else is Home, with a confirmation and
  an offer to save a snapshot first. The TV always keeps at least one Home screen.
- **Open Play Store on TV** for a missing launcher shows a success callout and refreshes
  the list every few seconds for a minute, until the app appears.
- **Files drag and drop**: drop files on the listing to upload them into the folder on
  screen. Folders are refused with a message.
- **GitHub issue forms** for bug reports, device support and launcher requests. Report a
  bug opens the bug form and fills in the diagnostics field when the bundle fits in the
  link; otherwise the dialog asks you to paste it.
- Names and one-line descriptions for many more packages under Everything else. These
  are descriptions only; the verdict stays Unknown.
- **A Screensaver tweak** ([#123](https://github.com/bryanroscoe/shield_optimizer/issues/123))
  on the Tweaks tab: reads `secure.screensaver_components`, offers AOSP's Basic
  Daydream (present on every Android TV build), and can restore whatever was
  configured when the tab loaded — without needing to know a vendor screensaver's
  component name. Google TV's Ambient Mode is now in the app catalog too.

### Changed

- **The license is now all rights reserved**
  ([#124](https://github.com/bryanroscoe/shield_optimizer/issues/124)). The package
  manifests declared MIT, which contradicted the intent; they now say UNLICENSED
  (npm) / LicenseRef-Proprietary (Cargo), backed by a root `LICENSE` file. Vendored
  third-party code keeps its own license.
- Health: Swap is a headline figure like CPU and Temperature, CPU has a meter, and
  Temperature is coloured by tier with a plain-words tooltip on each.
- App List and Optimize rows: the disclosure chevron sits at the left and the whole row
  toggles the detail. Optimize's per-row action is a radio group with the plan's choice
  labelled, and the header walks through review-then-run.
- Every hover hint is instant and short; the long explanations moved into the detail
  panels.
- Remote: Paste sits inside the typing box; the explanation is one sentence.
- Install APK: the rail is "Popularly requested sideloads" with a link to suggest more.
- Catalog descriptions for 52 entries now say what the component does and what
  disabling changes, instead of naming it.
- **One safety and recommendation vocabulary** across the App List, Optimize and Health:
  Protected, Caution, **Safe to remove** (was "Safe"), Unknown. Recommendations read
  **Uninstall** only when the app can be reinstalled from the store, **Disable**
  otherwise, and never "Remove". Apps worth removing only if unused read "Review:
  disable if unused" or "Review: uninstall if unused".
- Health › Top memory users: the Safety column is now **Suggestion**, showing the same
  recommendation as the App List. Clicking a row opens that app on the App List.
- Optimize: a labelled **Mode: Optimize | Restore** toggle, **Run plan**, a
  "Recommended" pill on the suggested action, and review rows tinted amber with their
  own pill.
- Snapshots are marked **Beta**. "Preview apply" is now **Preview restore**, the preview
  explains in one line what a restore does and doesn't do, and "Package states" is
  "Disabled apps".

## v2-2.2.0 — 2026-09-16

Five reported bugs reach users for the first time, plus a Playback tab, an
expert shell, and a companion-app overhaul. Three of those fixes were written
without the reporter's hardware in hand — if you filed one of them, please say
whether this build works for you.

### Playback

- **A new Playback tab** reports what the TV says it can do: which video
  decoders it advertises, which display modes and HDR formats it lists, and
  what its audio passthrough settings are set to. It reads configuration, and
  it says so — an entry here is not proof that a codec is registered at
  runtime, hardware-accelerated, or good enough to play a given file.
- **Tweaks gained an Audio Passthrough control** — Auto / Never / Always /
  Manual, with the per-format allow-list when Manual is selected. A format code
  the app doesn't have a name for is kept rather than quietly dropped from the
  device's list, one change is written at a time, and every row is re-read from
  the device afterwards, so what you see is what the TV reports, not what was
  asked for.
- The Health tab now samples CPU load and per-interface network throughput.
  Rates are computed from the device's own clock over the sampling window, so
  a slow round-trip doesn't inflate them. The companion app samples on demand
  rather than polling; reads stay Free and writes need Pro.

### Expert shell

- **A Shell tab for everything the curated screens don't cover**, off until you
  turn it on and acknowledge what it is. Output and runtime are bounded (256 KiB
  per stream, 30 seconds), a non-zero exit and whatever output arrived first are
  both kept, and presets and bookmarks only fill the editor — nothing runs until
  you press Run.
- It refuses the obvious ways to break a TV from a pasted command, but that
  check is an anti-footgun, not a guarantee: a shell expression can get around
  it. This is the one place in the app where the do-not-disable list is not
  enforced, and it says so on screen. The companion app does not have it.

### Snapshots

- **A setting that was never set is now restored as never set.** Snapshots used
  to record "unset" and "empty" the same way, so restoring one could not put a
  setting back to the device's own default. New snapshots record the difference
  and the preview shows what will be reset. Snapshots taken by earlier versions
  behave exactly as they did before — an omission in an old file still means
  "leave it alone", never "delete it".

### Devices and pairing

- **Android 11+ devices are now discoverable.** Scan Network used to sweep your
  subnet on port 5555 and nothing else. Modern wireless debugging listens on a
  random port that changes every time you toggle it, so newer TVs were
  invisible no matter what you did. The scan now also reads the mDNS services
  ADB has discovered, which is where the real port is published (#88).
- A TV that is advertising only its pairing service is now reported as waiting
  to be paired, with its pairing address filled in for you, instead of being
  counted as a failed connection.
- Pairing asks for the separate Connect IP:port from the Wireless debugging
  screen rather than guessing port 5555, the PIN is cleared after each attempt,
  and a successful pairing is no longer reported as a failure when the connect
  step fails (#88).
- Connect IP accepts an mDNS service name and an IPv6 endpoint, so you can
  paste back what the scan showed you.
- **One TV is one row.** ADB connects a paired device it finds over mDNS by
  itself, so scanning could attach the same device a second time by address and
  list it twice. The scan now skips anything ADB already holds, and the list
  collapses any duplicates it still finds — matching on the device's hardware
  id, never on its address.
- Devices that report they are not an Android TV (a phone, say) are labelled as
  such and no longer open the TV tools. A device that hasn't reported anything
  yet is left alone — unreadable means unknown, not "not a TV".
- A device connected over the network is no longer told to look for an
  "Allow USB debugging?" dialog.
- For the record: there is no minimum or maximum Android version anywhere in
  this app, and there never was.

### Launchers

- **Setting a default launcher now registers the new launcher before disabling
  anything.** On Android 8 the commands this app used to discover a launcher's
  Home activity do not exist, so nothing was ever registered — and the first
  thing that actually happened was disabling the stock launcher, which then had
  no one to hand Home to. That is why the switch failed and rolled back (#87).
- A failed switch offers **Copy diagnostic details**: every command that ran and
  what your TV replied. If a launcher switch still fails, that text is what
  makes it fixable.
- Each failure names the stage it failed at, and the rollback says what it
  actually verified rather than claiming more than it knows.

### macOS

- **The app no longer leaves a process holding the volume it was launched
  from.** ADB's background daemon outlives the app and inherited the app's
  working directory, so launching from the DMG left something pinning
  `/Volumes/...` after you closed the window — which is what kept macOS asking
  for removable-volume access every few seconds (#89).
- Locating the `adb` binary now resolves once instead of on every device
  refresh, and the app explains why it is asking for removable-volume access
  when it asks.
- The Sideload tab remembers your APK folder and reads it only when you click
  **Scan saved folder**.

### Backups

- SmartTube backup search covers `Documents/SmartTubeBackup`, where current
  releases actually save (#86). SmartTube Beta is included too.
- A search that could not run — because the TV stopped answering — now says so,
  instead of reporting "No matches, export from the app first" and sending you
  to redo an export that already worked.

### Remote

- **You can paste into the Remote box now** (#91). Use ⌘V / Ctrl+V with the
  typing area focused, or the new Paste button. The whole clipboard goes over
  in one shot rather than a character at a time, and line breaks arrive as
  Enter — which makes a long URL or password bearable.

### Updates

- **See what an update changes before it installs.** Update now opens the
  release notes with Install / Not now, instead of taking your word for it from
  a version number alone. The version in the header opens the full release
  history.
- **And after one lands.** If the app updated itself while you weren't looking
  — or you upgraded through Homebrew — the first launch on the new version
  shows what you just got. Once, not every time, and never on a fresh install.

### Device information

- Diagnostics on the companion app gained an **About this TV** card: Android
  version and API level, manufacturer, model, codename, chipset, build ID,
  hardware ID, and total RAM and storage. The Android version also appears
  beside the TV name on the dashboard.
- The desktop Profile now shows the hardware ID, so both apps report the same
  facts.
- Fixed a long-standing bug in the device profile read: the results were parsed
  by position, and a TV that answered one query with nothing (or with an error)
  shifted every later value by one — so a device could report its model as its
  Android version. Each value is now read independently.

### Health

- **Fixed: Top Memory Users never finished checking.** Every row sat on
  "Checking" forever. Nothing threw and nothing logged — the verdicts were
  computed and then thrown away.
- RAM and storage show a usage bar, not just a number, and network rates line
  up in columns when a device reports several interfaces.
- The memory table says once, above it, that these are process names and the
  app behind each is unconfirmed — instead of repeating it on every row in
  column headings nobody could parse.

### Safety

- **Every verdict now says where it came from.** A bare "Unknown" was doing two
  jobs — "we rated this risky" and "we have never seen this package" — which
  read the same and mean very different things. There are now four verdicts:
  **Protected** (refused on every path), **Caution** (a known consequence,
  stated), **Safe** (in the reviewed catalog and rated safe; labeled **Safe to remove**
  from 2.3.0), and
  **Unknown** (no record). Click a verdict to see the reason and which list it
  came from.
- Apps missing from the audited catalog are labeled **Unknown** with a reason
  instead of Safe. Unknown apps are never pre-selected for disable or uninstall;
  you choose them explicitly and the confirmation says so.
- The App List and the Optimize wizard show the verdict alone, with the full
  reason behind a click. Spelling every reason out inline turned each row into a
  five-line block and cut the list from five apps on screen to three.
- A failed inventory read no longer shows an app as Enabled.
- The last enabled launcher is protected on every disable path, not just the
  launcher screen.

### Mobile companion (beta)

- Saved TVs are recognized by verified hardware identity, never by IP address
  alone; TVs that share an address stay separate.
- Unknown-safety labels, an unknown-app diagnostics log, a system-app filter,
  full installed-app backup scope, and a guided Optional apps review where Keep
  is the default.
- Scan results are ordered deterministically and lead with TVs this phone has
  not used. An address that answers on a different port is reported as such
  rather than as offline.

## v2-2.1.0 — 2026-06-21

Launcher switching is now fast and reliable, with much clearer feedback across
the app.

### Launchers

- **Reliable switch away from the stock launcher.** On builds where an enabled
  stock launcher overrides the normal launcher-switch commands (e.g. Shield /
  Android 11), switching now goes straight to disabling stock — the only thing
  that actually hands HOME over — instead of grinding through several seconds of
  commands that report success but don't take effect. Your other launchers are
  never touched.
- **One click on a disabled launcher.** "Set as default" used to do nothing on a
  disabled launcher; it now reads **"Enable & set default"** and enables it
  first.
- **It opens the new launcher** on the TV the moment the switch succeeds, instead
  of leaving you on the old screen until you press Home.
- **Live, per-step status** while a switch runs, shown right in the launcher's
  row, and the list refreshes itself when done — no manual Refresh.

### App & memory actions

- Force stop / Disable buttons show a spinner and a clear label while working,
  and confirm what happened in plain language (friendly names, not raw package
  ids).
- Disabling an app from the Memory tab removes its row immediately.

### Everywhere

- **Cross-tab consistency** — an action in one tab (e.g. disabling a launcher
  from the Memory tab) now updates the others instead of leaving them stale.
- **Automatic updates now default to off** — opt in from Settings if you want
  them.

---

## v2-2.0.0 — 2026-06-15

The first stable release of the v2 rewrite — Shield Optimizer is a full
Rust/Tauri desktop app for debloating and tuning Android TV devices, no
PowerShell required. Everything from the beta line, now stable:

### Highlights

- **One-click device management** over ADB — auto-discovers devices on USB and
  the local network (including Android 11+ wireless debugging), with guided
  on-TV authorization.
- **Optimize wizard** with safe, reversible recommendations: per-app RAM and
  last-used cues, a "remove if unused" review tier, and a mandatory
  do-not-disable safety gate so you can't brick a device.
- **Snapshots** — capture and restore the full disable/launcher/settings state.
- **App List, Launcher takeover, Install APK, Files, Health report.**
- **Instant Remote control** — a low-latency scrcpy channel (key presses in
  milliseconds), full-UTF-8 typing, hold-to-repeat D-pad, Recents and Settings
  buttons, with a compatible-mode fallback.
- **Tweaks** — HDMI-CEC, display scaling, frame-rate matching, background
  process limit, the Nvidia system-hooks and Assistant-mic toggles, and
  **Private DNS (DNS-over-TLS)** with a dead-host safety revert.
- **In-app auto-update** — signed updates with an auto-update toggle and an
  "Update now" button.
- Cross-platform: macOS (universal .dmg + Homebrew tap), Windows (.msi/.exe),
  Linux (.deb/.AppImage/.rpm).

## v2-2.0.0-beta.15 — 2026-06-15

### Added

- **Instant Remote control.** The Remote tab now drives the TV over a persistent
  scrcpy control channel instead of a fresh ADB call per press — key presses go
  from ~0.7s to near-instant, typing supports full UTF-8, and holding a D-pad
  direction repeats. A live **● instant / ○ compatible** cue shows which transport
  is active, with a **Force compatible mode** toggle as a fallback.
- **Recents and Settings buttons** on the Remote. Settings opens via an intent
  (the Shield's gear/hamburger button), so it works where a raw keycode doesn't.
- **Private DNS (DNS-over-TLS)** in Tweaks — Off / Automatic / Custom hostname,
  with a safety net that reverts a dead custom host back to automatic so the
  device never loses DNS.

### Fixed

- **Wireless-debugging devices** (Android 11+) are now labeled **Network**, not USB.
- **Google Pixel phones are no longer mislabeled as Google TV** — device type is
  detected from the actual TV build characteristic, not brand alone.

## v2-2.0.0-beta.14 — 2026-06-14

### Added

- **Auto-updater** — the app now checks for updates on launch using Tauri's
  signed updater. An "Auto-update" checkbox in the header controls whether
  updates download automatically; an "Update now" button appears when one is
  available. Builds are signed with an Ed25519 key.
- **Network scan after ADB install** — installing platform-tools now
  automatically scans the local network for devices, matching boot behavior.
- **Dev tooling** — `Makefile` (`make dev`, `make brew`, `make setup`) and
  `.nvmrc` for consistent Node versions.
- **`appops` commands** — new `set_app_op` / `get_app_op` Tauri commands for
  future use (AppOps-level permission control).

### Fixed

- **Tweaks: Nvidia System Hooks description** — corrected from "disables
  Netflix button" to its actual function (Xbox controller Guide → Home
  remapping). The Shield remote's Netflix button is firmware-level and cannot
  be disabled via ADB.

## v2-2.0.0-beta.13

### Fixed

- **Linux: AppImage blank window / EGL crash on modern Wayland systems**
  (CachyOS, Arch, and other rolling distros — "Could not create default EGL
  display: EGL_BAD_PARAMETER"). The AppImage bundled its own copies of
  `libwayland`, which clash with current Mesa graphics drivers; they are now
  removed so the system's own libraries are used, matching current AppImage
  tooling defaults. The crash was reproduced and the fix verified in CI
  against an Arch userspace. No more `LD_PRELOAD` workaround. (#60)

## v2-2.0.0-beta.12

The audit release: a full codebase review, every finding fixed, plus a big
Optimize-wizard usability pass.

### Fixed

- **Runaway memory / CPU in long sessions.** Opening the Snapshot tab with no
  saved snapshots (or the Install APK tab with an empty remembered folder)
  silently re-fetched in a tight loop forever. This is the likely cause of
  multi-GB memory reports.
- **Large file transfers no longer time out.** APK backups, app cloning, and
  file-manager uploads/downloads previously died at exactly 30 seconds —
  guaranteed failure for big apps and media files. Transfers now get a
  15-minute ceiling.
- **"Connect IP" honesty.** `adb connect` reports success even when it fails;
  the app now reads the actual result, and an unauthorized connection tells
  you to approve this computer on the TV.
- **Snapshot apply / panic recovery** now refresh the App List, Optimize, and
  Launcher views immediately instead of showing stale states.
- **Linux: blank window on some Wayland setups** (EGL_BAD_PARAMETER crash) —
  fixed by disabling WebKit's DMABUF renderer at startup; no more LD_PRELOAD
  workaround.
- Action-result messages (e.g. after an APK backup) are now dismissible
  instead of sticking around for the whole session.

### Optimize wizard

- **Review apps are spotlighted, not buried.** Streaming apps that need your
  judgment keep full opacity with an orange accent bar, the summary calls out
  how many — and which ones show **no recent use** ("3 show no recent use:
  Apple TV, …") — and each row's control now carries the rule itself:
  *Keep (if you use it)* / *Uninstall*, with an "Uninstall / disable if
  unused" hint.
- **Same look as the App List.** One shared row component drives both tabs:
  state badge, labeled RAM, "last used" cue, and REVIEW pill all match, and
  the wizard gains the same default-on **Hide not installed** filter.
- Usage cues now read "last used 5d ago" instead of a bare "5d ago".

### Changed

- **Overview's "Send text to TV" box is gone** — the Remote tab's live typing
  replaced it.
- The footer now links to [Ko-fi](https://ko-fi.com/bryanroscoe) if you want
  to support development.
- **App catalog accuracy pass**: Discovery+ is correctly reinstallable;
  YouTube Kids (TV), Showtime, and Epix Now are marked defunct (services
  discontinued); the STARZPLAY entry is renamed LIONSGATE+.

### Hardening & internals

- Device-shell input validation closed its last gaps (snapshot package names,
  settings keys/values are now validated or quoted everywhere).
- The launcher-takeover logic — the most safety-critical code path — gained
  its first full test suite (149 tests total), including the revert path.
- The 3,900-line device page was decomposed into per-tab components; CI now
  runs the full lint/test surface; docs were brought back in line with
  reality.

## v2-2.0.0-beta.11

A big App List / Optimize update centered on smarter, safer recommendations.

### Added

- **"Remove if unused" review tier.** Preinstalled streaming apps (Netflix,
  Disney+, Showtime, …) are surfaced as candidates to remove *if you don't use
  them* — never auto-selected — with a **last-used cue** ("used 3d ago", "no
  recent use") from usage stats so you can decide.
- **Per-app RAM badges.** The App List now shows live RAM (e.g. `RAM 243 MB`) on
  apps that are running right now — the cue for which unused app is quietly
  eating memory.
- **Friendly names + search for sideloads.** "Everything else" recognizes
  popular sideloads (Artemis/Moonlight, Overseerr, SmartTube, Jellyfin, …) by
  name, and search matches the name you actually see, not just the package id.
- **Files: optional system paths (power user).** A toggle lets you browse the
  whole filesystem beyond `/sdcard`; deletes outside `/sdcard` are
  double-confirmed and critical mounts are refused.
- **Tweaks: Background Process Limit.** Cap background apps to free RAM (with a
  clear note that Android resets it on reboot).

### Changed

- **Uninstall safety.** The wizard never recommends uninstalling an app you
  can't easily get back — non–Play-Store, non-defunct apps are disabled instead.
- **Recommendations reflect real benefit.** Dropped no-op suggestions (idle
  language keyboards), and RAM figures now only show for running, reclaimable
  apps.
- **App List defaults to installed apps** ("Hide not installed" on).
- The App List and Optimize tabs now stay in sync after an action.

### Fixed

- App List / Optimize tables no longer blank out, long system package names no
  longer overflow, and the Optimize plan loads faster (no redundant device
  re-detection).

## v2-2.0.0-beta.10

The version now reads as **2.0.0** so the app no longer looks like a v0 build —
it's been a v2 beta all along.

### Fixed

- **App List and Optimize tabs rendered blank.** Two streaming apps (Pluto TV,
  Tubi) were duplicated in the catalog; the table render aborted on the repeated
  key, so the counts loaded but the rows never appeared. Removed the duplicates
  and hardened the loader so a stray repeat can never blank the UI again.
- **Optimize was slow to load the plan.** It re-profiled every connected device
  first (and stalled on unauthorized ones). It now uses the type the page
  already detected and goes straight to the device query.
- **"Update available" link** now opens the full releases list instead of
  redirecting to the latest v1 (PowerShell) release.

## v2-0.1.0-beta.9

### Added

- **Files tab.** Browse the device's `/sdcard` storage with breadcrumbs and an
  Up button; **Download** files to your computer, **Upload here** from your
  computer, **Delete**, and **Copy to…** another connected device. Plus an
  **App file backups** finder that locates app exports (Projectivy `.plbackup`,
  SmartTube backups) and saves them locally.
- **Remote tab.** Live typing — keystrokes (with Backspace and Enter) go to the
  focused field on the TV — plus a D-pad, media, volume, and **Power / Wake**
  buttons.
- **App List shows every installed app.** A new "Everything else" section lists
  non-catalog packages (sideloaded apps like SmartTube get the same Backup /
  Copy-to tools), with a third-party vs. system toggle, a **search box**, and a
  **Hide not installed** filter.
- **More first-class apps.** 23 popular Android TV apps added to the catalog
  with friendly names and audited Play Store links: SmartTube, TizenTube,
  Kodi, VLC, Jellyfin, Moonlight, Steam Link, Plex-adjacent utilities,
  Downloader, RetroArch, Tubi, Pluto TV, MX Player, Tailscale, WireGuard,
  X-plore, Solid Explorer, TV Bro, and more.
- **Popular sideloads** section on the Install APK tab — official download
  links for apps that aren't on the Play Store (SmartTube, TizenTube, F-Droid,
  Aurora Store).
- **Install APK clarity.** Each discovered APK shows whether it's already
  installed (read from the APK's manifest), and the install result now renders
  as a concise ✓/✕ line under the row instead of a raw adb dump.
- **Update check.** The header shows the installed version and an
  "Update available →" badge when a newer GitHub release exists.
- **Name your snapshots.** Snapshots take an optional name; the per-device
  Snapshot tab now matches the global Snapshots page styling.

### Fixed

- **File browser showed nothing.** `/sdcard` is a symlink, so the directory
  listing came back with one bogus row and nothing was navigable. Fixed.
- **Launcher: enabling one no longer steals the default.** Android clears its
  preferred-HOME record when a launcher's state changes; re-enabling a launcher
  (especially stock) could hijack HOME. Enable now re-promotes your previous
  default and explains it.
- **Launcher: "Set as default" works on stubborn builds.** On TV builds where
  the role API silently no-ops and `set-home-activity` reports success without
  effect, the only working method is to disable the stock launcher — now done
  only with an explicit confirm, never silently, and reversible.
- **Snapshot apply no longer over-reports settings.** Settings already at the
  snapshot's value are skipped instead of re-written; the preview shows how many
  are no-ops.
- **Temperature reads on more devices.** Falls back to `hardware_properties`
  when `thermalservice` reports nothing (older Shield firmware).
- **Disabling voice components now warns** that in-app mic search (SmartTube,
  etc.) will stop working — Speech Services and the Assistant recognizer are
  flagged with a caution.
- **Install APK:** clicking Install on one APK in a folder list no longer shows
  every row as installing.

---

## v2-0.1.0-beta.8

### Added

- **TV screenshots.** A Screenshot button on the device header captures the
  TV screen, saves a PNG on your computer, and shows an inline preview with
  Open folder. (Protected/DRM content can't be captured — the error says so.)
- **APK backup.** Every App List row has a Backup button that saves the
  app's APK(s) to a folder you choose, named `<package>-<version>.apk`.
  Split APKs are pulled as a set and flagged.
- **Copy an app to another device.** "Copy to…" on App List rows installs
  the app onto a second connected device in one click. App data does not
  transfer, and DRM/licensed apps may refuse — the confirm spells it out.
- **Rename device.** A Rename button next to the device title writes the
  same setting the TV's own Settings → About → Device name does, so Cast /
  Google Home pick it up too.
- **Send text to TV** (Overview tab): type Wi-Fi passwords and searches
  from a real keyboard into whatever field has focus on the TV.
- **Force stop** on the Health tab's memory rows — frees an app's RAM now;
  it restarts on next launch.
- **Clear caches** (Health tab): one click trims every app's cache.
- **The stock launcher is back in the Launchers list.** It shows with a
  STOCK badge and a "Set as default" button — so switching back from a
  custom launcher is one click, even if stock was disabled.
- **All HOME-capable apps appear in the Launchers list** (HOME APP badge)
  with the same Enable / Set as default / Disable actions. The separate
  "Disable stock launchers" wizard is gone — it could neither show nor
  restore disabled launchers reliably. Disabling now asks for confirmation
  and refuses to disable the last enabled launcher on the device.

### Fixed

- **Network scan no longer hides devices that need authorization.** A TV
  that hasn't approved this computer shows up in the device list as
  UNAUTHORIZED with instructions, and the scan summary says how many are
  waiting for the "Allow USB debugging?" prompt — instead of "connected 0"
  over an empty page.
- **No more "Failed: Success" when setting a default launcher.**
  `set-home-activity` acknowledges with a bare "Success" on many builds; that
  ack was being recorded as the failure reason whenever the active-launcher
  check didn't confirm the switch in time. The launcher set now verifies with
  retries/backoff, treats the ack as acceptance, and when the device accepted
  the change but hasn't applied it yet, says exactly that ("press Home on the
  TV, then Refresh") instead of a contradictory error. (Beta feedback.)

---

## v2-0.1.0-beta.7

### Changed

- **Per-row action dropdown in the Optimize / Restore wizard.** The old
  Apply/Skip checkbox is now a dropdown so you can choose what happens to each
  app: **Disable / Uninstall / Skip** (Enable / Skip in Restore mode). It
  defaults to the catalog's recommended action — so you can downgrade an
  Uninstall to a safer Disable, or skip individual rows, without giving up the
  recommendation. The do-not-disable safety list still gates every action.

### Changed

- **Snapshot apply now shows a clear preview table** instead of a text dump.
  Applying a snapshot (from the global Snapshots page) opens a panel listing
  each package and what will happen — Disable / Set as launcher / Set setting,
  with already-disabled and not-installed rows clearly de-emphasized — mirroring
  the Optimize wizard. Apply happens from the reviewed panel.
- In the Optimize wizard, terminal rows (not installed / already in target
  state) now read as a neutral pill, visually distinct from a user-chosen
  "Skip".

### Fixed

- **"Play Store" buttons only show for apps that are actually on the Play
  Store.** Every catalog package was audited against Google Play; the button
  now appears only for the 33 packages with a real listing. System components
  and defunct apps (Print Spooler, Google Feedback, Funimation, Stadia, Quibi,
  Nvidia system packages, region/Fire-TV-only ids, …) no longer show a button
  that leads to a 404.
- **Optimize wizard defaults are no longer dangerously aggressive.** The wizard
  pre-selected an action for *every* installed app, so streaming apps (Netflix,
  Prime Video, Hulu, …) and anything not on the curated default list defaulted
  to Disable/Uninstall. It now respects each app's default the way v1 does:
  only default-optimize entries are pre-selected for action; everything else
  defaults to **Skip** (you can still pick Disable/Uninstall per row from the
  dropdown). Restore mode mirrors this with default_restore.
- **App descriptions are back in the App List.** Each app shows its inline help
  text ("Print service — irrelevant on a TV", etc.) under the name again,
  instead of only as a hover tooltip.
- **System keyboards added to the do-not-disable list.** Gboard, the Leanback
  keyboard, and the AOSP IME can no longer be disabled (from the memory table,
  a snapshot, or anywhere) — disabling the active keyboard removes all
  on-screen text input.
- **Accurate success reporting for device actions.** Apply-snapshot,
  disable/restore-stock-launchers, and Emergency Recovery judged success by
  scanning only stdout — but `adb shell` exits 0 even when the on-device
  command fails, and `pm` / `settings` write failures to stderr on many builds.
  They now inspect both streams, so a package or setting that didn't actually
  change is reported as failed instead of silently "done."
- **Apply-snapshot no longer claims settings were written when they weren't.**
  Settings are now applied one at a time and each is checked, so the summary
  reflects what actually took (previously every key was reported written as
  long as the shell ran).
- **Hardened package-name and snapshot-value handling.** Package names from
  manual-entry paths are validated before they reach the shell, and snapshot
  setting values are rejected if they contain shell metacharacters (matching
  the existing Tweaks guard).
- Minor: the launcher-set error message no longer gets overwritten by benign
  empty output, and per-device state is fully reset if the device view ever
  switches devices without unmounting.

---

## v2-0.1.0-beta.6

### Fixed

- **Display Scaling now works.** Clicking Shield 4K / 1080p failed silently with
  "unknown variant `uhd_4k`" — the frontend and backend disagreed on the preset
  names. Fixed the mismatch so the presets apply.
- **Correct Shield 4K scaling values** (#24). The 4K preset is now
  **3839×2160 @ density 640** (was 3840×2160 @ 540). Shield TV rejects a 3840
  width, and density 540 broke some app menus (Disney+, HBO). Applied to both
  the v2 app and the v1 PowerShell script.
- **"Open folder" on the Snapshots page works.** It used an `open_path` call the
  app wasn't permitted to make; it now reveals the snapshot folder in the system
  file manager (and the folder is created up front so it works before your first
  snapshot).

### Added

- **Light-theme gallery** in the README alongside the dark one, and the
  screenshot pipeline now captures both themes.

---

## v2-0.1.0-beta.5

### Fixed

- **Light mode is now readable, and you can pick a theme.** On Linux/macOS in
  light appearance, the cards and text kept dark-mode colors against a light
  page, making text nearly invisible (#26). The whole UI is now theme-aware via
  CSS variables, with a proper light palette. A **Light / Dark / Auto** toggle
  in the header lets you override the system appearance (Auto follows the OS).
  Dark mode is unchanged.

---

## v2-0.1.0-beta.4

### Fixed

- **Restart ADB now reconnects network devices.** `adb kill-server` drops every
  TCP connection, and network devices (`ip:port`) don't re-attach on their own
  the way USB devices do — so after a restart the device list came back empty
  even though the daemon restarted fine. Restart ADB now remembers the
  connected network devices and reconnects them automatically, and reports
  which ones came back (or which to reconnect manually via Scan Network /
  Connect IP). (Reddit report.)
- **Windows: installers now upgrade in place.** Previously the `.msi` made you
  uninstall the old version first. The MSI version encoded the release counter
  in the 4th version field — which Windows Installer ignores for upgrade
  detection — so every build looked like the same version. The build/3rd field
  now carries a strictly-increasing, semver-ordered value, so new releases
  install on top of the old one. (First applies upgrading **from** this build
  forward.)
- **Network scan now connects the devices it finds.** The scan could report
  "found N devices, connected 0" — the port sweep detected them, but the
  follow-up `adb connect` raced a cold adb daemon and failed (which is why a
  manual Restart ADB then made them connect). The scan now starts the adb
  server first and retries each connect once, so found devices connect on the
  first pass. (Reddit report.)

---

## v2-0.1.0-beta.3

### Fixed

- **Windows: no more console-window "waterfall."** Every adb call (and the
  network-scan gateway lookup) now spawns with `CREATE_NO_WINDOW`, so the app
  no longer flashes a `cmd` window for each command. Previously, pressing
  anything that ran multiple adb commands popped a cascade of console windows
  open and closed. macOS/Linux were never affected. (Thanks to the Reddit
  report.)

---

## v2-0.1.0-beta.2

Plumbing-only release to exercise the new Homebrew tap auto-bump path —
no application changes since `v2-0.1.0-beta.1`. The release workflow now
ends with a `bump-tap` job that recomputes the universal DMG's SHA256
and pushes a `version` + `sha256` bump to
[`bryanroscoe/homebrew-shield-optimizer`](https://github.com/bryanroscoe/homebrew-shield-optimizer),
so `brew upgrade --cask shield-optimizer` tracks releases automatically.

macOS users can now install with:

```sh
brew tap bryanroscoe/shield-optimizer
brew install --cask shield-optimizer
```

The cask strips the quarantine bit in a postflight, so the app opens
with a normal double-click — no Gatekeeper prompt despite the unsigned
build.

---

## v2-0.1.0-beta.1

Re-cut of the first public beta to fix a Windows MSI bundling failure.

The original `v2-0.1.0-beta` build failed on the Windows runner with
`optional pre-release identifier in app version must be numeric-only and
cannot be greater than 65535 for msi target` — WiX requires a numeric
pre-release identifier. Fixed by setting `bundle.windows.wix.version` to
`0.1.0.1` (MSI-only override) while keeping `0.1.0-beta.1` as the human
version everywhere else. Linux and macOS builds were unaffected.

No other changes since `v2-0.1.0-beta` — feature set identical.

---

## v2-0.1.0-beta

First public beta of the Tauri rewrite. Feature parity with v1's PowerShell
script across every section of `docs/FEATURES.md` (see HANDOFF §2A for the
row-by-row match-up). Installable on macOS, Windows, and Linux — no
PowerShell, no terminal, no scripting required.

### What's new vs. v1

- **Native desktop app** built on Tauri 2 + Rust + Svelte 5. Same engine
  driving the same `adb` commands, but a GUI you click instead of a TUI
  you type into.
- **Optimize / Restore wizard** as a real interactive tab — review every
  app's recommended action with its current state and RAM usage, untick
  anything you want to keep, then Run with live per-row progress.
- **Cross-device snapshot apply** with a global Snapshots page. Save a
  device's state, then apply that snapshot to a different device from
  the same UI.
- **Real safety guardrails**: a curated do-not-disable list (system UI,
  shell, package installer, GMS, etc.) prevents brick-tier disables from
  every code path that could issue one — including the apply-snapshot
  flow, the stock-launcher wizard, and the memory-table Disable button.
- **APK auto-discovery** — point at a folder once and every `.apk`
  inside shows up with a one-click Install.
- **Live Health Report** with parsed display mode, HDR support, audio
  device, RAM, storage, and the top 20 memory consumers with risk tags.
- **Per-launcher actions**: install via Play Store, enable, disable, set
  as default. Multi-strategy promotion (role API → set-home-activity →
  HOME intent kick) handles Shield's customized Android 11 quirks.
- **Auto-installs ADB** on first launch if `adb` isn't on PATH — no
  manual platform-tools download required.
- **Network scan on boot**, PIN pairing for Android 11+, Restart ADB,
  Report All, Emergency Recovery (re-enable every disabled package), all
  ported from v1.

### Known limitations in this beta

- Unsigned binaries — first launch shows the Gatekeeper / SmartScreen
  warning. See dismissal steps below.
- No auto-updater yet. Future releases will need a manual download.
- Flatpak not built; use the `.AppImage` on Linux.

### What v1 users should know

The PowerShell script (`Shield-Optimizer.ps1`) still works and still gets
maintained on the `v0.x.x` tag track. v2 doesn't replace it — it sits
beside it. If you'd rather stay on the TUI, nothing changes for you.

---

<!-- Add new sections above this line. Older releases go below. -->
