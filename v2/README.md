# ATV Optimizer — developer guide

This is the source for **ATV Optimizer** — the Android app in [`mobile/`](mobile/) and the desktop
app for macOS, Windows, and Linux (Tauri 2 + Rust + Svelte 5). Both share one audited engine in
[`crates/core`](crates/core).

**Looking to install it?** See the [main README](../README.md). This page is for building from
source and contributing.

[`HANDOFF.md`](HANDOFF.md) carries the current roadmap and priorities; read it before starting work.
Release notes live in [`CHANGELOG.md`](CHANGELOG.md).

## Technology choices

| Layer | Pick | Rationale |
|---|---|---|
| Application framework | **Tauri 2** | Native installers (.msi / .dmg / .deb / .rpm / .AppImage) built in, signed auto-update plugin, single codebase covers desktop *and* mobile (Tauri 2 mobile support is stable). |
| Backend language | **Rust** | Tauri's host language. Engine + ADB driver written in Rust, exposed to the frontend via Tauri commands. |
| Frontend framework | **Svelte 5 + SvelteKit** (locked) | Picked for small bundle, rune-based reactivity, and minimal boilerplate. React and Solid would also have been reasonable; switching after the first views land is the expensive moment so we lock here. |
| Build / package mgmt | `cargo` (Rust) + `npm` (Node, for frontend bundling) | Standard Tauri layout |
| Update channel | Tauri Updater plugin → GitHub Releases JSON manifest | Signed (Ed25519), automatic on desktop |

Rust + Tauri 2 was picked because it is the only stack that covers "installable desktop + mobile from one codebase" without paying for features we don't use.

## Architecture

Three-layer separation. The legacy v1 script tangles policy, I/O and UI in one PowerShell file; v2 keeps them apart.

```
┌─────────────────────────────────────────────────────────────┐
│  Frontend (Svelte/TS, runs in webview)                      │
│  - Routes, views, forms, state                              │
│  - Calls Tauri commands; no business logic                  │
└──────────────────────────┬──────────────────────────────────┘
                           │ Tauri command bridge
┌──────────────────────────▼──────────────────────────────────┐
│  Tauri commands (Rust, thin)                                │
│  - Adapts engine results to TS-friendly shapes              │
│  - Handles cancellation, progress streams                   │
└──────────────────────────┬──────────────────────────────────┘
                           │
                  ┌────────┴────────┐
                  │                 │
┌─────────────────▼──┐   ┌─────────▼────────────────────────┐
│  Engine (Rust lib) │   │  ADB driver (Rust lib)           │
│  - App lists       │   │  - direct-adb: built-in Rust ADB │
│  - Snapshot schema │   │  - subprocess: `adb` fallback    │
│  - Policy rules    │   │  - Parses dumpsys outputs        │
│  - No I/O          │   │  - Returns structured types      │
└────────────────────┘   └──────────────────────────────────┘
```

The engine is the part that's portable. It knows what the rules are (which packages are bloat on which device, which settings get tuned to what values, what a valid snapshot looks like) without knowing how to talk to a device.

## Project layout

```
v2/
├── README.md, HANDOFF.md, CHANGELOG.md
├── Cargo.toml, Cargo.lock    # Rust workspace
├── package.json              # desktop frontend dependencies
├── crates/
│   ├── core/
│   │   ├── data/app-lists/   # embedded app catalog JSON
│   │   └── src/
│   │       ├── engine/       # pure safety/planning logic (no I/O)
│   │       ├── adb/          # shared driver trait + parsers
│   │       └── commands/     # driver-generic Tauri commands
│   └── direct-adb/           # built-in pure-Rust ADB transport (mobile + desktop default)
├── mobile/                   # ATV Optimizer for Android (see mobile/HANDOFF.md)
├── src/                      # desktop Svelte frontend (TypeScript)
└── src-tauri/                # desktop Tauri app
    ├── Cargo.toml, build.rs, tauri.conf.json
    ├── icons/, capabilities/, resources/
    └── src/
        ├── adb/              # desktop engine wiring, SubprocessAdb fallback + scan helpers
        ├── commands/         # desktop-only file/install/update commands
        ├── lib.rs            # desktop Tauri entrypoint
        └── main.rs
```

## Architectural commitments

These are non-negotiable; deviating is a regression:

1. **Engine has no I/O.** It returns plans and inspects results — does not call `adb`, does not read files, does not make HTTP requests, does not log. The tests prove this by injecting a mock ADB driver.
2. **App lists are runtime data, not embedded code.** A separate **loader** lives in the shared command layer (next to the command bridge, not in the engine) and embeds the JSON at compile time via `include_str!`. The engine accepts app lists as inputs and doesn't care where they came from, which leaves the door open to fetching a newer list at runtime — **not built.** Editing the JSON currently requires a rebuild and a release. If runtime fetching
is ever added it needs signature verification and an offline fallback to embedded.
3. **All ADB output goes through one wrapper.** Single point for tracing, retries, structured logging. No naked `adb ...` calls scattered through the codebase.
4. **The detection logic exists exactly once.** v1 grew two device-type-detection paths that disagree on edge cases (see `docs/FEATURES.md` §13.1). v2 has one.
5. **Snapshots are versioned.** `schemaVersion` in every snapshot file. The reader handles old versions or rejects them with a clear error.
6. **Strict mode everywhere.** Rust's compiler catches the equivalent of v1's `Set-StrictMode -Version Latest`; preserve that. No `unwrap()` on values that can fail at runtime — propagate `Result`.
7. **Reversibility model preserved.** Same disable/uninstall/settings tiers as v1. Recovery requests re-enable/reset actions and reports failures; firmware restrictions can prevent a backout.

## Explicit non-goals

- **Not a root or Magisk tool.** Only ADB-shell-level changes. On-device root operations belong in Magisk modules.
- **Not a custom-ROM flasher.** No fastboot, no recovery image flashing, no Project Treble manipulation.
- **No cloud sync.** Snapshots are local JSON files. No account, no cloud backup.
- **No third-party analytics.** The only reporting is the app's own anonymous device and error
  reports (below), sent to an owner-operated endpoint and off with one setting. Full diagnostics
  stay in local log files the user can choose to share.
- **No firmware-protection bypass.** When firmware refuses a change (for example a protected Fire TV stock launcher, [#205](https://github.com/bryanroscoe/shield_optimizer/issues/205)), the app reports the command error, restore outcome and actual Home readback; it doesn't work around the refusal.

## Local setup

```bash
# Rust toolchain (macOS)
brew install rust

# Or via rustup if you don't have Homebrew:
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Tauri OS prerequisites (webkit2gtk on Linux, etc.)
# See https://v2.tauri.app/start/prerequisites/

# From repo root:
cd v2
npm install                # install frontend deps
npm run tauri dev          # run in development (opens a window)

# Bundler build — produces the platform installers the release workflow ships:
npm run tauri build
```

The development flow is:
- `cd v2 && npm run tauri dev` to run the GUI
- `cd v2 && cargo test -p atv-optimizer-core -p atv-optimizer` to run Rust tests
- Dev builds carry only file and line debug info. To step through our code in a debugger, build with
  `CARGO_PROFILE_DEV_DEBUG=full`
- `cd v2 && npm run check` to type-check the frontend

### Where the app keeps things

| | macOS | Windows | Linux |
|---|---|---|---|
| Data (`<data_dir>`: snapshots, logs, telemetry, platform-tools) | `~/Library/Application Support/ATVOptimizer` | `%LOCALAPPDATA%\ATVOptimizer` | `~/.local/share/ATVOptimizer` |
| WebView profile (every frontend setting, in localStorage) | `~/Library/WebKit/com.atvoptimizer.app` | `%LOCALAPPDATA%\com.atvoptimizer.app\EBWebView` | `~/.local/share/com.atvoptimizer.app` |

Releases before 2.5.0 used `ShieldOptimizer` and `com.shieldoptimizer.app` in the same places.
`src-tauri/src/rename.rs` copies them over on the first launch that finds the old copy and no new
one, and never deletes the old. Set `ATV_OPTIMIZER_ADB` to use a specific adb and
`ATV_OPTIMIZER_SUBNET` (`a.b.c`) to pick the scan subnet; the `SHIELD_OPTIMIZER_*` names still
work. `tauri dev` runs the bare binary, so on macOS its profile is `~/Library/WebKit/atv-optimizer`
instead.

## Distribution packages

A build that a system package manager installs (a distribution package under `/usr`) cannot
update itself: the in-app updater has no permission to replace its own files. Compile such a
build with `ATVOPT_UPDATE_CHANNEL=package`:

```bash
ATVOPT_UPDATE_CHANNEL=package npm run tauri build
```

The app then behaves as it does inside a Flatpak: the updater never runs, the Auto-update switch
is hidden, and the header and Settings say when a newer version is out and that the package
manager delivers it. Any other value, or none, leaves the in-app updater on.

## Telemetry and support tiers

Anonymous reports are **on by default and opt-out**, and compiled in only when the build sets
`ATVOPT_TELEMETRY_URL` (the base URL of the owner-operated Cloudflare Worker, no trailing path).
Without it, telemetry is a complete no-op: nothing is queued and nothing touches the network.
The URL must be `https://`; plain `http://` is accepted only for a loopback host (local Worker
development), and anything else is ignored as if unset.

```bash
ATVOPT_TELEMETRY_URL=https://telemetry.example.workers.dev npm run tauri build
```

The release workflow passes the optional repository variable `ATVOPT_TELEMETRY_URL` to the
desktop build; leave it unset to ship a build that never reports.

- Payloads are built and redacted in the pure `crates/core/src/engine/telemetry.rs`; queueing and
  upload live in `crates/core/src/telemetry.rs` (`POST <base>/v1/events`, at most 50 events and
  64 KB per request, 5 s connect / 10 s total timeouts, bounded queue, silent on failure). Never
  sent: `ro.serialno` or any hardware id, IPs or ports, TV names, package lists, file paths,
  license data, snapshot contents. The Worker never reads Cloudflare's request location data
  (`request.cf`) and stores no IP address or location, not even the country.
- Events: `device_seen` once per TV per session after profiling, `action_result` for connect,
  scan, disable, enable, uninstall, optimize, snapshot apply, launcher, settings writes and
  pairing, and `error` for Rust panics, uncaught frontend errors and failed untracked commands
  (10 a minute, 100 and 5 per kind of error a session, and 30 a day per install; a kind of error
  not yet sent that day is exempt from the daily and per-kind limits, not the others). The frontend's one invoke wrapper reports outcomes through `telemetry_action` /
  `telemetry_error`; `shared/telemetry.ts` maps commands to actions.
- `diagnostic` events (schema 2) report a call that worked but found nothing usable, with the
  reason as `error_code`: `scan_empty` (Scan LAN found no device), `scan_connect_failed` (found
  some, connected to none), `discover_empty` (mobile wireless discovery), and
  `device_details_empty` (a listed TV that is unauthorized, offline, failed `getprop` or reported
  a blank make and model; once per transport per session). An App List read the TV answered
  with nothing is a state of that TV, not an error: `usage_stats_empty`, `disk_stats_empty` and
  `meminfo_empty` (action `other`) go once per install per UTC day per reason and TV model,
  instead of the `error` the failed `app_usage_map` / `app_storage_map` / `app_memory_map` call
  would send. Each carries a `diag` object built by
  the pure `engine/telemetry_diag.rs` from counts, fixed enums, version numbers and error codes
  only: adb source (`bundled`/`sdk`/`system`/`custom`/`builtin`/`none`) and version, server
  reachable, transports by state, `adb mdns check` and service counts by type, interface counts
  and IPv4 prefix lengths (no addresses or names), whether the swept /24 is on a local
  interface, probes/open/timeouts/refused, connect counts and failure codes, empty `getprop`
  keys from a fixed list, and durations. At most 30 a session, 10 per reason.
- Desktop only: failed actions, errors and `scan_connect_failed` diagnostics can carry
  `log_excerpt`, the last 60 lines
  (8 KiB) of the app log from the adb, connect and discovery code, redacted by the pure
  `engine/log_redact.rs` (addresses, MACs, mDNS and `.local` names, serials and TV names seen
  this session or named in the log itself, paths, the home directory and user name, emails,
  package ids, Private DNS and other dotted hosts, identity fields such as
  `serial=`/`name=`/`address=`, and the value of any `device_name` or `private_dns_specifier`).
  Command output never leaves: a line's `stdout=` value and its continuation lines are dropped,
  and `stderr=` becomes an error code. The adb driver also logs `settings put … device_name`
  and Private DNS writes without their value, and withholds named-setting reads from the debug
  log, so the name isn't in the file in the first place. A kind of failure (its event kind,
  action and error code, and for an `error` the command it names) carries one at most once per
  install per UTC day, and repeats send the code and message alone. Each upload batch carries
  one tail of the log, on its newest such failure; an older one in the same batch goes without
  and its next occurrence can carry one. One that never reaches the server (the log was empty,
  the upload failed) is given back. At most 20 a day. Other diagnostics send none: their `diag`
  holds what they found. What was sent today (`excerpt_day`,
  `excerpts_today`, `errors_today`, `sent_today` in `telemetry.json`, the pure
  `engine::telemetry::DailyLedger`) survives restarts and is never sent. The phone app never
  sends an excerpt; the Worker also drops any that claims to come from it.
- **Support ID.** `telemetry_settings` returns `support_id`, the install id, while reports are on
  and the build has an endpoint (`null` otherwise); `formatSupportId` shows its first eight hex
  digits as `7D0B-0B9E`. The bug-report bundle shows only the short form, because it is pasted into public
  issues and the full id is what reports are posted under; the admin lookup finds an install by
  the short form. It stays a random
  UUID v4, never derived from hardware, a serial or an address, and turning reports back on still
  makes a new one.
- **Send logs** (desktop `upload_diagnostics`): only when the user presses it, even with reports
  off, under the current install id (never a new one), which it returns. It posts a summary
  (support ID, app and OS, TVs by state and public build properties, `adb devices -l`, a fresh
  `diag`) and the last 256 KiB of the rolling app log, all redacted by `engine/log_redact.rs`,
  to `POST <base>/v1/diagnostics`. Errors are `upload_unavailable` (no endpoint),
  `upload_limited` (5 a day per install, or the day's shared budget) and `upload_failed` in `shared/errors.ts`. The Worker
  keeps uploads and excerpts 30 days. Look one up with
  `telemetry-worker/scripts/support-lookup.sh <support-id>`.
- **Report a bug › Send to developer** (`send_bug_report` on both apps): only when the user
  writes a description and presses Send, even with reports off. Desktop posts Send logs' summary
  and log as schema 2 `kind: "bug"` with the description in `note`, scrubbed by
  `log_redact::redact_note` (≤4000 characters). The phone posts the description and a ≤64 KiB
  summary (app, phone model and Android version, support ID, the connected TV's public build
  properties, recent connection steps; no log). `prepare_bug_report` builds that summary once and
  keeps it in Rust, `redact_bug_note` previews the description against it as it is typed, and
  Send uploads the prepared summary by id, so the preview is exactly what goes. Body,
  summary and refusal messages are the pure `engine/bug_report.rs`; the post is
  `telemetry::post_upload`, which returns the server's report number.
- The first-launch notice (`NOTICE_TEXT` on desktop, `MOBILE_NOTICE_TEXT` on the phone) shows
  again once whenever `NOTICE_VERSION` in `crates/core/src/telemetry.rs` is bumped; it was bumped
  to 2 for the diagnostics, excerpts and support ID. Someone who opted out isn't asked again.
- The setting lives in `<data_dir>/telemetry.json`, written atomically. Off clears the queue and
  cancels an upload in flight; back on generates a new random install id. A file that exists but
  can't be read counts as opted out. Messages are also scrubbed of every transport serial,
  hardware id and TV name seen this session, whatever their shape.
- **Support tiers** (`unknown`, `not_supported`, `beta`, `supported`, `fully_supported`) come from
  `crates/core/data/device-support.json`, embedded like the app lists and matched by the pure
  `engine/support.rs` against what the device reported. When reports are on, the app also fetches
  `GET <base>/v1/support-tiers`, validates it, and caches it as `<data_dir>/support-tiers.json`;
  any failure keeps the embedded rules. A cached or fetched document dated (`updated`) before the
  embedded one is ignored, so an app update's corrections win. When fetched rules change, Rust emits
  `support-tiers-updated` and both frontends re-list devices. Tiers are informational only and
  never feed `engine::safety`. The live copy is synced from the same file on merge; how a TV
  changes tier is [`../docs/DEVICE-SUPPORT.md`](../docs/DEVICE-SUPPORT.md).

## See also

- [`HANDOFF.md`](HANDOFF.md) — current state and invariants; read before changing anything
- [`CHANGELOG.md`](CHANGELOG.md) — release notes (the release workflow reads each `## v2-X.Y.Z` section)
- [`mobile/README.md`](mobile/README.md) — ATV Optimizer for Android
- [`e2e/README.md`](e2e/README.md) and [`screenshots/README.md`](screenshots/README.md) — UI tests and the generated gallery
- [`../docs/LEGACY-V1.md`](../docs/LEGACY-V1.md) — the legacy PowerShell script

## Third-party components

The Remote tab's low-latency input channel bundles the
[scrcpy](https://github.com/Genymobile/scrcpy) server
(`src-tauri/resources/scrcpy-server-v3.1`, © Genymobile, licensed under the
[Apache License 2.0](https://github.com/Genymobile/scrcpy/blob/master/LICENSE)).
It is pushed to the device's temp storage (`/data/local/tmp`) and runs with
shell privileges only while a Remote session is open; the process exits when
the session closes.
