# Shield Optimizer — repo notes for agents

Two products live in this tree:

- **v1** — PowerShell debloater (`Shield-Optimizer.ps1` at the root). Released by running `release.sh` at the repo root, which tags the commit and calls `gh release create` directly. No release workflow — only `tests.yml` (CI tests). **Legacy**: serious bug fixes only, no new features. User docs live in `docs/LEGACY-V1.md`, not the README.
- **v2** — Tauri 2 + Rust + Svelte 5 desktop app (`v2/`), the official product, shipped as **ATV Optimizer**. Released on `v2-*` tags via `.github/workflows/v2-release.yml`. The root `README.md` is the user-facing page for it; `v2/README.md` is the developer guide.

- **Android app** — `v2/mobile/`, shipped on Google Play. Released on `mobile-v*` tags via `.github/workflows/mobile-play-release.yml`, which releases each tag as completed on Internal testing and on the Closed testing track `alpha` (testers get it once Google approves); see `v2/mobile/RELEASE.md`. Production gets a build only when Bryan asks: the same workflow's mode `promote` releases a build already completed on `alpha` to production over the Play API, and mode `rollout` moves a staged rollout (RELEASE.md "Production releases"); normally no Play Console step. Play's "What's new" for each version is `v2/mobile/store-listing/whats-new/<version>.txt` (plain text, at most 500 characters): a tag whose version has no valid file fails before it builds, so write it before tagging; mode `notes` of the same workflow changes the text on a release already on Play. Pushing a `main` commit to the `mobile-internal` branch (`git push origin origin/main:mobile-internal`) publishes it to Internal testing only, which reaches Bryan's phone and not the testers; while anything is in Google's review (a tag's `alpha` release, a production promote, a listing change) that run fails having committed nothing, by design (RELEASE.md "While Google is reviewing a change"), so re-run it after the review. After merging a change to the Android app or the shared code it builds from, advance `mobile-internal` to that merge so Bryan can try it before a tag ships it.

The release tracks are intentionally separate. Don't mix tag namespaces and don't edit one track's workflow when shipping another.

Before touching v2, skim `v2/HANDOFF.md` — it carries the current roadmap, the priority list, and any in-flight scope that isn't yet in the code.

## Start here — where the work is tracked

- **The backlog is the [open GitHub issues](https://github.com/bryanroscoe/shield_optimizer/issues)**
  in `bryanroscoe/shield_optimizer`. Label an issue by kind (`bug`, `enhancement`, `task`) and,
  if it matters, priority (`p1`–`p3`). Don't create labels to mark who or what filed it.
- **[`docs/DEVICE-TEST-SCRIPT.md`](docs/DEVICE-TEST-SCRIPT.md)** is the step-by-step physical
  device test script. Run it before tagging a v2 release.
- **[`docs/ARCHIVE-INDEX.md`](docs/ARCHIVE-INDEX.md)** lists the historical docs removed from the
  repo, each with the commit that last held it.

### What is in flight right now (2026-12-15)

`v2-2.6.1` (2026-12-15) is the latest desktop release (following `v2-2.6.0` on 2026-11-30). It ships
built-in Rust ADB as the default desktop engine (PR #268), with Settings › ADB › ADB engine switching
to Google platform-tools ([`v2/DIRECT-ADB.md`](v2/DIRECT-ADB.md)), plus multi-network/IPv6 Scan LAN
(#491, #492), Linux Ubuntu/AppImage fixes (#457, #464), 537 bundled CleanYourTV device lists,
hardened core-package and Home-handler guards, and the in-app debugging-off reminder (#471). Snapshot
schema is 4 (#353), which 2.5.1 and earlier refuse. **It shipped at Bryan's direction without the
hands-on part of `docs/DEVICE-TEST-SCRIPT.md`**: `npm run e2e` passed in CI on `main`, and the
2.6.0 backend smoke test on two Shields gave evidence for N2, N6, N9, N10 and S10 without the UI;
the rest of N1–N18 and S1–S10 is unverified on hardware, so treat reports in those areas as likely
real. New changelog entries go under `## Unreleased`. `v2-2.5.0` (2026-11-04) completed the rename
to ATV Optimizer (identifier `com.atvoptimizer.app`, Homebrew cask `atv-optimizer`).

`mobile-v0.1.8` (2026-12-06, versionCode 1027, from `7209fc41`) is the latest Android release:
completed on Internal testing and on the Closed track `alpha`, with its What's new, and it reaches
testers once Google approves it. It adds the experimental screen view on Remote, the cellular-only
setup warning, Pro before pairing, the one-sheet bug report and the opt-in upload of unreviewed
preinstalled apps. Play's Data safety declares that upload (Installed apps) and the bug report
since 2026-12-16; the declaration is `v2/mobile/store-listing/data-safety.csv`, sent over the Play
API with `v2/mobile/scripts/play-data-safety.py` (RELEASE.md "Change the Data safety declaration").
#469 (direct-adb/mobile polish) missed it. #442 (repeated "Allow debugging?" prompts on a Shield)
stays open: the root cause is unconfirmed.

Shipped in 2.5.0 or live on the server side:

- **Telemetry backend is live** (#264, deployed by #269): a Cloudflare Worker + D1 at
  `https://atv-optimizer-telemetry.bryanroscoe.workers.dev`. Repo variable `ATVOPT_TELEMETRY_URL`
  points release builds at it (and the PR's native test packages, which set `ATVOPT_TEST_BUILD`:
  their Send logs uploads are marked `-dev` and they send no automatic reports); repo secret `TELEMETRY_ADMIN_TOKEN` feeds the workflows below.
  Production details, where the secrets live (1Password item names only) and how to redeploy or
  rotate: [`v2/telemetry-worker/README.md`](v2/telemetry-worker/README.md#production).
  **Never explore telemetry with SQL against the live D1.** Each aggregate over `events` reads
  ~50k rows, the free plan allows 5M a day for the account, and running out stops ingest for the
  rest of the UTC day (it happened on 2026-12-07). Copy it with
  `v2/telemetry-worker/scripts/telemetry-mirror.ts` and query the copy
  ([why and how](v2/telemetry-worker/README.md#analysis-queries-use-a-local-copy)).
- **Device support tiers, anonymous telemetry and structured error codes** in both apps (#266).
  The tier list has one source of truth, `v2/crates/core/data/device-support.json`: the
  `support-tiers-sync` workflow pushes it live on merge, and the weekly `device-support-report`
  workflow rewrites the "Device support report" issue with suggested tier moves. A tier changes
  only by a PR to that file. Process, criteria and the evidence rule:
  [`docs/DEVICE-SUPPORT.md`](docs/DEVICE-SUPPORT.md).
- **Play billing v1** on Android (#267): one-time Pro `atvopt_pro` (US $4.99; other regions at purchasing-power prices since 2026-12-05, see
  `v2/mobile/store-listing/pricing/`; the ~$1 beta offer `beta-test-80` ended 2026-12-04), with the purchase
  signature checked on the phone (no server). The "Support me" tiers `atvopt_pro_support_1` ($9.99)
  and `atvopt_pro_support_2` ($19.99) are retired (2026-11-23). They were in the app but never created in Play
  Console, so nobody bought one; the ids still count as Pro and stay reserved. In their place, Pro owners in Play builds get a quiet tip jar of consumable
  `atvopt_tip_2/_5/_10/_20` that grant nothing; only verified tips are ever consumed, never Pro
  (`v2/mobile/BILLING-IMPLEMENTATION-PLAN.md`).
  Past Ko-fi supporters get Pro through Play promo codes. **Keep Ko-fi out of the Play app**:
  offering Pro for an outside donation in-app breaks Play's payments policy. The Ko-fi link and the
  "donate, get a Pro code" offer live on the root README.

Play production: the developer account is personal and new, so Google required a closed test (12
testers opted in for 14 consecutive days) before production access. It ran on the closed track
`alpha`; production access was applied for on 2026-12-07, granted on 2026-12-08, and the app went live on
[Google Play](https://play.google.com/store/apps/details?id=com.atvoptimizer.mobile) on
2026-12-15. Public copy no longer recruits testers, and the setup guide
(`v2/mobile/SETUP-GUIDE.md`, published at bryanroscoe.com/atv-optimizer/testing/) replaced the
tester guide. Releases didn't change: every `mobile-v*` tag still goes to Internal and `alpha`, so
existing closed testers get each build first, and production gets one only when Bryan asks for it
(mode `promote`, over the Play API). Build and console steps: [`v2/mobile/RELEASE.md`](v2/mobile/RELEASE.md) and
[`v2/mobile/PLAY-CONSOLE-WALKTHROUGH.md`](v2/mobile/PLAY-CONSOLE-WALKTHROUGH.md). Play `0.1.1`
was installed from Google Play on a Pixel 10 Pro on 2026-11-05 and its startup and LAN discovery
passed; phone-to-TV authorization, connected features and Play billing purchases are still
unverified (`v2/mobile/HANDOFF.md`).

Still open and not code work: #122 is closed on the fix and needs a Google TV reporter to confirm
it on 2.4.1; #123 needs Glance's package id from its reporter; #93 and #105 need a real phone and
TV.

The mobile companion app (`v2/mobile/`) has its own authoritative handoff at
[`v2/mobile/HANDOFF.md`](v2/mobile/HANDOFF.md). Its safety story depends on never claiming more
certainty than it has: saved TVs are matched on verified hardware id and never on IP address
alone, and uncatalogued packages are labeled Unknown rather than Safe. Preserve that.

**That identity rule is repo-wide, not mobile-only.** Desktop collapses duplicate adb transports
on `ro.serialno` and on nothing else — two rows are never merged because their addresses look
related, and a device that cannot be queried (unauthorized, so no id) always keeps its own row.
The same applies to device *type*: a device is only called "not an Android TV" when it actually
reported that it isn't. Unreadable means unknown, and unknown claims nothing.

## v2 architecture invariants

These are load-bearing — break them and the safety story falls over.

- **`v2/crates/core/src/engine/` is pure.** No I/O, no ADB calls, no filesystem. Pure functions and pure types only. All I/O lives in shared or desktop `commands/` and `adb/` modules outside the engine. The engine is the audited safety layer; keeping it pure is what makes the unit tests trustworthy.
- **One ADB wrapper.** Everything subprocess-y goes through `SubprocessAdb` in `v2/src-tauri/src/adb/driver.rs`. Don't add a second wrapper — extend the `AdbDriver` trait if you need a new capability. The active driver lives behind `RwLock<Arc<dyn AdbDriver>>` so `install_adb` can hot-swap it without a restart.
- **One detection function.** Device profiling has a single canonical implementation. Don't fork.
- **App lists live in JSON, not in code.** Add/edit packages in `v2/crates/core/data/app-lists/{common,shield,googletv}.json`. They are embedded at compile time via `include_str!` in `crates/core/src/commands/loader.rs` — editing the JSON requires a rebuild. Never hard-code packages in Rust.
- **Snapshots are versioned.** `schema_version == 0` is rejected. `schema_version > current` is rejected. Bump the constant in `engine/snapshot.rs` when the schema changes and write an explicit migration.
- **Snapshot reads are path-confined** to `snapshot_dir` via `canonicalize` + `starts_with`. Keep that check on any new read path that takes a user-supplied snapshot location — zip-slip / traversal protection is the same pattern in `adb/install.rs`.
- **The do-not-disable list is mandatory for curated actions.** `engine::safety::classify` / `is_never_disable` must gate every typed disable code path (apply-snapshot, optimize wizard, memory-table Disable button, stock-launcher wizard, panic-recovery's inverse, …). The expert shell (the desktop Shell tab and Android's More › Shell, both through core `run_shell`, Pro-gated as `ShellRunner`) is an explicit opt-in exception: arbitrary shell expressions can bypass its lexical checks. It must remain bounded, clearly warn about destructive effects, enable Run only after a per-TV acknowledgment remembered by hardware id (never by address), keep the typed command out of debug logs, and never claim the curated actions' safety guarantee.
- **macOS cuts off an adb server left over from an older build.** macOS charges the adb server's
  network use to the app that started it. The server outlives the app, and once a newer build
  launches, every connection that old server makes fails with "No route to host" while the app
  itself still reaches the TV. `v2/src-tauri/src/adb/server_repair.rs` restarts the server when a
  connect or pair fails that way for an address the app reaches. Don't remove it, and don't
  "fix" updates by changing the signing identifier: that was tested on macOS 26.6 and doesn't
  lose or restore anything.
- **Tauri commands return `Result<T, String>`.** The error type is serialized to the frontend. Convert with `.map_err(|e| e.to_string())`.
- **Frontend is Svelte 5 runes** (`$state`, `$derived`, `$effect`, `$props`) on SvelteKit in SPA mode (`adapter-static`). No legacy stores.

## CI usage policy

- Keep automatic CI enabled by default for this public repository, including
  draft PRs and pushes to `main`. Draft status does not pause CI.
- Agents may use `skip-ci` when requested or deliberately batching intermediate
  work. Apply it before pushing, record the reason and local evidence, and remove
  it when finished. Do not apply it to every PR by default.
- Removing `skip-ci` triggers applicable checks on the current revision. Verify
  they actually ran and passed before merge; skipped jobs and local-only checks
  are not cross-platform CI evidence. Record explicit owner-approved exceptions.
- Superseded runs are cancelled. Manual dispatch and release jobs remain available.
- See [CONTRIBUTING.md](CONTRIBUTING.md#ci-usage) for commands and behavior.

## Local validation before claiming done

CI runs all of this across ubuntu-22.04 / macos-latest / windows-latest plus a frontend type-check job. Don't claim green based on one OS.

### Default checklist for every new feature and change

By default, every new feature and user-facing change must complete all four of these before handoff or merge:

1. **Run both the desktop and mobile apps** — verify the changed flow on both `v2/` (desktop) and `v2/mobile/` (Android), confirming both work as intended and neither regressed (for example, `cd v2 && npm run e2e` for desktop and the live `v2/mobile` app / Playwright suite, plus physical device runs when available).
2. **Take screenshots** — capture screenshots of the changed screens/states for PR review, and regenerate committed galleries (`cd v2 && npm run screenshots` and `cd v2/mobile && npm run screenshots`) whenever any captured screen changes.
3. **Update documentation and Play Store assets** — keep `README.md`, `v2/CHANGELOG.md`, `v2/HANDOFF.md`, `v2/mobile/HANDOFF.md`, `v2/mobile/SETUP-GUIDE.md`, `v2/mobile/BILLING-COMMAND-MATRIX.{json,md}`, and Google Play metadata/assets (`v2/mobile/store-listing/listing.json`, `cd v2/mobile && npm run store-assets`, `whats-new/` on release, `data-safety.csv` when data handling changes) in sync with the new behavior.
4. **Record a short video** — record a walkthrough video proving the feature works correctly and looks right, and attach the screenshots and video to the PR with `gh pr edit <n> --attach <file>` or `gh pr comment <n> --attach <file>` (never commit raw evidence to git; label every capture accurately as simulated/fixture, native, or real-device).

From `v2/src-tauri/`:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

From `v2/`:

```
npm run check    # svelte-check must be 0 errors / 0 warnings
npm run build    # vite build must succeed
```

Before a release, also run `npm run e2e` from `v2/`. It drives the real UI through the real Rust
command layer against simulated devices built from scrubbed captures of real hardware, and leaves
a screenshot of every step in `v2/e2e/artifacts/`. See `v2/e2e/README.md`.
To review UI by eye, run `npm run e2e -- --video` (and `npm run walkthrough -- --video` in
`v2/mobile`): each writes `artifacts/report.html` with video, step thumbnails and UI audit findings,
plus a `contact-sheet.png` per scenario to read instead of the video.

For anything that talks to a TV, also run it on one: `npm run testadb -- emulator start`, then
`npm run testadb -- run emulator` (a disposable Google TV on this machine), or a TV enrolled
read-only. `--record` saves cassettes that `npm run e2e` plays back in CI. See `v2/e2e/README.md`
› Live runs and cassettes. A new feature that reads or writes TV state gets a scenario in
`v2/e2e/live/`.

The Linux runner needs `libwebkit2gtk-4.1-dev libssl-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf` — the workflow installs these; if you're reproducing CI failures locally on Linux, install them too.

## Keep the screenshots in sync

The README walkthrough (`v2/screenshots/gallery.gif`) is generated, not hand-captured. **When you change v2 UI in a way that alters any captured screen, regenerate it and commit the result** — don't let the gallery drift from the real app:

```
cd v2 && npm run screenshots   # captures 17 screens in both themes and rebuilds both GIFs
```

It runs offline against the demo fixture layer (`src/lib/demo-mock.ts`, gated behind `VITE_DEMO=1`) — no device needed. Most changes (CSS, layout, copy, rows) flow through with no tooling edits. Two cases need a touch-up:

- **New screen/tab** → add a visit + capture step in `screenshots/capture.mjs`.
- **New `invoke` command that loads on a screen** → add a fixture case in `src/lib/demo-mock.ts`, or that screen renders empty.

The phone app has its own capture: `cd v2/mobile && npm run screenshots` writes every mobile screen to `v2/mobile/screenshots/frames/` (gitignored), then rebuilds the committed `gallery.gif` and one-page `contact-sheet.png` shown in the root and mobile READMEs. The `refresh-screenshots` release job regenerates them too. It runs against `v2/mobile/src/lib/demo-mock.ts` (`VITE_DEMO=1`), which answers shared commands from the desktop fixtures and only adds the mobile-only ones. A new mobile screen needs an entry in `SCREENS` in `v2/mobile/screenshots/capture.mjs`.

The release workflow also regenerates the gallery on every `v2-*` tag (the `refresh-screenshots` job) and commits it to the default branch, so a release always ships current screenshots even if a manual regen was missed. Requires `ffmpeg` + `npx playwright install chromium` locally. Full pipeline docs: `v2/screenshots/README.md`.

## Cutting a v2 release

- Run `v2/release.sh` from `v2/`. Flags: `--patch` (default), `--minor`, `--major`, plus `--beta` / `--rc` / `--alpha` / `--preview`, or `--set X.Y.Z[-tag]` for an explicit version. The script bumps `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `crates/core/Cargo.toml`, `Cargo.lock`, `package.json` and the Flatpak metainfo (`flatpak/io.github.bryanroscoe.ATVOptimizer.metainfo.xml`, which gains a `<release>` entry), commits as `Release v2-X.Y.Z[-tag]`, creates an annotated tag, and pushes (with confirmation). From a stable version a pre-release flag bumps the patch and starts at `.1` (`2.5.0` → `--beta` → `2.5.1-beta.1`). From a pre-release with no bump flag the base version is kept: the same type counts up (`-beta.1` → `-beta.2`), another type starts at `.1` (`--rc` → `-rc.1`), and a plain run promotes it to stable (`2.6.0-rc.1` → `2.6.0`). The arithmetic lives in `v2/scripts/release_version.py`, tested by `v2/scripts/test_release_scripts.py`.
- Release notes come from `v2/CHANGELOG.md`'s `## v2-X.Y.Z[-tag]` section — add a new section above the existing ones for every release. If no matching section exists, the workflow falls back to `git log` between the previous and current tag.
- Pre-release tags (anything after X.Y.Z) publish a GitHub prerelease and never reach the update channels: `merge-updater` and `bump-tap` run for stable tags alone, because `v2/updater/latest.json` is the app's only update channel. The Flatpak bundle is still attached to the prerelease and `refresh-screenshots` still runs. Neither the manifest nor the cask is ever moved to a version strictly older than the live one; an equal version is republished (a re-dispatched tag re-signs every asset, and the manifest must carry the new signatures). Manual dispatch republishes an existing tag and builds that tag's commit. GitHub keeps one pending job per concurrency group, so with three overlapping releases the middle one's publish job can be cancelled; re-run it if needed.
- Builds are unsigned. Users hit Gatekeeper (macOS) and SmartScreen (Windows) on first launch; the workflow appends the dismissal instructions to every release body. Signing setup is documented at the top of `.github/workflows/v2-release.yml` for when we add it.
- The tag push fires the workflow. Builds take ~15-25 min across the three OS bundlers and produce: `.deb / .AppImage / .rpm` (Linux), universal `.dmg` + `.app.tar.gz` (macOS), `.msi` + `.exe` (Windows).
- **Every updater signature is checked before the manifest goes live.** `merge-updater` downloads each artifact `latest.json` names and verifies it against `plugins.updater.pubkey` with `v2/scripts/updater-signatures.mjs`; a failure stops the release before `v2/updater/latest.json` changes. Any step that modifies a bundle after tauri-action signed it (the AppImage libwayland strip does) must sign it again with the same key and upload the new `.sig`.
- After a successful build the `refresh-screenshots` job regenerates `v2/screenshots/gallery.gif` from the released UI and commits it to the default branch (Linux-rendered, so it can look slightly different from a local macOS regen — accepted trade-off). See "Keep the screenshots in sync" above.
- **Windows MSI versioning gotcha** (two parts):
  - WiX rejects non-numeric pre-release identifiers — `0.1.0-beta` fails with "optional pre-release identifier in app version must be numeric-only…". So `release.sh` sets a numeric-only `bundle.windows.wix.version` (the human version stays as-is for Linux/macOS/NSIS).
  - **Windows Installer ignores the 4th version field** for upgrade detection — it compares only `major.minor.build`. An earlier scheme put the pre-release counter in the 4th field (`0.1.0.N`), so every beta read as `0.1.0` and Windows refused in-place upgrades ("uninstall the existing version first"). `release.sh` now encodes the counter into the **3rd (build)** field so each release strictly increases in semver order: `build3 = patch*1000 + typeBase + n` with type bands alpha 0 / beta 300 / rc 600 / stable 999 (e.g. `0.1.0-beta.3` → `0.1.303`, `0.1.0-rc.1` → `0.1.601`, `0.1.0` → `0.1.999`). `release.sh` stops before writing anything when a version can't be encoded or wouldn't upgrade on Windows (pre-release number outside 1-299, patch over 64, major or minor over 255); it never clamps. If you hand-bump, set `bundle.windows.wix.version` with the same scheme (`python3 v2/scripts/release_version.py wix X.Y.Z[-tag]`).
  - The MSI **UpgradeCode** must stay stable for upgrades to work. Tauri derives it from the product name unless it is set, so it is **pinned** in `tauri.conf.json` (`bundle.windows.wix.upgradeCode`) to the value the original name produced; never change or remove it. `bundle.publisher` is pinned the same way (`shieldoptimizer`, what the original identifier derived): NSIS and WiX key `Software\<publisher>\<product>` and the remembered install folder on it.
  - The 2.5.0 rename (identifier `com.atvoptimizer.app`, data folder `ATVOptimizer`, binary `atv-optimizer`) copies the old data and WebView profile on first launch (`v2/src-tauri/src/rename.rs`), and `v2/src-tauri/windows/hooks.nsh` removes a side-by-side "Shield Optimizer" NSIS install left by the 2.3.0 product rename. Overrides are `ATV_OPTIMIZER_ADB` / `ATV_OPTIMIZER_SUBNET`; the `SHIELD_OPTIMIZER_*` names still work. See `v2/HANDOFF.md`.
- **Don't pipe `yes` into `release.sh`.** The auto-mode classifier blocks it (correctly) — the script's interactive gates are the safety net. Run it interactively, or pass `--yes` if you have deliberately decided to skip the gates (CI, or an agent acting on an explicit instruction).

### Still undone: signing and update-key custody

Both are genuinely open, and both were reasoned through once — preserved here because the roadmap
doc that held them has been deleted.

- **Code signing.** macOS means the Apple Developer Program ($99/yr) plus notarization; there is no
  shortcut. Windows is a choice between an EV certificate ($300-500/yr, immediate SmartScreen
  reputation), a standard OV certificate ($100-300/yr, which needs roughly 30k installs to build
  that reputation), or shipping unsigned with documented bypass instructions. The third is worse
  than it looks for this audience specifically: people installing a debloater already have reason
  to be suspicious, and a SmartScreen "this looks like malware" banner confirms the fear. Linux
  needs no signing. Setup notes for when we do this are at the top of `.github/workflows/v2-release.yml`.
  Until then macOS builds are **ad-hoc signed as `com.atvoptimizer.app`**
  (`bundle.macOS.signingIdentity: "-"`), and the release fails if they aren't: the linker-only
  signature's identifier (`atv_optimizer-<hash>`, `shield_optimizer_v2-<hash>` before 2.5.0) changes every build and leaves the bundle
  unsigned. Apple's local network guidance asks for a stable identity.
- **Update-key custody.** The Tauri updater signs with Ed25519, and **the private key must never
  rotate** — doing so breaks auto-update for every installed copy on an older version, permanently.
  There is no recovery path except telling users to reinstall by hand. Where the key lives, who can
  reach it, and how it is backed up needs writing down before the installed base gets large.

### Homebrew tap

The macOS distribution channel is a Homebrew tap at [`bryanroscoe/homebrew-shield-optimizer`](https://github.com/bryanroscoe/homebrew-shield-optimizer). One cask, `atv-optimizer` (renamed from `shield-optimizer` through the tap's `cask_renames.json`, so `brew upgrade` moves existing installs), pointing at the universal `.dmg` from the latest `v2-*` release. The tap repo keeps its name.

- The cask strips `com.apple.quarantine` in a `postflight` block. This is what lets users skip the macOS 15+ Gatekeeper dance after `brew install --cask`. Don't remove that block unless we start signing the build.
- The `bump-tap` job in `.github/workflows/v2-release.yml` updates the cask on every release: downloads the universal DMG, computes the SHA256, rewrites `version` and `sha256` in `Casks/atv-optimizer.rb`, and pushes to the tap. It needs the `HOMEBREW_TAP_TOKEN` secret — a fine-grained PAT scoped to the tap repo with `contents:write`. If the secret is missing the job logs that and skips (rather than failing the whole release).

## Interface copy: disclose help on demand

Keep controls readable without a paragraph beneath each one. Use a clear label and show only
current status or a consequence the person needs before acting. Remove text that merely narrates
an obvious button or repeats its label. Put explanations, examples, troubleshooting, privacy
details and advanced setup behind a nearby question-mark help control, expandable help, or an
appropriate confirmation. Do not shrink text to make it fit.

Help must work with click, touch and keyboard, have an accessible name and visible focus, and be
readable at narrow widths and increased text size. Hover-only text is insufficient. Preserve
privacy and sharing disclosures and destructive consequences in the relevant decision or
confirmation; moving routine explanations into help must not remove informed consent. Review the
whole changed screen for repeated microcopy before calling UI work finished.

Follow `.claude/skills/ui-copy/SKILL.md` (glossary, what never to cut, the AI tells seen here)
for any user-visible text. `cd v2 && npm run copy:lint` checks the machine-judgeable rules in CI;
its baseline only shrinks (`npm run copy:baseline` rewrites it after a rebase).

## Layout polish before handoff

Review the whole changed desktop screen and similar rows before calling UI work finished. In
summary rows, vertically center trailing actions against the complete title and metadata block,
keep related controls grouped with consistent gaps, and let them wrap below the content when
space is limited. Keep table cells in table layout; put flex action groups inside the cell.
Preserve intentional top alignment for multi-section panels, warnings and directional controls.

Run `cd v2 && npm run test:icon-alignment` and inspect both themes at a wide viewport, the
720px desktop minimum and larger text. Check long names, selected/disabled states, spacing,
clipping and keyboard access. Fix comparable layout problems found in the pass, and record the
screens and remaining limits in PR evidence. Do not reduce text size or add explanatory copy to
hide a layout problem.

## Conventions

- **Commits**: always create a new commit. Never `--amend` unless explicitly asked. No `Co-Authored-By` trailers on commits.
- **PRs**: keep the problem/behavior summary short. Agent-authored PRs must complete the evidence checklist in `.github/pull_request_template.md` and follow [CONTRIBUTING.md](CONTRIBUTING.md#agent-authored-pr-evidence). Include completed validation evidence, not boilerplate test plans. This rule does not impose retroactive requirements on external contributor PRs.
- **PR screenshots and videos are attached with `gh --attach`** (gh ≥ 2.99): `gh pr create`,
  `gh pr edit <n>` or `gh pr comment <n>` with `--attach ./file.webm` (repeatable; `'./shot.png#alt text'`
  for images). Attachments get `user-attachments` URLs that GitHub renders inline, videos as a player.
  A body that already references `./file` has that reference rewritten. Never link evidence by a
  repo-relative path (`v2/evidence/…`): in a PR it resolves under `/pull/<n>/` and 404s. Branch
  links break when the branch is deleted. Evidence is never committed: attach it to the PR. The
  capture directories (`v2/evidence/`, `v2/mobile/evidence/`, `docs/evidence/`) are gitignored;
  fixtures a test reads live under that test's `fixtures/` directory.
- **Roadmap markers**: closing a roadmap or backlog item updates the relevant GitHub issue and
  live handoff doc in the same commit (`v2/HANDOFF.md`, `v2/mobile/HANDOFF.md`). Docs that
  claim shipped work is unbuilt send the next reader to rebuild it — that has happened here.
- **Comments**: only when the *why* is non-obvious. Don't add docstrings/comments to code you didn't change. No banner / section-divider comments.
- **Spelling**: the company is "Truemed" — silently correct other casings (TrueMed, TRUEMED, truemed) in writing, except in verbatim quotes, URLs, and code identifiers.

## Commit and push policy

All work is committed and pushed to GitHub continuously: push at every finished milestone and
before going idle. Never leave finished work sitting unpushed. Exclusions: secrets, credentials,
dependency and build caches, gitignored files, and runtime evidence over 50 MB. No history
rewrites and no force pushes.
