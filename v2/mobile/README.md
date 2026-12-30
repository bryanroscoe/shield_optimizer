# ATV Optimizer (mobile)

The Android app controls a TV from a phone or tablet. It shares the Rust engine in
[`crates/core`](../crates/core) with the desktop app.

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

- **Wi-Fi remote** uses [Android TV Remote v2](../crates/atv-remote2) for pairing and control
  without Developer options on compatible TVs. Linking a saved remote to ADB requires verified
  TV identity. [Physical TV checks](HANDOFF.md#9-what-remains) remain open.
- **Wireless ADB** uses the vendored Rust `adb_client` (`v2/vendor/adb_client`, MIT), wrapped by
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
- [`src-tauri/src/`](src-tauri/src/) — command registration, ADB, Remote v2, files, billing and reports.
- [`src-tauri/gen/android/`](src-tauri/gen/android/) includes hand edits. Keep it in git and avoid
  rerunning `tauri android init`. The Android build generates editor schemas under
  `src-tauri/gen/schemas/` from the plugins and [capabilities](src-tauri/capabilities/).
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
