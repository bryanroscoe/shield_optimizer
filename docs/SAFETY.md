# Safety architecture

ATV Optimizer is designed so that reversible choices are the default and system-critical packages are protected in code — not just by UI warnings.

## Pure, unit-tested safety engine

Every safety classification, plan builder and snapshot validation lives in [`v2/crates/core/src/engine/`](../v2/crates/core/src/engine/) — a pure Rust library with **zero ADB, filesystem or network I/O**. Both the Android app and the desktop app share this single engine, and its rules are covered by unit tests.

## Disable by default, explicit Uninstall

- **Optimize preselects Disable** (`pm disable-user`) for reviewed default recommendations. All bundled Optimize catalog entries use `method: "disable"`, verified by a loader regression test ([`v2/crates/core/src/commands/loader.rs`](../v2/crates/core/src/commands/loader.rs)).
- **Optional catalog apps and CleanYourTV suggestions start on Keep.** For packages outside our own reviewed catalog, Optimize can surface matching per-model [CleanYourTV](https://cleanyour.tv) suggestions (537 bundled profiles), starting on **Keep** and offering **Disable** only — never Uninstall.
- **Uninstall is never pre-selected.** It is always an explicit, confirmed user choice that removes the app for the TV user (`pm uninstall --user 0`) and can remove app data. Whether an uninstalled app can be reinstalled depends on the app and firmware.

## Mandatory do-not-disable & active-role guards

Every curated disable or uninstall command routes through the shared backend guards in [`v2/crates/core/src/commands/apps.rs`](../v2/crates/core/src/commands/apps.rs) and [`v2/crates/core/src/engine/safety.rs`](../v2/crates/core/src/engine/safety.rs):

- **Protected package list (`is_never_disable`):** Blocks packages essential to booting, networking, input, TV hardware, setup, and core Android TV services across Optimize, App List, Launcher, and Snapshot apply — including Android's core updatable modules (`ext.services`, `ext.shared`, `modulemetadata` and AOSP bare names), `com.google.android.overlay.modules.*` mainline overlays, SDK sandboxes, `com.android.location.fused`, `com.android.phone`, and MediaTek TV middleware (`com.cltv.mal`, `com.mediatek.tis`, `com.mediatek.tv.service`, `com.mediatek.tv.agent`).
- **Active keyboard & WebView protection:** Refuses removing the positively identified active input method (keyboard) or active WebView provider (depends on readable TV state).
- **Unknown apps stay Unknown:** Uncatalogued packages are labeled **Unknown** — never **Safe to remove** — and are never auto-selected.

## Home-screen guard

- **Package removal** protects the last enabled usable Home handler the app can identify ([`v2/crates/core/src/commands/apps.rs`](../v2/crates/core/src/commands/apps.rs), [`v2/crates/core/src/engine/launcher.rs`](../v2/crates/core/src/engine/launcher.rs)). Non-launcher HOME claimants — Settings, `com.android.provision`, Google TV Setup Wraith, vendor `FallbackHome` stubs, and factory-test screens (`factorytest` / `factory_test` / `factorymode`) — never count as a remaining usable launcher. If Android cannot enumerate Home handlers, the guard refuses known or currently resolved Home candidates while still allowing unrelated packages.
- **Launcher switching** sets your chosen custom launcher as Home first, reads back the active Home app to verify the result, and attempts recovery if it cannot verify the switch ([`v2/crates/core/src/commands/launcher.rs`](../v2/crates/core/src/commands/launcher.rs)).
- **Disabling the stock launcher** is always a separate, confirmed step gated by the Home handler check — never bundled silently into a debloat pass.

## Review before applying

- **Optimize** shows the full list of selected apps, their safety labels, impact notes and action (`Disable` / `Keep`) before running.
- **Snapshot restore** builds and displays a full preview of every disabled package, setting change and Home-app change — naming any skipped or protected items with reasons — before anything runs ([`v2/crates/core/src/commands/snapshot.rs`](../v2/crates/core/src/commands/snapshot.rs)). Snapshot restore disables recorded apps and writes saved settings; it never re-enables or reinstalls apps.

## TV identity

Saved TVs are matched on verified hardware identity (`ro.serialno`), never on IP address alone ([`v2/mobile/src/lib/identity.ts`](../v2/mobile/src/lib/identity.ts)). If DHCP assigns a saved TV's old IP address to a different device, ATV Optimizer flags **Different device** instead of applying changes to the wrong TV.

Device support badges (**Fully supported**, **Beta**, **Not verified**, **Not supported**) are informational only — they never loosen any safety check.

## Emergency recovery

**Emergency recovery** ([`v2/crates/core/src/commands/recovery.rs`](../v2/crates/core/src/commands/recovery.rs)) queries the TV for every disabled package (including packages disabled outside ATV Optimizer), asks the TV to re-enable each one, checks the result, and reports any packages the firmware refused.

Limits to know up front:
- Requires a reachable, authorized TV over ADB.
- Re-enables disabled apps only — it does **not** reinstall uninstalled apps, reset tweaked settings, or revert Home-app changes.

## Expert Shell exception

The opt-in **Shell** ([`v2/crates/core/src/commands/shell.rs`](../v2/crates/core/src/commands/shell.rs)) is a bounded expert tool for direct `adb shell` commands. The UI requires a per-TV risk acknowledgment (remembered by hardware ID) before Run is enabled, and a lexical check blocks obvious protected-package commands — **but arbitrary shell expressions can bypass lexical checks and sit outside the curated safeguards**. A bad shell command can erase data or leave a TV unusable.
