# Physical device test script

Run this on real hardware before tagging a v2 release. `npm run e2e` (see
[`v2/e2e/README.md`](../v2/e2e/README.md)) covers the same flows against simulated devices; this
script covers what simulation and CI cannot: vendor firmware behavior, macOS permission (TCC)
prompts, installer upgrades, and the Android runtime lifecycle of the mobile app.

`npm run testadb -- run <tv>` checks the read-only screens on an enrolled TV first (same README,
"Live runs and cassettes"); it does not replace any step below.

Step IDs are stable so other docs can cite them: **D1–D12** desktop basics, **A1–A10** upgrade,
launcher and device-type checks, **R1–R9** upgrades across the 2.5.0 rename, **N1–N18** the
built-in (native Rust) ADB engine, **S1–S10** desktop features new in 2.6.0, **M1–M8** the
mobile app.

Abort rule for every section: if a step leaves the TV without a launcher or with an unexpected
disabled app, use Restore / Emergency Recovery (desktop) or More → Emergency recovery (mobile),
stop, and record the step.

## Preconditions

- An Nvidia Shield TV (or another supported TV) and the computer on the same LAN.
- On the TV: Settings → Device Preferences → Developer options → Network debugging on.
- Note the current default launcher, and pick one app you are willing to disable and re-enable
  (a game, for example).
- Desktop: a build of the commit you intend to tag (`cd v2 && npm run tauri dev`, or
  `npm run tauri build`). For the upgrade checks (A1, A2) use the staging build below.
- Mobile: the debug APK sideloaded on an Android phone on the same LAN (the app runs on the phone
  and drives the TV; it is not installed on the TV). See `v2/mobile/HANDOFF.md` for the build.

## Desktop (D1–D12, about 40 minutes)

| Step | Action | Expected |
|------|--------|----------|
| D1 | Launch the app from the DMG with a USB drive mounted, do not click anything | Devices page loads; the boot-time scan may run; no macOS removable-volume permission prompt appears, and none recurs after quitting |
| D2 | Click Scan LAN | The Shield appears in the list (its details say network); a single scan message |
| D3 | On the TV enable Wireless debugging → Pair device with pairing code; in the app click Pair PIN, enter that IP:port and PIN | "Paired. Close the pairing dialog on your phone/TV." and the PIN field clears; the app does not report a device on port 5555. After you close the TV's pairing dialog, "Waiting for the device's connection port…" counts up to 45 s and the TV connects by itself on its separate connect port. If the app asks for the port instead, Connect IP is pre-filled with the paired host plus a trailing colon and takes focus (D4) |
| D4 | Only if D3 asked for the port: enter the port from the main Wireless debugging screen in Connect IP | The TV connects and its row opens |
| D5 | Open the device → Apps. Find an app that is not in the catalog (a sideloaded APK) and a known bloat entry | The sideloaded app shows Unknown with a reason; catalog bloat shows Caution; nothing Unknown is pre-ticked in Optimize |
| D6 | Optimize tab: the apps we recommend removing that are still enabled start selected (Disable); everything else starts on Keep. Click Keep all, then choose Disable on one harmless Caution app, click Run plan, read the confirmation. Then switch Mode to Restore and re-enable it | The in-app confirmation lists that app once, under its safety tier; Unknown apps are absent unless you chose them; the run completes and the row reads Done. Restore lists the disabled app and re-enables it |
| D7 | Launchers: switch the default launcher to another installed launcher, then switch back | Each attempt reports its stage; on any failure the previous launcher is restored and the report says so; Home on the TV matches the app's report |
| D8 | Sideload: pick a folder with APKs, quit and relaunch the app | The folder is remembered; nothing scans until Scan folder is clicked; on macOS no repeated volume prompt |
| D9 | Files → App file backups for SmartTube (if installed) after SmartTube's Settings → Backup/Restore → Local backup | The `.zip` under `Documents/SmartTubeBackup` is found |
| D10 | macOS 15+ only, bundled app opened from Finder or `open` (not `tauri dev`, which macOS credits to Terminal). Start with no Local Network decision for ATV Optimizer: a fresh install in a new macOS user account, or on macOS 27.2+ remove ATV Optimizer from System Settings → Privacy & Security → Local Network with the − button. (1) Launch. (2) Choose Don't Allow. (3) Click Open Privacy & Security, then Local Network; turn ATV Optimizer on and return to the app | (1) The Local Network alert appears at launch, before any scan, naming ATV Optimizer and showing its usage string ("…connects to your TV over your local network using ADB…"). (2) Devices shows "macOS is blocking ATV Optimizer from your local network." with Open Privacy & Security, and its ? help explains turning it off and on again (every entry, if listed more than once), ending "Then try again." (Built-in) or "Then Restart ADB." (Google platform-tools). (3) The button opens System Settings at Privacy & Security (macOS 26.6 has no deeper link to Local Network; on a version that has one it lands there); within a few seconds of returning, the notice clears and Scan LAN finds the TV. Record the macOS version |
| D11 | macOS 15+, after D10 with Local Network granted: quit it, install the next build (a newer staging or release DMG) over it and launch it | No new Local Network alert; no blocked notice on Devices; Scan LAN still finds the TV |
| D12 | The Google platform-tools path (for Built-in, N16 covers this). 2.5.1 has no engine setting, so a build upgraded from it starts on Built-in: right after the upgrade, while 2.5.1's adb server is still running, switch Settings › ADB › ADB engine to Google platform-tools. macOS 15+: with the previous version running and connected to a TV over the network, install the new build over it (DMG or Homebrew) and launch it, without restarting ADB by hand. Depends on the adb auto-repair in #286 (restart a cut-off adb server once and retry) | The TVs are found and connect with no manual steps; no blocked notice. Without the auto-repair, expect "No route to host" on every TV while the app itself is allowed: the connect error then suggests Restart ADB (not Local Network settings), and Restart ADB fixes it |

## Upgrade, launcher and device-type checks (A1–A10)

| Step | Action | Expected |
|------|--------|----------|
| A1 | Windows: install the previous release's MSI, then run a **staging** MSI of the candidate over it (see "Staging build") | The installer treats it as an upgrade (no "uninstall the existing version first"); the app relaunches with the same data dir, saved devices and snapshots intact |
| A2 | macOS: with the previous release's app installed from its DMG, install a staging build of the candidate | Launching it shows the same saved devices and snapshots. For the 2.5.0 rename, run R5–R8 instead |
| A3 | Launcher tab → Advanced → Set another app as Home… with an installed custom launcher (e.g. Projectivy) | The picker lists installed apps; choosing one asks Android to make it Home and reports honestly. On a Shield or Google TV the stock launcher usually keeps Home: expect `ok = false` with a message that stock is in the way. Stock is never disabled by this step |
| A3b | Same, picking an app that declares no Home screen (e.g. YouTube) | Refused honestly ("doesn't declare a Home screen"); nothing is disabled; Disable stock launcher stays unavailable |
| A4 | **Precondition: A3 reported stock is in the way.** Launcher tab → Advanced → Disable stock launcher, taking the offered snapshot first | The confirmation names the risk. The backend disables stock, verifies the target now holds Home, and reports success; pressing Home on the remote opens the target. The TV has a Home screen throughout |
| A4b | Repeat A4 with a target that cannot actually take Home, keeping ADB connected throughout (the rollback is itself an ADB command, so a disconnected TV cannot be restored until it reconnects) | The takeover reports failure and **re-enables the stock launcher**; pressing Home opens stock. Picking TV Settings as the target is refused outright. If a real disconnect ever leaves stock disabled, reconnect and use Emergency Recovery on the Overview tab |
| A5 | A readable device whose TV evidence is **unknown** (reports neither `tv` nor a phone/tablet class, e.g. the Xiaomi TV Box S from #120) | The row carries an amber **UNCONFIRMED TV** tag and opens directly, with no Open anyway prompt. Unknown is never treated as "not a TV" |
| A6 | A device that **positively reports** it is not a TV (a phone or tablet on the same adb) | The row shows **NOT AN ANDROID TV** and is not a link; Open anyway is offered behind a short confirm. Confirming opens the tools; after reconnecting later, the row opens directly with a muted NOT A TV tag (remembered by hardware id, never by address) |
| A6b | An **unauthorized** device (accept the prompt later) | Neither tag appears; the row says Not allowed yet and Request approval opens the pop-up that explains the prompt. Nothing is claimed about device type |
| A7 | Wireless debugging → Pair device with pairing code; in the app use Pair PIN | As D3: after the pairing dialog closes the TV connects by itself, or the app asks for the separate port from the Wireless debugging screen and entering it connects |
| A8 | Tweaks → Screensaver | Reads the device's current `secure.screensaver_components`; offers AOSP Basic Daydream; Restore puts back whatever was configured when the tab loaded, without needing to know a vendor screensaver's component name |
| A9 | Snapshots: take a snapshot without changing the launcher, then open Preview restore | Preview proposes no launcher change (the Now column reads the TV's actual current Home); restoring does not touch the launcher |
| A10 | Header → Report a bug | Open GitHub issue opens the GitHub bug-report issue form; the diagnostics field is pre-filled when the bundle fits in the link, otherwise the dialog says to paste it; nothing is sent automatically. Send to developer stays disabled until a description is typed, then reports "Sent as report #N" with the support ID (`v2/telemetry-worker/scripts/support-lookup.sh --bugs` lists it, or the admin `GET /v1/admin/uploads?kind=bug`; its note has no TV name, address or serial typed into it) |

## Upgrades across the 2.5.0 rename (R1–R9)

2.5.0 changes the identifier to `com.atvoptimizer.app`, the data folder to `ATVOptimizer` and the
binary to `atv-optimizer`. Every earlier 2.x used the old names, so each check starts from a
machine that has used a published release. Before upgrading, on that machine:

- **The new folders must not exist yet**, or the check proves nothing: macOS
  `~/Library/Application Support/ATVOptimizer` and `~/Library/WebKit/com.atvoptimizer.app`;
  Windows `%LOCALAPPDATA%\ATVOptimizer` and `%LOCALAPPDATA%\com.atvoptimizer.app`; Linux
  `~/.local/share/ATVOptimizer` and `~/.local/share/com.atvoptimizer.app`. If an earlier test or
  build left them, quit every copy of the app and **rename** them (for example to
  `ATVOptimizer.before-R1`; `mv` on macOS/Linux, `ren` on Windows). Don't delete them, and rename
  them back when you are done.
- Change three settings you can recognize (theme, auto-update, Stop ADB when quitting), save a
  snapshot, and note the support ID in Settings › Privacy & diagnostics (with reports on).
- Record the old data: macOS `~/Library/Application Support/ShieldOptimizer` and
  `~/Library/WebKit/com.shieldoptimizer.app`; Windows `%LOCALAPPDATA%\ShieldOptimizer` and
  `%LOCALAPPDATA%\com.shieldoptimizer.app`. A file list with sizes and modification times is
  enough (`find … -type f -exec ls -l {} +`, or `dir /s`).

Every R step then expects: the three settings, the snapshot and the support ID are as they were;
`ATVOptimizer` and the new profile folder exist, each with a `.atvoptimizer-migrated` file, and
`ATVOptimizer` also has `.webview-profile-migrated`; the recorded old folders are unchanged (the
app never writes to them again); Devices finds the TV with the adb the old release downloaded,
with no prompt to install platform-tools. The app log (`ATVOptimizer/logs/`) has one
`rename migration copied` line per folder and no `rename migration failed` line.

A staging build can't be offered by the in-app updater (it only offers published releases). Steps
that say "in-app" are simulated before the tag as described, and repeated for real right after the
release on a published 2.4.1 copy. **Stop-ship:** if the real in-app update loses settings,
snapshots or the support ID, or leaves an app that doesn't open, pull the release (restore the
previous `v2/updater/latest.json`) and cut a patch.

| Step | Action | Expected |
|------|--------|----------|
| R1 | Windows, NSIS side by side: install **2.2.0** `_x64-setup.exe`, run it once, update it in-app to 2.4.1 (or install 2.4.1 `-setup.exe` over it) so "Shield Optimizer" and "ATV Optimizer" are both in Add/Remove Programs, then install the 2.5.0 staging `-setup.exe` | Afterwards Add/Remove Programs lists only ATV Optimizer 2.5.0. `%LOCALAPPDATA%\Shield Optimizer` is gone (or holds only files the old installer did not put there), and the Start menu and desktop "Shield Optimizer" shortcuts are gone. "ATV Optimizer" Start menu and desktop shortcuts exist and open `atv-optimizer.exe`. `%LOCALAPPDATA%\com.shieldoptimizer.app` and `%LOCALAPPDATA%\ShieldOptimizer` are still there |
| R1a | Windows, update from a running 2.2.0: set up R1's side-by-side state, delete the "ATV Optimizer" Start menu and desktop shortcuts (a user who only ever used the old ones), launch **Shield Optimizer** from its shortcut, then run the staging `-setup.exe /P /UPDATE` from a terminal, which is what the in-app updater runs. After the tag, repeat for real: update in-app from the running 2.2.0 | The old program is closed without a prompt; only ATV Optimizer 2.5.0 remains. The Start menu has an "ATV Optimizer" shortcut (and the desktop one, if a desktop "Shield Optimizer" shortcut existed) that opens `atv-optimizer.exe`; no "Shield Optimizer" shortcut is left. A taskbar pin of the old Shield Optimizer survives and opens `atv-optimizer.exe`, starting in the install folder |
| R1b | Repeat R1 with the old Shield Optimizer **running** during an interactive install. Once click OK on "An earlier version … is running", once click Cancel | OK: it closes and is removed as in R1. Cancel: the installer stops without installing anything; the old install and any 2.4.1 install are unchanged. Silent and passive installs (`/S`, `/P`, in-app updates) never ask and always close it |
| R2 | Windows, NSIS: with only 2.4.1 `-setup.exe` installed and ATV Optimizer **pinned to the taskbar**, run the 2.5.0 `-setup.exe` (and, after the tag, update in-app) | One ATV Optimizer entry, version 2.5.0, in the same folder as before; Start menu and desktop shortcuts and the taskbar pin open the new `atv-optimizer.exe` with "Start in" set to the install folder, and the running app groups under that pin; `shield-optimizer-v2.exe` is gone from the install folder |
| R3 | Windows, MSI: with 2.4.1 `.msi` installed and pinned to the taskbar, install the 2.5.0 `.msi` | Treated as an upgrade (one entry, 2.5.0); Start menu and desktop shortcuts open `atv-optimizer.exe`. **Known and expected:** the taskbar pin still points at the deleted `C:\Program Files\ATV Optimizer\shield-optimizer-v2.exe` and doesn't open the app (the MSI has no hook; the CI upgrade harness shows the same). Unpinning and pinning ATV Optimizer again fixes it, as the CHANGELOG tells MSI users |
| R4 | Windows: after R1–R3, uninstall ATV Optimizer without ticking "Delete the application data" | `%LOCALAPPDATA%\com.atvoptimizer.app` and `ATVOptimizer` remain; the old folders remain |
| R4b | Windows: reinstall 2.5.0, then uninstall it **ticking** "Delete the application data", reinstall and launch | `%LOCALAPPDATA%\com.atvoptimizer.app` was deleted and comes back empty: the app starts with default settings (theme, auto-update, Stop ADB), not the 2.4.1 ones, and, with debug logging on, the log says the profile was already migrated |
| R5 | macOS, old bundle, simulated: put a 2.4.1 `Shield Optimizer.app` in a scratch folder (copy the 2.4.1 DMG's app and rename it; not `/Applications`, unless it is the copy under test and isn't Homebrew's), add it to the **Dock** and to **Login Items** (System Settings › General › Login Items), launch and quit it. Then do what the updater does: move it aside and `ditto "<staging>/ATV Optimizer.app" "<scratch>/Shield Optimizer.app"`. Launch it from the Dock, quit, launch again, quit. After the tag, repeat for real by updating a 2.4.1 `Shield Optimizer.app` in-app | The first launch shows a new "find devices on your local network" prompt for ATV Optimizer. Until you click Allow, Scan LAN finds nothing (the adb server 2.4.1 left running is cut off); after Allow, the app restarts it and the TV is found. System Settings › Privacy & Security › Local Network may now list ATV Optimizer twice; the old entry stays. After the first quit the bundle is `<scratch>/ATV Optimizer.app`; the Dock icon and the Login Item still open it (log out and in for the Login Item). If `ATV Optimizer.app` already existed beside it, nothing is renamed and the log says so |
| R6 | macOS: with `ATV Optimizer.app` 2.4.1 from the DMG, simulate the update the same way (`ditto` the staging bundle over a copy at the same path), then after the tag update in-app for real | Same bundle path; settings, snapshot and support ID survive; the Local Network prompt behaves as in R5 |
| R7 | macOS, Homebrew: with the `shield-optimizer` cask at 2.4.1, merge the tap rename and run `brew update && brew upgrade --cask` | Brew reports the rename to `atv-optimizer` and installs 2.5.0 as `/Applications/ATV Optimizer.app`; `brew list --cask` shows `atv-optimizer`; settings survive. A pre-2.3 brew install (`Shield Optimizer.app`) is replaced by brew and is never renamed by the app |
| R8 | Any OS: launch 2.5.0 a second time | Nothing is copied again: the second launch logs `AlreadyMigrated` (debug logging), `ATVOptimizer` is untouched, and no `*.migrating-*` folder is left beside it |
| R9 | Linux: with the 2.4.1 `.deb` installed and used, `sudo apt install ./ATV.Optimizer_2.5.0_amd64.deb`, then open ATV Optimizer from the app menu. Repeat with the AppImage (replace the 2.4.1 file, run the new one) | `/usr/bin/atv-optimizer` replaces `/usr/bin/shield-optimizer-v2`; the app opens from the menu; `~/.local/share/ATVOptimizer` and `~/.local/share/com.atvoptimizer.app` are filled as above. After an in-app update (post-tag) the app may not reopen by itself; reopening it from the menu works |

### Staging build (for A1, A2 and R1–R9)

Tagging a `v2-*` release (including `-rc`) publishes to every installed copy through the updater
manifest and bumps the Homebrew cask, so the upgrade test must use a local build that is never
tagged or committed:

1. On the target OS, check out the commit you intend to tag.
2. Set the version in the working tree only, in every file `release.sh` edits: `version` in
   `v2/src-tauri/tauri.conf.json` and `v2/package.json`; the `[package]` version in
   `v2/src-tauri/Cargo.toml` and `v2/crates/core/Cargo.toml` (the running app reports
   `CARGO_PKG_VERSION`, so skipping these builds an installer that reports the old version); and
   `bundle.windows.wix.version` using the band scheme in `CLAUDE.md` (a stable `X.Y.Z` is
   `X.Y.(Z*1000+999)`). The build refreshes `Cargo.lock` itself.
3. `cd v2 && npm ci && npm run tauri build`. The MSI lands under
   `v2/target/release/bundle/msi/`, the DMG under `.../bundle/dmg/`.
4. Run A1 / A2 and R1–R9 against those artifacts, then `git checkout -- .` to discard the version
   edits.

If no Windows machine is available before tagging, run A1 immediately after the release workflow
finishes, on the published MSI, and treat a failure as a stop-ship: pull the release and cut a
patch.

## Built-in ADB engine (N1–N18, about 60 minutes)

The desktop app's own Rust ADB (PR #268), chosen in Settings → ADB → ADB engine. Already covered
without you, so not repeated here: the vendored transport against both Shields (Android 11, plain
TCP) and the Android TV 14 emulator (plain and TLS) with `examples/device_smoke.rs` — `suite`
28/28, `control` 17/17 (deadline/cancel, bounded shell, identity-bound services, a mismatched
hardware ID never running the command), single/split/3 MiB/corrupt/downgrade installs, first-time
approval, cancel during the prompt, PIN pairing with right and wrong codes. What only you can do is
the app itself on your LAN (its launch scan dials every TV), TVs other than the two Shields, real
Wireless debugging hardware, and Windows/Linux.

Preconditions: a build of the commit under test (normal builds start on Built-in; the PR's
"Native ADB macOS test app" artifact is a separately labeled copy); a TV that has never approved this computer
(neither the built-in key nor platform-tools' `~/.android/adbkey`), or one where you accept clearing its approvals (TV Settings → Developer options →
Revoke USB debugging authorizations); a Google TV or other Android 11+ TV with Wireless
debugging; the devtest APKs or any small APK you are willing to install and remove.

| Step | Action | Expected |
|------|--------|----------|
| N1 | macOS: first launch of the native build from Finder | The Local Network alert appears once (the test build has its own identifier) → Allow. Settings → ADB shows "Built-in" selected; Devices says "Native Rust ADB · direct connection". The first scan still finds a TV that doesn't advertise over mDNS (with debug logging on, the log may say "sweeping again after discovery") |
| N2 | With TVs that already allow platform-tools on this Mac (Always allow), and TVs that approved the earlier native test app (both Shields have), launch on Built-in and let the scan run | All connect with no prompt on the TV: Built-in offers platform-tools' key first, then its own key (moved from `ShieldOptimizer/native-adb` to `ATVOptimizer/native-adb` by the 2.5.0 rename) |
| N3 | A TV that has never approved this computer: Scan LAN twice and Add by IP while watching the TV | The TV shows nothing each time. Its row stays in the main list as Not allowed yet, with its Cast name (or its address) and Request approval; it never drops into Scan details or shows "transport error" or "timed out during setup" |
| N3a | Same TV: Request approval, wait more than 60 seconds (time it), then tick "Always allow" and choose Allow | A pop-up opens with the TV's name and a pulsing TV, and the prompt appears on the TV within a few seconds. Close the pop-up once: the row says Waiting for Allow, and Show request reopens it (closing never cancels); the prompt's fingerprint matches `adb pubkey ~/.android/adbkey` (the app key when there is no platform-tools key); within a few seconds of Allow it becomes a normal TV card. Forget it, Scan LAN: it connects with no prompt, and later works under platform-tools with no prompt |
| N3c | An unapproved TV: Request approval and choose Allow without ticking "Always allow". Once it is connected, start an APK install and a download (each opens its own connection) | Each either works (the TV still accepts the key for now; note which) or fails with "This TV no longer allows this computer… use Request approval… tick Always allow". No prompt appears on the TV either way. Request approval with Always allow fixes it |
| N3d | Request approval on a TV that is asleep or unplugged (keep its row from an earlier scan) | Within about 20 seconds the app says the TV didn't answer (in the pop-up, or on the row if you closed it); the row never says to choose Allow and stays Not allowed yet. Wait 5 minutes and Refresh: the row shows the address, not the TV's name |
| N3b | Another unapproved TV (or the same after revoking): Request approval, then Cancel request in the pop-up; again, then Deny on the TV | Cancel request closes the pop-up and returns the row to Not allowed yet with Request approval at once; the TV's prompt may stay on screen (it does on the Android 14 emulator), and allowing it then lets the next scan connect. After Deny the row may keep waiting until you Cancel (the emulator never tells the host); note what this TV does. Neither shows an error, and nothing else breaks |
| N4 | Wireless debugging TV: Pair PIN with the code and pairing port, close the pairing dialog, type nothing else. Then a wrong PIN once | Pairs, shows "Waiting for the device's connection port…", then connects by itself on the separate connect port within 45 s and highlights the TV's row (if it falls back to asking for the port instead, note the message and whether `pair` logged `instance_found`). Survives an app restart without pairing again. Wrong PIN: "The PIN didn't match…" |
| N5 | Same TV: open Files, then immediately a download, a Device Logs read and an install, back to back | Each works first time (adbd on Android 14 sometimes drops a TLS connection opened right after another; the app now retries that once) |
| N6 | Files: upload a small file to `/sdcard/Download`, download it back; upload to `/system` | Same bytes back; `/system` fails with the TV's reason, no "success" |
| N7 | Install APK: a single APK, the same with replace, a split APK set (base + split), a corrupt file | Each installs or fails with the package manager's own `Failure […]` text; nothing reports success that didn't happen. Uninstall the test package afterwards |
| N8 | Remote tab under Built-in: D-pad, Home, Back, type `café`, hold a direction, switch tabs and back | Status shows "● instant"; each press lands at once; a held direction repeats; text lands. Optionally, after leaving the tab, `adb shell ps -A` from platform-tools shows no leftover scrcpy helper |
| N9 | Screenshot, Device Logs, a Shell bookmark, the health report | All return real data |
| N10 | Optimize: disable then re-enable one harmless app; snapshot and restore | Same results as with platform-tools |
| N11 | Put a TV to sleep from its remote, wait a minute, wake it | Its card goes offline, then reconnects by itself or with Retry, without a second card for the same TV |
| N12 | Turn the Mac's Wi-Fi off for 20 seconds, then on | Cards go offline without the app hanging; they come back after a scan or Retry |
| N13 | Quit during a large download or install | The app quits within a few seconds and leaves no helper running on the TV |
| N14 | Settings → ADB engine: switch to Google platform-tools, use a TV, switch back to Built-in. Then run `adb kill-server` in Terminal, switch to platform-tools and connect a TV that allowed only Built-in | Each switch takes effect without relaunching; Devices follows; Restart ADB and Stop ADB when quitting are usable only with platform-tools. The Built-in-only TV connects with no prompt (the app's adb server offers the built-in key; a server another tool started keeps its own keys) |
| N14a | Platform-tools: connect a TV that has never allowed this computer (Add by IP or Scan LAN) | Its row is the same compact Not allowed yet row (no red instruction box), saying it's probably asking now (only for a couple of minutes after it connected, and not after Cancel request). Request approval asks again and opens the same pop-up; choosing Allow on the TV closes it by itself within a few seconds. Over USB the pop-up says to replug instead of redialling |
| N14b | A test build from the PR's native test package: Settings, then Send logs to developer | Settings shows "Test build <commit> (merge commit; PR head <head>)" next to the version (the commit in the window title first) and says anonymous usage reports are always off (the switch is off and disabled). The Support ID shows. Send logs asks first, then reports what it sent with that Support ID; the upload starts with that same "Test build …" line (the owner can check with `scripts/support-lookup.sh`) |
| N15 | USB: plug a TV in by USB with Built-in selected, then switch to platform-tools | Built-in is network-only and doesn't list it; platform-tools does |
| N16 | Upgrade from 2.5.1 (platform-tools, the only engine it has) to the native build with an adb server still running | TVs that 2.5.1 already used connect through Built-in with no prompt; a TV that allows neither key shows nothing and is listed Not allowed yet until Request approval; the old server doesn't interfere |
| N17 | Windows, packaged build: first launch, approve one TV, scan, Files download, install | Works as on macOS. If Windows Firewall asks about ATV Optimizer (mDNS discovery listens for TV announcements), allow private networks. The key is created under `%LOCALAPPDATA%\ATVOptimizer\native-adb` and only your account can read it |
| N18 | Linux, packaged build (.deb or AppImage): same as N17 | Works as on macOS; the key is under `~/.local/share/ATVOptimizer/native-adb` with mode 700/600 |

## New in 2.6.0 (S1–S10, about 30 minutes)

Desktop features merged after the N steps were written. Run them on the build under test, on
Built-in unless a step says otherwise.

| Step | Action | Expected |
|------|--------|----------|
| S1 | Connect a network TV (Scan LAN or Add by IP), then quit and relaunch the app without scanning | The TV is listed under **Saved** at the top of Devices, with its name. At launch its row shows **Connecting…** with when it last connected, then Online, before or without a scan finding it |
| S2 | Turn the TV fully off (or unplug its network), then relaunch the app | The saved row says **Didn't answer** with **Connect**; no second card appears for the same TV. Turn the TV back on and click Connect: it comes back Online on the same row |
| S3 | A saved TV that has connected over the network before (so its MAC address is recorded): put it to sleep from its remote and wait until its row is no longer Online (a TV that keeps adb alive while asleep stays Online and offers no Connect; note that and skip). Click **Connect**. Repeat on Wi-Fi and on Ethernet if you can. Then, with it asleep again, switch Settings › ADB › ADB engine and back | Connect shows **Waking…** for a moment, then **Connecting…** for up to about 30 seconds. Record whether the TV woke on each network (Wake-on-LAN is best effort; many TVs ignore it while asleep, especially on Wi-Fi). The engine switch redials saved TVs but doesn't wake one |
| S4 | Click the bookmark on the saved row to unsave it, then disconnect and reconnect the TV | It leaves Saved (it is listed under Other devices when another TV is still saved) and is not saved again on reconnecting. Click the bookmark again to save it |
| S5 | Plug a USB drive set up as portable storage into the TV, open Files | The drive is listed next to the TV's storage. Upload a small file to it (button and drag-and-drop), download it back (same bytes), delete it. On a FAT32 drive, a file of 4 GB or more is refused before anything is sent. With Show system folders on, go up to `/storage`: deleting the drive's own folder is refused |
| S6 | Optimize on a TV whose codename has a CleanYourTV list: a 2017 or 2019 Shield, a Chromecast with Google TV or a Google TV Streamer (the 2015 Shield has none). The lists cover the TV's own apps, not sideloads | A card at the top names the CleanYourTV lists in use. Their apps sit under each list's name after the catalog, start on Keep and offer only Disable (never Uninstall). Picking another list changes those rows; turning the lists off for that TV removes them. Restore mode offers the lists' disabled apps |
| S7 | Shield with the 2019 remote (earlier Shield remotes have no buzzer): Remote tab → **Find remote** | The remote beeps. The button is absent on a TV that isn't a Shield |
| S8 | App List → open a running app's details → **Force stop** | The app stops on the TV and its RAM reads "Not running" after the re-measure |
| S9 | Snapshots: if you have a snapshot saved by 2.5.1 or earlier, open Preview restore. Then save a new snapshot | The old snapshot loads and previews normally. The new one saves (format 4, which 2.5.1 and earlier refuse) and its preview lists any recorded apps that are absent from the TV as skipped |
| S10 | Built-in: open a Shield's Apps tab, then Tweaks, then the App List; then switch to platform-tools and do the same | Usage and storage columns fill in without waiting the few seconds RAM takes, and each screen loads about as fast as under platform-tools. The log (Settings → Open logs folder) says "opened an extra connection to the TV" and never shows a prompt on the TV. Disconnecting or forgetting the TV logs "closed extra connections to the TV" |

## Mobile (M1–M8, about 20 minutes, phone on the same LAN)

| Step | Action | Expected |
|------|--------|----------|
| M1 | Fresh install, connect a new device | Discovery shows the Shield as Found (no Saved label yet) |
| M2 | Connect and open the Dashboard, then disconnect and rescan | The Shield shows as Saved with its name; exactly one saved row |
| M3 | Force a new DHCP lease (or change the TV's static IP), rescan | The same single saved row moves to the new address; no duplicate |
| M4 | Dashboard | "X of Y installed recommended apps are enabled" with real numbers; no score ring; Review app choices opens Optimize |
| M5 | Optimize → Recommended / Optional apps | Optional rows default to Keep; a sideloaded app shows UNKNOWN with a reason; no Select all on Optional |
| M6 | Choose Disable on one optional app, switch tabs, Apply | The summary shows 1 optional; the confirmation names the app and the 0.5× animation post-pass; Cancel leaves the TV untouched; Apply disables only that app |
| M7 | Apps → system filter; Backups | System apps hidden by default and toggle on; Backups lists every installed app, not only the catalog |
| M8 | Diagnostics → unknown-app log | Entries exist for the Unknown apps seen in M5 |
| M8a | More → Shell (Pro): open it, pick Disabled packages, then tick the warning and Run; then type `pm disable-user --user 0 com.android.systemui` and Run | Run stays disabled until the box is ticked; the preset lists the disabled apps with exit 0; the systemui command is refused and nothing changes on the TV; reopening Shell for the same TV keeps the box ticked |
| M8b | More → Help → Report a bug, connected to the TV | Send is disabled until a description is typed; Show exactly what's sent lists the phone's model and Android version and the TV's make, model and Android version, with no TV name, address or serial; Send reports "Sent as report #N" with the Support ID; Report on GitHub instead opens the bug form with the description filled in |

The mobile app's own open physical gates (saved-TV reconnect #93, the restart report #105, code
pairing, fast-remote Phase 4) are tracked in GitHub issue [#460](https://github.com/bryanroscoe/shield_optimizer/issues/460).

## Fire OS acceptance checks (F1–F6, required before moving Fire TV off Not supported)

Run on a real Fire TV Stick/Cube/Edition (Fire OS 7/8) on both desktop and Android before updating `device-support.json` or claiming hardware support.

| Step | Action | Expected |
|------|--------|----------|
| F1 | Connect to a Fire TV and open the Launcher tab | Fire OS mode activates automatically: Amazon's launcher stays enabled and untouched; Play Store install, Set as default, Disable stock and Advanced takeover are hidden; Projectivy shows Get official APK + Install APK (or Turn on if already installed) |
| F2 | Download an official Projectivy release APK and pick it with **Install APK**; also test picking a mismatched/repackaged APK | The official APK passes signature + package verification and installs over ADB; the mismatched APK is refused before ADB transfer and leaves the TV untouched |
| F3 | Click **Turn on** on Projectivy, read the consent dialog, and confirm; then press Home on the TV remote | On Android mobile Free builds, the Pro paywall opens before the consent dialog. Confirming verifies the installed APK on the TV, enables only Projectivy's accessibility service (preserving any existing services), reads back active, and pressing Home opens Projectivy |
| F4 | Open Optimize after F3 and run a no-op / preview; also save and preview-restore a Snapshot | Optimize does not claim "Still on Amazon's home screen" while Projectivy is active; Snapshot preview/apply never writes accessibility settings and skips Android Home switching on the Fire TV |
| F5 | Simulate or observe a registered-but-inactive service (`accessibility_enabled 0` while Projectivy stays in `enabled_accessibility_services`), then click **Turn off** | Both apps show "Service registered · not active" and keep a free **Turn off** button; clicking **Turn off** removes only Projectivy's component cleanly |
| F6 | Turn Projectivy on again (F3) with no other accessibility services/features enabled, then click **Turn off**; repeat with another accessibility service (or magnification/captions) enabled | With nothing else using accessibility and a verified hardware ID, Turn off removes Projectivy and restores `accessibility_enabled 0`; with another service or system accessibility feature enabled, Turn off removes only Projectivy and leaves `accessibility_enabled 1` untouched |
| F7 | Check device header / Diagnostics, App List, and Optimize on the Fire TV | Device header and Diagnostics show the reported `Fire OS X.Y...` version from `ro.build.version.name`; App List hides Play Store links and opens native App Info on TV (`APPLICATION_DETAILS_SETTINGS`); Play-Store-only apps default to Disable rather than Uninstall; Optimize skips `0.5×` animation scaling so the Fire TV side menu stays working |
| F8 | Open **Launcher** › **Fire TV Settings shortcuts** and click **My Fire TV**, **Privacy Settings**, and **Applications** | Each allowlisted Fire OS intent opens the corresponding Amazon Settings screen on the TV (not a blank `CTSDummyIntentHandler`) |
| F9 | On Fire OS 8, open **Launcher** › **Amazon uninstallable system apps (Fire OS 8)** and click **Check list**, then **Open on TV** on a `Full` app | Provider lists Amazon's uninstallable apps with sizes for `/data/` copies and `Stub (removed)` for already-uninstalled ones; **Open on TV** opens Amazon's App Info screen with its native Uninstall button; Fire OS 6/7 shows the honest unsupported message |

## Desktop 2.7 and Android 0.2 candidate

Use a disposable profile for permission failures and a spare TV for reversible changes. Record the build, model, OS, result and any step that couldn't run.

| Step | Action | Expected |
|------|--------|----------|
| P1 | On Windows, launch once elevated in a fresh account, then reopen normally. Repeat with a long profile path. | Built-in starts both times with the same key. A previously trusted TV stays trusted. |
| P2 | In a disposable Windows profile with inaccessible key storage, open Settings → ADB, first without platform-tools and then with them. | Existing permissions and keys stay unchanged. The reason is visible, Download appears only if missing, and Try again rechecks the engine. |
| P3 | On a saved SHIELD, open Diagnostics with Live off. Interrupt and restore the network, then reconnect manually and switch TV. | RAM and storage refresh on each connection. Persistent failure offers Retry without repeated prompts or background redials. |
| P4 | Revoke approval for a test phone on the TV. Relaunch the phone app, then select the saved TV manually. | Automatic attempts show no debugging prompt. Tapping the saved TV allows one approval request. Denying it doesn't trigger another request. |
| P5 | Connect ADB to TV A and Wi-Fi remote to TV B. Use navigation on B, then read Diagnostics on A. Repeat with identical room names. | Remote identifies the other tabs' target. Each TV receives only its own actions. The message clears for a verified link. |
| P6 | On a spare TV, snapshot the setup. Disable and restore one nonessential app, try Keep asleep then Wake up, and preview snapshot changes. | State matches the TV. Skipped changes stay untouched and Home remains usable. |
| P7 | With a trusted TV build, try an incorrect checksum before using the published checksum. Open the companion, navigate with the D-pad, then disconnect. | The mismatch installs nothing. The matching APK opens on the intended TV. A failed status read never claims it is installed or enabled. |

## Teardown

When finished testing, turn **Network debugging** or **Wireless debugging** back off on any TV that
does not need debugging left open on your local network, and revoke any temporary authorizations in
the TV's Developer options.
