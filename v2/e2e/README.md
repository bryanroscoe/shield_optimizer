# End-to-end harness

The real app, minus the TV. Playwright drives the real Svelte UI; every
`invoke()` goes to a dev-only server that runs the **real Rust command layer**
(the same `invoke_handler` table the desktop app registers) against
`SimulatedAdb`, a stateful model of the adb server and the devices behind it.
Only the adb driver is swapped. Each scenario screenshots every step and then
asserts on both the UI and the simulated device's state.

Demo mode (`VITE_DEMO=1`, `src/lib/demo-mock.ts`) is still the right tool for
the marketing screenshots. It answers commands in TypeScript, so it cannot
catch a backend bug. This harness can.

## Run it

```sh
cd v2
npx playwright install chromium   # once
npm run e2e                       # every scenario
npm run e2e -- launcher snapshot  # scenarios whose name contains a filter
```

`npm run e2e` builds `e2e_server` (`cargo build -p e2e-server`),
starts it on a free port, starts Vite with `VITE_E2E=1` on another free port,
and runs `e2e/scenarios/*.mjs` in headless Chromium. Set `E2E_SKIP_BUILD=1` to
reuse an existing build, and `CARGO_TARGET_DIR` to use a non-default target directory.

**Screenshots** land in `e2e/artifacts/<scenario>/NN-step.png`, which is gitignored.
A failed scenario also gets `NN-failed.png` and `failure.json`, which holds the
error, console errors, the full simulated state and every invoke. The
`visual-smoke-dark` and `visual-smoke-light` scenarios visit every tab in both
themes, so a reviewer can look over the whole UI from one folder.

Run it before every release. CI runs it on Ubuntu (the `e2e` job in
`.github/workflows/v2-tests.yml`) with `--video` and uploads `e2e/artifacts/`
as the `e2e-report` artifact on every run, kept for 5 days.

## Video, UI audit and the review report

```sh
npm run e2e -- --video            # also record every scenario
npm run e2e -- --video launcher   # one scenario family
```

| Output | What it is |
|---|---|
| `artifacts/report.html` | One static page: pass/fail per scenario, its video, step thumbnails (a click seeks the video to that step), audit findings, console errors |
| `artifacts/<scenario>/contact-sheet.png` | Every step as a labelled thumbnail, audit findings boxed in red. Quicker for an agent to read than a video |
| `artifacts/<scenario>/video.webm` | With `--video`: the scenario at the 1360×900 viewport, with a red dot on the pointer and a ring on each click |
| `artifacts/<scenario>/steps.json` | Each step's label, screenshot, time offset into the video (`t`, ms) and findings |

Video is off by default so the everyday loop stays fast.

**The UI audit** (`lib/audit.mjs`) runs at every `ctx.step()` and reports what is
mechanically wrong on the screen: the page scrolling sideways, text cut by a
box with no ellipsis or scroller, controls overlapping each other, a control
cut by the window or by a non-scrolling box, a control with no accessible name
(read from Chromium's accessibility tree), a broken image, and `undefined`,
`null`, `NaN` or `[object Object]` in visible text. It skips what is deliberate:
scrolling regions, ellipsized text, visually hidden labels, code and log
output, and anything behind an open modal. `npm run test:ui-audit` checks every
kind against a page built to have it.

A finding fails the scenario. When one is accepted for now, add it to
`e2e/audit-allowlist.json` with a `reason` (match on `app`, `kind`, a `where`
substring, and optionally `text` and `step`); the report still lists it, greyed.

**The phone app** has the same pieces: `cd v2/mobile && npm run walkthrough
[-- --video]` walks every screen and flow in `screenshots/screens.mjs` against
the demo fixtures at 412×915, and at 360×740 with text at 130% (WebView
follows Android's font size), and writes `mobile/walkthrough/artifacts/report.html`.
CI runs it with `--video` in the `frontend-mobile` job and uploads the
`mobile-walkthrough` artifact.

## Pieces

| Piece | Where |
|---|---|
| `SimulatedAdb` (devices, transports, mDNS, pairing, packages, settings, Home, shell interpreter, faults, replay) | `crates/core/src/adb/sim/`, behind the core `test-support` feature, never in a release build |
| Device profiles (real, scrubbed, read-only captures) | `crates/core/tests/fixtures/devices/<name>/` |
| E2E server | `crates/e2e-server`, which turns on the app crate's `e2e` feature |
| Frontend bridge | `src/lib/e2e-bridge.ts`, installed from `src/routes/+layout.ts` when `VITE_E2E=1` |
| Runner, harness, scenarios | `e2e/run.mjs`, `e2e/lib/`, `e2e/scenarios/` |

The bridge forwards app commands verbatim. Plugin calls (opener, dialog,
updater, process, events) and `navigator.clipboard` get recording stubs instead,
because they would otherwise reach the host desktop. A scenario reads them
from `window.__E2E__.calls` or `.clipboard`, and can preset
`window.__E2E__.dialogResult` for a file picker. Five commands are answered by the server
instead of dispatched, because they would reach the internet, the desktop or the host's real
network: `check_for_update`, `install_adb`, `open_log_dir`, `local_network_access` (answers
`not_applicable`) and `open_local_network_settings`.

The subnet sweep in Scan LAN is answered from the simulated network
(`SWEEP_OVERRIDE` in `src-tauri/src/adb/scan.rs`, which compiles only with `e2e`), on
`192.0.2.0/24`.

## Writing a scenario

A scenario file exports `scenarios = [{ name, run(ctx) }]`. `ctx` gives you:

- `page` (Playwright), `step(label)` (full-page screenshot plus the UI audit), `findings()`, `open(path)`, `openDevice(key, tab)`, `tab(id)`
- `reset(world)` starts a fresh simulated world (see below), `state()` returns it, `device(hwSerial)` returns one device's
  packages (`enabled` / `disabled` / `uninstalled`), settings, Home (`resolved`, `handlers`, …), input log
- `fault(rule)` / `clearFaults()`, `shell(hwSerial, cmd)` (setup, unlogged, fault-free), `deviceControl(hwSerial, patch)`,
  `attach(key, hwSerial, state)` / `detach(key)`
- `log(since)` returns every adb call the app made with its answer, `invokes()` returns every command the frontend sent
- `invoke(cmd, args)` calls the real command directly, for asserting on a backend guard
- `assert` (node:assert/strict), `waitFor(fn)`

A world is a list of devices built from profiles plus overrides:

```js
await ctx.reset({
  devices: [{
    profile: "shield-tv-pro",          // a directory under tests/fixtures/devices
    serial: "0323716101827",            // replace ro.serialno (a second box)
    ip: "192.0.2.71",
    authorized: false,                  // never approved this computer
    leanback: null,                     // pm has-feature gives no answer
    props: { "ro.build.characteristics": "nosdcard" },
    transports: [],                     // not attached (default: as captured)
    legacy_port: null,                  // no network debugging on :5555
    wireless: { connect_port: 37011, connect_instance: "adb-SERIAL-CoNNeC",
                pairing: ["adb-SERIAL-PaIrNg", 41999, "246810"] },  // open pairing dialog
    paired: true, auto_attach: true, reattach_after_polls: 2,     // adb re-attaches after a disconnect
    home_policy: "stock_overrides",     // an enabled stock launcher wins every preference
    setup: ["pm enable com.google.android.tvlauncher"],
  }],
  faults: [ /* see below */ ],
});
```

Worlds used by several scenarios live in `e2e/lib/worlds.mjs`.

## Injecting faults

A rule matches one *simple* device command by substring, so a fault inside a
batched read fires on that section alone. With `scope: "adb"` it matches the
joined host-side arguments instead (`connect …`, `pair …`):

```js
{ matches: "settings put secure screensaver_enabled",      // refuse a setter
  effect: { type: "fail", stderr: "java.lang.SecurityException: …", exit_code: 255 } }
{ matches: "set-home-activity", effect: { type: "ignore", stdout: "Success\n" } }  // accept but ignore
{ matches: "resolve-activity", effect: { type: "output", stdout: "…\ncom.google.android.tvlauncher/.MainActivity\n" } }
{ matches: "pm has-feature", effect: { type: "output", stdout: "false\n", exit_code: 1 } }
{ matches: "dumpsys meminfo", effect: { type: "timeout" } }  // the whole adb call times out
{ matches: "resolve-activity", effect: { type: "delay", ms: 1500 } }  // a slow resolver
{ scope: "adb", matches: "connect 192.0.2.50", effect: { type: "fail", stdout: "failed to connect …", exit_code: 1 }, times: 1 }
```

`serial` limits a rule to one hardware serial, `times` caps how often it fires,
and `after` lets the first N matches through. `state().faults[i].fired` says
whether a rule was ever hit.

Behaviours that need state rather than one answer are device settings instead
of rules: an unauthorized device is `authorized: false`. A device that comes back after a
disconnect is `auto_attach` plus `paired`. Different pairing and connect suffixes
come from the `wireless` block. Setup Wraith holding Home in passing is
`deviceControl(serial, { transient_home: { holder: "com.google.android.tungsten.setupwraith/.ui.MainActivity", polls: 3 } })`.

## Gaps are loud

A command the simulator has no model for fails with
`simulated device has no handler for: <command>` (exit 127), and it is recorded in
`state().gaps`. The runner prints any gaps after each scenario, and the
visual smoke pass fails on them. To close a gap, add the command to
`crates/core/src/adb/sim/device.rs` (device side) or `world.rs` (`adb …` host side).

## Adding a device profile

Profiles are captured from a real device with **read-only** commands only:

```sh
e2e/capture-device.sh <adb-transport> <profile-name> --leanback true|false|unknown [--notes TEXT]
#   --anonymize-third-party [--keep-package PKG]   for a personal phone
```

It uses the bundled adb at `~/Library/Application Support/ATVOptimizer/platform-tools/adb`
(or the pre-2.5 `ShieldOptimizer` one; override with `ADB=`), and refuses to touch a transport that is not already
`device`, so it never connects anything. It runs only `getprop`, `pm list packages` in every
variant, `settings list`, `dumpsys meminfo`/`diskstats`/`package <home app>`,
`cmd package query-activities`/`resolve-activity`, `wm size`/`density`,
`top -b -n 1`, `cmd role get-role-holders`, `adb devices -l` and `adb mdns services`.

Everything is scrubbed before it is written: IPs are mapped into
`192.0.2.0/24`, MACs into `02:00:00:00:00:xx`, SSIDs become `TestSSID`, emails become `user@example.com`,
user-set device names become `Test <model>`, and IDs and tokens are redacted. Serials and models are kept. The
script then fails if any private IP, MAC or email is left. Add more strings to strip with
`CAPTURE_EXTRA_REDACT` (one per line). Read the output before committing it.

Anything the capture may not run (`dumpsys display`, `/proc`, `pm has-feature`)
is synthesized by `crates/core/src/adb/sim/profile.rs` from generic templates.

Captured so far: `shield-tv-pro` (NVIDIA SHIELD TV Pro, Android 11, network
debugging) and `pixel-10-pro` (Pixel 10 Pro over Wireless debugging; third-party
packages renamed `com.example.appN`).

## Recorded sessions

With **Debug logging** on, the desktop app records every adb call it makes as one JSON line,
together with UI breadcrumbs (routes, tabs and button labels, never anything typed) and info summaries for
pair, connect, forget, scan and launcher switches. Debug logging is on by default in dev builds (`tauri dev`) and
can be toggled in Report a bug. The files are written to:

| OS | Session files |
|---|---|
| macOS | `~/Library/Application Support/ATVOptimizer/logs/sessions/` |
| Windows | `%LOCALAPPDATA%\ATVOptimizer\logs\sessions\` |
| Linux | `~/.local/share/ATVOptimizer/logs/sessions/` |

Each run gets one file, `<startup UTC time>-<pid>.jsonl`. A file stops at 20 MB, and
the newest 10 files are kept. The pairing PIN, typed Remote text and
expert-shell commands and output are redacted. Package lists are kept in full,
which is why these files **never leave the machine**: nothing uploads them,
and the Report-a-bug bundle only reads the log files directly in `logs/`,
never `logs/sessions/`.

Replay one:

```sh
npm run e2e:replay -- ~/Library/Application\ Support/ATVOptimizer/logs/sessions/2026-09-30T14-03-22.123Z-4242.jsonl
```

The server answers every adb call with what the device said at the time, in order. The
breadcrumbs are driven through the UI where they map to an action (route →
navigate, tab → click the tab, click → click the button with that label), with a
screenshot per step in `e2e/artifacts/replay-<name>/`. At the end it prints every
**divergence**: a command the app sent that the recording never saw
(`unrecorded`), one it saw in a different order (`out_of_order`), or recorded calls
the app never made (`not_replayed`). They are also saved to `divergences.json`, so a
behaviour change between versions shows up as a diff. A command that was never
recorded falls back to a profile built from the session. Pass `--no-profile` to
turn that off. Pollers such as `adb devices` are matched by arguments only.

Turn a session into a profile:

```sh
"$CARGO_TARGET_DIR"/debug/e2e_server profile-from-session <session.jsonl> crates/core/tests/fixtures/devices/<name> --name <name>
e2e/capture-device.sh --scrub-only crates/core/tests/fixtures/devices/<name>
```

The same read-only and scrubbing rules apply as for a capture. Read the result before
committing it.

## Live runs and cassettes

The simulator is only as right as our model of a TV. `testadb` runs the same UI and command layer
against a real one, through the built-in ADB engine, and can record what the TV said so CI can
play it back.

```sh
npm run testadb -- emulator install            # once; ~1.2 GB download, 9 GB on disk
npm run testadb -- emulator start              # a disposable Google TV 14, wiped on every start
npm run testadb -- run emulator                # every scenario in e2e/live
npm run testadb -- run emulator --record       # the same, and save cassettes
npm run testadb -- run emulator --video        # the same, filmed; every run is audited and writes report.html

npm run testadb -- enroll living-room 192.168.1.50 --ask   # a real TV; --ask shows its prompt
npm run testadb -- run living-room health                  # scenarios whose name contains a filter
```

**Read-only by default.** A TV is enrolled read-only unless `--writes` is given. `LiveGuard`
(`crates/e2e-server/src/live.rs`) then refuses every device command that isn't on the reviewed
read list, so nothing can change a setting, press a key or play media, and a refusal fails the run.
It also refuses any call naming another address, and nothing runs if the TV's `ro.serialno` isn't
the enrolled one. Use `--writes` only for a TV you can afford to break. The reads are not free:
`dumpsys` costs a TV that is playing something a little CPU, so don't loop them on a TV in use.

**Scenarios** live in `e2e/live/*.mjs` and take `(ctx, tv)`. `tv.shell(command)` asks the TV
directly, past the app, and that answer decides the assertion. Mark a scenario that changes the TV
`writes: true`, and put back what it changed with `thenRestore()`. Wait with `settle()` from `lib/live-page.mjs`:
Playwright's `networkidle` fires once per page load, long before a real TV has answered.

**Cassettes** are `e2e/cassettes/<tv>/<scenario>.jsonl`. `npm run e2e` plays each one through the
same scenario with no TV. Playback fails on a command the cassette never recorded, and on a recorded
change that is skipped or moved: either the app regressed, or it changed on purpose and the cassette needs `--record` again. Cassettes go through
the same scrubber as device profiles (`lib/scrub.py`), and the serial is replaced. This repo is
public and a cassette lists the TV's apps, so commit the emulator's, or read one from a personal TV
line by line first.

The key and the TV list are in `~/.config/atvopt-testadb` (`TESTADB_HOME`), never in the repo. The
emulator uses `$TESTADB_SDK` or `$ANDROID_HOME`. If you can't open `/dev/kvm`, it runs in Docker.
The `v2 Live Tests` workflow runs the emulator scenarios weekly and on PRs that touch this code.

Not covered live yet: Remote, installs, files, pairing, discovery, and the Android app.

## Explicit offline aggregate

Run `npm run e2e:offline` for the reviewed selection in
`e2e/offline-selection.json`. Every existing fixture scenario is currently
selected; new files must be classified before this mode will run. Exclusions
require a recorded reason. The separate hardware acceptance list is not a list
of passed or simulated hardware tests.

The server has always installed a synthetic subnet-sweep provider. This pass
makes that contract fail closed: E2E builds panic instead of probing a real
network if the provider is missing. The runner verifies the policy before
opening a page, limits browser requests to its two localhost origins and fails
if a scenario attempts an unreviewed command or external browser request.
`local_address_for` is synthetic; update/install/open-directory host adapters
remain explicitly intercepted. The simulator handles ADB commands; no host adb
server or device is contacted. `offline-summary.json` records the policy,
scenario results, explicit exclusions and hardware acceptance not run.

These checks exercise UI and actual command dispatch against fixtures. They do
not certify real multicast, authorization, TLS/PIN interoperability, physical
cleanup or packaged platform behavior. No new credentials or network permissions
are needed to run them.
