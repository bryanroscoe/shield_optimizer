# On-TV Companion & Local Shell Privileges — Research and Architecture

This note captures research into local shell/system privilege projects on Fire TV and Android TV and outlines the recommended architecture for an optional sideloaded TV companion APK (aligned with [GitHub #490](https://github.com/bryanroscoe/shield_optimizer/issues/490)).

---

## 1. Research: What local apps on Fire TV and Android TV actually get

### 1.1 No app gets hardware root (`uid=0`) on an unrooted TV

No user-space app or ADB trick can obtain `uid=0` root on a locked-bootloader Android TV or Fire TV without an unlocked bootloader or a kernel vulnerability. Community utilities that run locally on a TV operate as either:

- **`uid=2000` (`shell`)** — ADB privilege level (same capabilities as `adb shell`: `pm disable-user`, `pm uninstall --user 0`, `settings put`, `dumpsys`, `cmd role`, `appops`).
- **`uid=1000` (`system`)** — only via framework privilege-escalation bugs when unpatched.

### 1.2 Fire TV "System User" exploit (`Pro-me3us` / `SweenWolf`, Sept 2025)

In September 2025, XDA researcher **Pro-me3us** (with tooling adaptations by **SweenWolf**, author of Launcher Manager / LauncherHijack) publicized a Fire OS 7/8 escalation method:

- **Mechanism**: Leveraged Android **CVE-2024-31317**, a `ZygoteProcess.java` command-injection / unsafe deserialization bug in `hidden_api_blacklist_exemptions` (`WRITE_SECURE_SETTINGS` → `--setuid=1000 --setgid=1000`), allowing a process to spawn under the `system` UID (`uid=1000`).
- **What it unlocked on unpatched firmware**: Disabling Amazon OTA updates, replacing the default launcher (`com.amazon.firelauncher`), bypassing Amazon's app blacklist, and writing protected settings.
- **Hard limitations**:
  - Not permanent root — elevated process context disappears on reboot (though package-state / setting changes written while elevated remain until an OTA or system reset reverts them).
  - **Patched by Amazon** on Fire OS 7 (`PS7706+`) and Fire OS 8 (`RS8153+`) and newer firmware builds.

### 1.3 Amazon's local loopback ADB block (`adbd` on `127.0.0.1:5555`)

- Starting around Fire OS 7 (`7.6.6.9+`) and Fire OS 8 (`8.1.0.3+`), Amazon modified `adbd` to drop device-local TCP connections (`127.0.0.1:5555` or the TV's own IP) immediately with `EOF`.
- That broke on-device loopback tools such as **Launcher Manager Mini** and local Shizuku startup.
- Automation projects like `frdminc/stayturgid` document why Fire OS requires either an external network peer or a relay outside the local loopback check.
- **Why this matters for ATV Optimizer**: ATV Optimizer's phone and desktop apps *already* talk to Fire TV over the LAN from an external peer (`192.168.x.x:5555`), which Fire OS `adbd` still accepts when ADB Debugging is enabled.

### 1.4 Stock Android TV / Google TV (`Shizuku`, `adbTV`, `LADB`)

- On stock Android TV / Google TV (Android 11+), **Shizuku** and **adbTV** obtain `uid=2000` (`shell`) without root by pairing/connecting to Android's own Wireless Debugging (`_adb-tls-pairing._tcp` / `_adb-tls-connect._tcp`) or loopback `127.0.0.1:5555` when legacy network debugging is active.
- **Reboot constraint**: An unrooted `shell` service started via ADB or Wireless Debugging dies on every full TV reboot, and Wireless Debugging normally turns off across reboots unless re-enabled/re-bootstrapped.

### 1.5 Why ATV Optimizer should NOT ship exploits or persistent `/data/local/tmp` daemons in Play builds

1. **Google Play policy & Play Protect**: Shipping CVE-based privilege escalation, persistent `/data/local/tmp` background daemons, or `VpnService` loopback bypasses risks Play Store rejection, account enforcement, or Play Protect flagging on user devices.
2. **Firmware fragility**: Exploit paths break whenever an OEM ships a security patch (as happened with `PS7706+` / `RS8153+`).
3. **Different problem than Remote reliability**: Most day-to-day complaints about ADB disconnecting were about the **remote control** — which doesn't need ADB or a custom daemon at all when using **Android TV Remote Protocol v2 (`_androidtvremote2._tcp`)** on Android TV / Google TV.

---

## 2. Recommended Architecture: Optional Sideloaded TV Companion APK (`#490`)

Keep the **Google Play mobile app** cleanly focused on Remote v2 + external wireless ADB, and build on-TV debloat/optimization as an **optional sideloaded TV mode** (never abusing Play `VpnService` or persistent background daemons):

### 2.1 Distribution & build flavor
- Keep a dedicated non-Play flavor (`ATVOPT_DISTRIBUTION=tv-sideload`) compiled from `v2/mobile/` + shared `v2/crates/core` so there is one audited safety engine (`engine::safety`), one catalog (`common.json` / `shield.json` / `googletv.json`), and one snapshot schema (v4).
- **One-tap install from phone or desktop**: Once a TV is connected over ADB, the phone (`install_imported_apks` / `raw_transfer`) or desktop app can push and install the signed companion APK directly to the TV — no Downloader codes or USB sticks needed.

### 2.2 On-demand local privilege acquisition (no persistent daemon)
The TV companion opens on demand (launched by the user on the TV, or via `am start` from phone/desktop) and exits cleanly when closed:
1. **Stock Android TV / Google TV (Network Debugging or Android 11+ Wireless Debugging)**:
   - Reuse our existing pure-Rust `atv-direct-adb` (`v2/crates/direct-adb`) on `127.0.0.1:5555` or self-pair via Android 11+ Wireless Debugging, OR bind to **Shizuku** (`rikka.shizuku.api`) if already running on the TV.
2. **Fire TV (where `127.0.0.1:5555` loopback is blocked)**:
   - Do **not** wrap `VpnService` tricks. Have the phone or desktop app continue running `pm` / `settings` commands over LAN ADB directly (which Fire OS allows), while the TV UI can act as a local display/confirmation surface or launcher helper.
3. **Rooted TVs (optional future backend)**:
   - An explicit opt-in `AdbDriver` implementation backed by `su` only when the user authorizes root, gated behind the exact same `engine::safety` refusal list so a typo still cannot brick the device.

### 2.3 Phased delivery (matching `#490`)
- **Phase 1 (implemented, untested on physical TV hardware)**:
  - Pure Rust engine (`v2/crates/core/src/engine/tv_companion.rs`, zero I/O): models `CompanionDistribution` (`Play`, `TvSideload`, `Sideload`), local self-ADB policy (`127.0.0.1:5555` / Android 11+ Wireless Debugging allowed on stock Android TV / Google TV / NVIDIA SHIELD; explicitly refused on Fire OS without `VpnService` workarounds or exploits), APK package/SHA-256 verification, and install/launch readiness parsing.
  - Non-Play `tv-sideload` Android overlay (`ATVOPT_DISTRIBUTION=tv-sideload` in `v2/mobile/src-tauri/gen/android/app/build.gradle.kts` + `src/tvSideload/AndroidManifest.xml` + 320×180 `tv_banner.png`): leaves `ATVOPT_DISTRIBUTION=play` untouched while adding optional Leanback (`required="false"`), `touchscreen` (`required="false"`), and `LEANBACK_LAUNCHER` for sideloaded TV builds.
  - Runtime `UI_MODE_TYPE_TELEVISION` detection in `tauri-plugin-atv-adb` (`DeviceFormFactor.kt` + `tv_runtime_info`) paired with `v2/mobile/src/lib/tvMode.svelte.ts`, `TvNavRail.svelte`, and 10-foot landscape/D-pad styles + spatial arrow-key navigation across Dashboard, Optimize, Apps, Diagnostics, and Snapshots (plus `?tv=1` / More toggle for verification).
  - Local self-ADB (`wireless_connect_self` reusing `WirelessAdb` / `atv-direct-adb`) and one-tap "Install companion on this TV" push (`companion_status`, `install_companion_apk` with SHA-256 + `com.atvoptimizer.mobile` manifest check, and `launch_companion_on_tv`) on both desktop (`SideloadTab.svelte`) and mobile (`Sideload.svelte`).
- **Phase 2 (sideload-only, optional)**: User-configured button remapping (`AccessibilityService` or `EVIOCGRAB` + `uinput` only if a separate sideload-only companion justifies maintaining native input handling).
