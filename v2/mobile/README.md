# ATV Optimizer (mobile)

An Android phone/tablet app that drives an Android TV over **wireless ADB** — no PC in the loop.
Tauri 2 + Rust + Svelte 5, sharing the audited engine (`v2/crates/core`) with the desktop app.

<img alt="ATV Optimizer phone app walkthrough" src="screenshots/gallery.gif" width="300" />

<details>
<summary>Every screen at once</summary>

<img alt="All ATV Optimizer phone screens" src="screenshots/contact-sheet.png" />

</details>

> Screenshots show demo data, not a live device. Regenerate with `npm run screenshots` from this
> directory (needs `ffmpeg` and `npx playwright install chromium`); see
> [`screenshots/capture.mjs`](screenshots/capture.mjs).

**[`HANDOFF.md`](HANDOFF.md) is the authoritative document.** Read it before doing any work here;
this file is only an orientation. Open tasks live in
[GitHub issues](https://github.com/bryanroscoe/shield_optimizer/issues).

## How it talks to the TV

- **Transport is the vendored pure-Rust `adb_client`** (`v2/vendor/adb_client`, MIT), wrapped by
  `WirelessAdb` in `src-tauri/src/wireless_adb.rs`, which implements the shared `AdbDriver` trait.
  Shell, push/pull, screencap and pairing all run through it.
- **The Kotlin plugin (`tauri-plugin-atv-adb/`) is mDNS discovery plus a network-change watch** —
  Android's `NsdManager` and `ConnectivityManager`, no third-party native libraries.
- The transport carries no GPL code, because the app is source-available with distribution rights
  reserved (not GPL-compatible). [`HANDOFF.md`](HANDOFF.md) §2 explains what that rules out.
- **Legacy network debugging (`:5555`, no code) is the proven path.** Android 11+ code pairing
  (SPAKE2) is implemented in the vendored crate and passed emulator testing, with physical-device
  checks tracked in [`PAIRING-PLAN.md`](PAIRING-PLAN.md).

## Layout

- `src/` — Svelte 5 frontend: screen views in `screens/`, shared components in `components/`, and
  the typed API / session / router / saved-device logic in `lib/`.
- `src-tauri/src/` — `lib.rs` (command registration), `wireless_adb.rs` (the transport),
  `wireless_commands.rs`, `file_commands.rs`, `import_commands.rs`, `export_commands.rs`,
  `billing_commands.rs`, `bug_report_commands.rs`, `app_review_commands.rs`.
- `tauri-plugin-atv-adb/` — the mDNS discovery and network-watch plugin.
- `tauri-plugin-atv-billing/` — Google Play Billing adapter.

## Gates

```
npm run check     # svelte-check, must be 0 errors / 0 warnings
npm run build
npm test          # browser suite: real Svelte screens, Tauri invokes stubbed
```

CI runs all three on every pull request and every push to `main` that touches `v2/`
(`.github/workflows/v2-tests.yml`, `frontend-mobile` job).

## Device verification & open gates

The app is on [Google Play](https://play.google.com/store/apps/details?id=com.atvoptimizer.mobile)
and runs on real Android phones, and the browser suite exercises the real Svelte screens against a
mocked Tauri layer. User setup: [`SETUP-GUIDE.md`](SETUP-GUIDE.md). Remaining physical-device
verification gates are tracked in GitHub issues ([#93](https://github.com/bryanroscoe/shield_optimizer/issues/93),
[#105](https://github.com/bryanroscoe/shield_optimizer/issues/105),
[#460](https://github.com/bryanroscoe/shield_optimizer/issues/460)), including Android 11+ code
pairing against a real adbd ([`PAIRING-PLAN.md`](PAIRING-PLAN.md)) and the app-restart report
([`LIFECYCLE-EVIDENCE.md`](LIFECYCLE-EVIDENCE.md)).

Release and signing: [`RELEASE.md`](RELEASE.md). Licensing: [`LICENSING.md`](LICENSING.md).
