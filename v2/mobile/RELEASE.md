# Releasing ATV Optimizer for Android

End-to-end checklist for cutting an Android build. The build, verification and Play upload are
automated on `mobile-v*` tags by `.github/workflows/mobile-play-release.yml` (see
[Automated release (CI)](#automated-release-ci)); the desktop app's `v2-*` tag pipeline
(`.github/workflows/v2-release.yml`) is a separate track and must not be reused for mobile.
`.github/workflows/v2-tests.yml` runs the mobile gates on every change. The local commands below
remain the reference and the fallback.

## Automated release (CI)

Push a tag `mobile-vX.Y.Z[-pre]` on a commit that is on `main`:

```sh
mobile/scripts/bump-version.sh 0.1.2   # then commit, PR and merge as usual
# write mobile/store-listing/whats-new/0.1.2.txt (Play's "What's new") and merge it too
git tag -a mobile-v0.1.2 -m "ATV Optimizer for Android 0.1.2" <merged commit> && git push origin mobile-v0.1.2
```

The `release` job of `mobile-play-release.yml` then, in the `google-play` environment:

1. refuses a revision that is not on `main`, the `production` track, a tag that disagrees with
   `tauri.conf.json` and a tag whose version has no valid [What's new](#whats-new) file, resolves
   the versionCode (`bundle.android.versionCode` if set, else derived from the version, see §2)
   and checks that every secret and variable below is set;
2. installs the Android toolchain and npm dependencies before writing any credential, then checks
   the keystore's certificate against the recorded upload certificate;
3. asks Play for the highest versionCode it holds across every bundle, APK and track release. A
   code derived from the version that is not above it becomes the next free code (internal
   builds take codes between releases); a code set in `bundle.android.versionCode` or the
   dispatch form must already be above it. A publish to a tester track whose version is not
   above every release active on one fails here, before anything is built;
4. builds with `scripts/build-play-release.py` (all four ABIs, Play mode, telemetry URL);
5. runs `scripts/verify-play-bundle.py`: AAB JAR signature and upload certificate, `bundletool
   validate`, R8 metadata (an R8 release whose statistics Play trusts, optimization, shrinking and
   obfuscation on, at least 25% of code optimized, shrunk and obfuscated, Play's DEX code
   optimization threshold) and obfuscation mapping, manifest package and versionCode, then the
   universal APK bundletool generates and the Gradle universal APK through
   `verify-release-apk.py` with the same certificate check;
6. keeps the AAB, APK, build receipt and verification JSON as a 30-day workflow artifact;
7. uploads the AAB once with `scripts/play-publish.py` and, in the same Play edit, releases it as
   **completed**, with the version's What's new, on the **internal** track and on the **alpha**
   (Closed testing) track. Internal testers get it within minutes. The closed release goes to
   Google's review and reaches the tester group (`atv-optimizer-testers@googlegroups.com`) as
   soon as it is approved, because managed publishing is off (owner decision, 2026-11-21). To stop
   a closed release still in review: Play Console → Publishing overview → **Remove changes**.
   Pushing the tag is the release decision; merging to `main` is not. Production is never part of
   a tag: see [Production releases](#production-releases).

### While Google is reviewing a change

Every Play commit these scripts make (a tag or `mobile-internal` upload, mode `notes`, `listing
publish`, `promote`, `rollout` and `Promote verified mobile candidate`) asks Play to refuse while
anything is still in Google's review
(`changesInReviewBehavior=ERROR_IF_IN_REVIEW`). Play's default withdraws whatever is in review (a
production release, a tag's `alpha` release, a listing change) and sends it again with the new
edit, so its review starts over. On that refusal nothing is committed and the run fails saying
so: run it again once Publishing overview shows the review done. A tag or `mobile-internal` push
during a review fails the same way; re-run it from the Actions page afterwards. To publish anyway,
tick **cancel_review** on a dispatch of mode `publish` or `notes` (or of `Promote verified mobile
candidate`), or pass `--cancel-review` to `upload`, `notes` or `listing publish` locally: the
review in progress starts over with the new change included. A dispatch takes the form's own
values, not the push's: to redo a refused tag release, dispatch mode `publish` on the tag with
track `internal,alpha` and status `completed`; for a refused `mobile-internal` build, on that
branch with track `internal` and status `completed`. `promote` and `rollout` never cancel a review.

### Production releases

Production access was granted on 2026-12-08
([`PLAY-CONSOLE-WALKTHROUGH.md`](PLAY-CONSOLE-WALKTHROUGH.md) §6). A release reaches the public
in three steps:

1. **Tag it** as above. CI releases it, completed, to Internal testing and the closed track
   `alpha`. The tester Google Group (`atv-optimizer-testers`) stays open, so the closed testers
   keep getting each build early, once Google approves it.
2. **Let it soak there.** Run the [Testing-candidate gates](#testing-candidate-gates) that the
   change touches on the Play-installed copy (at least two TVs, and the
   [purchase test script](#purchase-test-script-license-tester-closed-or-internal-track-build-installed-from-play)
   for a billing change), and read the bug reports that come in.
3. **Promote that same build** over the Play API, as below.

Then watch Android vitals, the pre-launch report and **Order management** for the first days. A
fix follows the same path: a new tag, the closed track, then promotion.

Production gets only a build the testers were sent: a release **completed on `alpha`** that
Google has approved, promoted with the same versionCode, name and What's new, never rebuilt or
uploaded again. It runs over the
Play Developer API (`play-publish.py promote`), so no Play Console step is needed. Bryan decides
when a build goes to production; any agent may run the promotion when he asks.

```sh
# Play validates it, nothing is committed:
gh workflow run mobile-play-release.yml --ref main -f mode=promote-dry-run -f version_code=1027
# Release it to everyone (rollout blank or 100). The app's first production release must be 100.
gh workflow run mobile-play-release.yml --ref main -f mode=promote -f version_code=1027
# A later release can start staged, for example at 20%:
gh workflow run mobile-play-release.yml --ref main -f mode=promote -f version_code=1031 -f rollout=20
# Then move it: a higher percentage, complete, halt or resume (required for mode rollout).
gh workflow run mobile-play-release.yml --ref main -f mode=rollout -f rollout=50
```

A blank `version_code` takes the newest completed release on `alpha`. The same commands run
locally with the service-account file:
`python3 v2/mobile/scripts/play-publish.py promote --service-account ~/.config/atv-optimizer/play-service-account.json --version-code 1027 --dry-run`.

- `promote` refuses a build that is not completed on `alpha`, one that is not newer than what
  production holds, and a production country list that leaves out an EU state (production keeps
  its own list in Play Console). A staged rollout keeps the release production serves now for
  everyone else; a new promotion replaces a staged or halted one.
- The commit sends the release for Google's review, and it goes live when approved (managed
  publishing is off). It asks Play to refuse while anything is still in review
  (`changesInReviewBehavior=ERROR_IF_IN_REVIEW`): Play's default would cancel that review and
  resubmit it with production, so a tag's `alpha` release still in review could reach production
  before Google approved it for testers. On that refusal nothing changes; run it again once
  Publishing overview shows the review done. When Play Console holds changes nobody sent for review, Play refuses to
  send an API edit on its own; the error says so. Send or remove those changes in **Publishing
  overview**, or run the local command with `--not-sent-for-review` and then send everything from
  Publishing overview.
- After a commit, a fresh edit re-reads production to confirm the release and its status. A
  server error on the commit, or a failed re-read, is reported as an unknown or committed outcome,
  never as nothing done: re-running `promote` is safe (it refuses a build production already holds).
- The service account needs Play's *Release to production, exclude devices, and use Play App
  Signing* permission (One-time setup, step 2). Without it Play answers "The caller does not have
  permission".
- After the first production rollout, run **Actions → Play EU geo-blocking check** and confirm it
  passes; it also runs weekly.

### Internal builds: the `mobile-internal` branch

To try `main` on the owner's phone before a tag sends it to testers, push a `main` commit to the
`mobile-internal` branch:

```sh
git fetch origin && git push origin origin/main:mobile-internal
```

The same `release` job builds, verifies and releases it as **completed on Internal testing only**.
Internal testing's tester list is the owner's own account (by email, not the closed-test Google
Group), so it reaches the phone within minutes of the ~20-minute build, as an ordinary Play
update that keeps saved TVs and the Pro purchase. It never touches the closed track. Agents
advance the branch after merging an Android change.

- Only commits already on `main` are built; anything else fails the revision check. The branch
  only moves forward, so never force-push it.
- Builds queue: one runs at a time, and the newest push replaces one still waiting.
- The workflow's path filter applies, so a push that changes nothing the app builds from (or
  creates the branch at an existing commit) may start no run. **Run workflow** on the
  `mobile-internal` branch with mode `publish` rebuilds it on demand, also Internal-only and
  completed.
- versionCode is the next free code on Play, even when `bundle.android.versionCode` is set (a
  dispatch override is used as given). The release carries the What's new of the version it is
  built as when that file exists, and none otherwise. versionName is `tauri.conf.json`'s version
  plus that code (`0.1.5+internal.1006`, or the upcoming version once a bump has merged), which is
  what Play Store and Android's App info show. The app's own About and its reports still say the Cargo
  version.
- A tag release afterwards takes the next free code too, so internal builds never block it.
  Because codes move, any publish to a track other than Internal testing must carry a version
  above every release active on such a track: re-running a tag, or tagging an older commit, is
  refused.
- The `google-play` environment must allow the branch (`setup-play-ci.sh` adds it, or on its own:
  `gh api -X POST repos/bryanroscoe/shield_optimizer/environments/google-play/deployment-branch-policies -f type=branch -f name=mobile-internal`);
  without it every push fails the environment gate.

**Run workflow** (Actions → Mobile Play release) offers the same job by hand: mode `build` (signed
and verified, no upload), `publish` (one track or several comma-separated: `internal`, `alpha` for the default
Closed testing track, or a custom closed track id; and `draft` or `completed`) or `smoke`. Uploading to the
`production` track is refused (including form-factor ids such as `tv:production`): modes `promote`,
`rollout` and their `-dry-run` forms release a tested build there instead
([Production releases](#production-releases)). A versionCode override is there for re-spinning one version; it must
still be above everything on Play. A manual `publish` uses the version's What's new when the file
exists. Modes `notes` and `notes-dry-run` change only the What's new of a release already on Play
(see below).

### What's new

Play's "What's new" text for each version is a file in the repo:
`v2/mobile/store-listing/whats-new/<version>.txt` (en-US plain text, at most 500 characters; the
rules are in [`store-listing/README.md`](store-listing/README.md#whats-new-release-notes)). Write
it before tagging, from the Android-relevant changelog entries since the last `mobile-v*` tag,
and merge it with the version bump or in its own PR. CI validates every file in that folder on
each change.

- **A tag needs it.** A `mobile-v*` run whose version has no file, or an invalid one, fails in
  "Resolve version", before the build and before any credential is written. Delete the tag, merge
  the file and tag again (the versionCode was never used).
- `mobile-internal` and manual `publish` runs use the file when it exists and release without
  What's new when it doesn't.
- **Changing it on a release already on Play** (a typo, or a release that went out without one):
  merge the corrected file, then Run workflow on `main` with mode `notes-dry-run` to read what
  would change, then mode `notes`. Inputs: `track` (for example `internal,alpha`), and `version`
  (the app version, which picks the file) or `version_code` (the release's versionCode), or both.
  Nothing is uploaded or rebuilt. The same command runs locally:

  ```bash
  python3 v2/mobile/scripts/play-publish.py notes --dry-run \
    --service-account ~/.config/atv-optimizer/play-service-account.json \
    --track internal,alpha --version 0.1.7
  # then again without --dry-run
  ```

  A release is matched by its **versionCode**, never by its name alone: with only `version`, the
  code is the one in the tag release named `<version> (<code>)` (internal builds, named
  `<version>+internal.N (N)`, are matched only by `version_code`). Every listed track must hold
  that code, or nothing is sent. Each track is written back exactly as Play returned it with only
  the en-US text of the matched releases changed: status, versionCodes, name, rollout fraction,
  country targeting, update priority, other languages' notes and the track's other releases stay
  as they were. Any failure discards the edit, and after the commit a fresh edit re-reads the text.
  `production` is refused. A closed track's change may go through Google's review before testers
  see it.

The two tracks share one Play edit, so if Play refuses the closed-track part (for example a
Console edit made during the upload), the whole edit is discarded and Internal gets nothing
either. Check Play's state, then re-run by hand: mode `publish`, track `internal`, status
`completed`, the same version.

The `smoke` job runs on PRs and pushes to `main` that touch mobile sources or their shared
inputs, as well as the workflow and toolchain action. It performs the same four-ABI build and
verification with a throwaway keystore and a random license key, no secrets and no upload.
Both smoke and real release jobs run the Kotlin discovery/network JVM tests and require
nonempty passing JUnit reports. The reports are retained as workflow artifacts. The smoke
job retains its verified, test-signed APK for three days as `mobile-smoke-apk`. Use the APK
SHA-256 in `mobile-smoke-receipts` to identify the exact binary for emulator checks.

Release CI covers the build, signature and static artifact gates and the versionCode check.
The separate manual [16 KB runtime workflow](#retained-candidate-16-kb-runtime-qa) can record
x86_64 startup evidence for an existing signed candidate. Neither workflow covers the Play
pre-launch report, ARM64 runtime, the phone/TV matrix or the purchase script; those stay in
[Testing-candidate gates](#testing-candidate-gates).

### One-time setup

1. **First upload by hand.** The Play Developer API cannot create the first release of a new app.
   If Play Console shows no upload yet, do §5 and §7 once locally.
2. **Service account.** Google Cloud console (any project) → enable the *Google Play Android
   Developer API* → IAM → Service accounts → create one (no Cloud roles) → Keys → Add key → JSON.
   Save it as `~/.config/atv-optimizer/play-service-account.json` (mode 600) and in 1Password.
   Then Play Console → **Users and permissions** → Invite new users → the service account's email
   → App permissions → ATV Optimizer → grant *View app information*, *Release apps to testing
   tracks* and, for [Production releases](#production-releases), *Release to production, exclude
   devices, and use Play App Signing*. Access can take a few minutes to apply.
3. **Load the environment.** `mobile/scripts/setup-play-ci.sh --dry-run` prints what it will set;
   without `--dry-run` it creates the `google-play` environment (deploys only from `main` and
   `mobile-v*` tags) and sets, from the same local files `build-play-release.py` reads:

   | Name | Kind | Value |
   | --- | --- | --- |
   | `ATVOPT_UPLOAD_KEYSTORE_B64` | secret | base64 of the upload keystore |
   | `ATVOPT_UPLOAD_KEYSTORE_PASSWORD` / `ATVOPT_UPLOAD_KEY_PASSWORD` | secret | its passwords |
   | `PLAY_SERVICE_ACCOUNT_JSON` | secret | the service-account key |
   | `ATVOPT_UPLOAD_KEY_ALIAS` | variable | the key alias |
   | `ATVOPT_UPLOAD_CERT_SHA256` | variable | SHA-256 of the upload certificate; CI refuses any other keystore |
   | `ATVOPT_PLAY_LICENSE_KEY` | variable | the Play licensing public key (public, kept out of Git) |

   Re-run it after rotating any of them. Optionally add yourself as a required reviewer on the
   environment so every run waits for an approval click; re-running the script keeps the
   environment's reviewers, wait timer and self-review setting.

If a run fails, read the step that failed: credential and versionCode problems stop before the
build, and a rejected artifact is never uploaded. Delete a wrong tag with
`git push origin :refs/tags/mobile-vX.Y.Z` before re-tagging; a versionCode Play has already
accepted can never be reused, even if its release is discarded.

## Retained-candidate 16 KB runtime QA

`mobile-16kb-runtime.yml` tests the existing signed Gradle universal APK without rebuilding,
signing, uploading to Play or touching a physical device. Dispatch it from `main` with a
successful tagged or manual main `Mobile Play release` run ID, its full source SHA and the APK SHA-256 copied
from its verified build receipt. Example for the retained build-only candidate 1003:

```sh
gh workflow run mobile-16kb-runtime.yml --ref main \
  -f source_run_id=42518527075 \
  -f source_sha=5e067e23c6319fc0b33b80e229c8a6573f2943c3 \
  -f apk_sha256=8a53d0bcfdedb5208d7314700e4638bf2d95716ba4f66d1e1c11434b94e02b3b
```

This requires an unexpired release artifact from this repository and source still in main's
history. The helper rejects PR/smoke/failed/foreign runs, ambiguous artifacts, changed bytes or
receipt disagreements. It compares the APK's x86_64 native library byte-for-byte with the AAB,
then repeats signature/certificate, manifest and static APK verification before installation.

The job uses one standard `ubuntu-24.04` runner, a 35-minute limit and seven-day evidence
retention. It is manual-only and restricted to the public repository: GitHub documents standard
public-repository runners as free. It uses only read permissions and the ephemeral GitHub token,
never the `google-play` environment or signing/Play credentials. By default it requires existing
usable KVM access and makes no permission changes. It records device/ACL, runner identity,
CPU virtualization and available emulator diagnostics before rejecting missing access.

Only after separate approval for that concrete run, dispatch with `-f allow_kvm_acl=true` to
allow a temporary read/write ACL for the current runner UID on the existing root-owned `/dev/kvm`
character device. This opt-in is false by default and is not standing authorization. Missing,
symlinked or unexpected devices and non-basic ACLs fail closed. The helper saves the original
ACL before the grant, uses no world-writable modes, udev rules or group changes, and restores
and verifies the original ACL in an always-run cleanup step. Interrupted cleanup still depends
on disposal of the GitHub-hosted VM. Processes running as this job's runner user can access the
KVM kernel interface during the grant; untrusted job code could abuse that access. No permission
change applies to a local computer or physical device.

The workflow checks the signed artifact and loads the emulator before it requests KVM access. APT
resolves missing PulseAudio dependencies and downloads them for extraction in the temporary runner
directory. The job needs sufficient disk and existing Android SDK licenses. It uses hardware
acceleration for the actual runtime test.
KVM permission guidance: https://github.blog/changelog/2024-04-02-github-actions-hardware-accelerated-android-virtualization-now-available/ .
The user-only ACL here is narrower than that article's all-user udev example.

Google's official `system-images;android-36;google_apis_ps16k;x86_64` image must report
`getconf PAGE_SIZE` **16384**, API 36 and x86_64. A fresh emulator installs the pinned APK and
checks its installed hash, native-loader success, foreground activity, rendered onboarding and
stable process on both cold launch and restart. Review the retained screenshot/UI XML, bounded
logs, image revision and runtime receipt; a successful install or emulator image name alone
does not pass. A skipped or failed job never qualifies the candidate.

This is **x86_64 emulator startup evidence**, not ARM64 runtime, Play-generated split APKs,
TV pairing, purchases or the physical matrix. No runtime pass is implied merely by merging
this workflow. Run it for the exact candidate and inspect its results before recording the gate.

References: [Android 16 KB testing](https://developer.android.com/guide/practices/page-sizes)
and [GitHub-hosted runner capabilities/costs](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

## First install through Google Play

The owner's first Play Store install uses **Internal testing**, which needs no production access.
Use the same package and billing implementation as the public release; do not substitute a debug
or fixture build.

1. Create the free app shell and configure the real per-app Play licensing public key. Set up
   the merchant profile for the Pro product; Google may require owner identity, bank/tax details
   or agreements. Finish the signed-artifact gates below.
2. Test and release → Testing → Internal testing: add the owner's phone Google account to the
   tester email list, upload the verified AAB, and roll out the internal release. Record the
   versionCode, artifact SHA-256, app-signing certificate fingerprints and opt-in URL.
3. On the phone, sign in with that tester account, open the opt-in link, join, then install from
   Google Play. Verify the installed version and that Free access and recovery work.
4. Add the owner's account to License testing before purchase tests; use Google's test payment
   instruments, not a real charge. Complete the purchase/restore/pending/refund matrix in §6.
5. Every `mobile-v*` tag also releases to Closed testing (since 2026-11-21; see "Automated
   release (CI)"), and production gets a build only by promotion
   ([Production releases](#production-releases)), so the gate before the public sees a build is
   that promotion. Verify two TVs plus this purchase script on the Internal or closed-track copy
   first. Users follow [`SETUP-GUIDE.md`](SETUP-GUIDE.md). Internal availability alone is not
   product acceptance.

## 0. Prerequisites (one time)

- JDK 17 and the Android SDK: platform 36, build-tools 36, and an NDK (r27+).
- `ANDROID_HOME` and `NDK_HOME` exported — the `rust` Gradle plugin in
  `src-tauri/gen/android/buildSrc` shells out to `cargo` with these.
- The four Android Rust targets:
  ```
  rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
  ```
- `cargo install cargo-about --locked --features cli` (for the notices step).

## 1. Create the upload keystore (one time, then keep it forever)

Coordinate signing identity and backup with the owner before any creation. Distinguish the app
signing key from a Play upload key: Play App Signing supports upload-key reset and specific
app-signing-key upgrade procedures. Do not assume replacing a local key preserves sideload
updates. Keep credentials out of Git. The following is reference documentation, not authorization
to generate a key.

```
keytool -genkeypair -v \
  -keystore ~/keys/atv-optimizer-upload.jks \
  -alias atv-optimizer-upload \
  -keyalg RSA -keysize 4096 -validity 10000 \
  -storetype PKCS12
```

Then point the Gradle build at it with `src-tauri/gen/android/keystore.properties` (gitignored):

```properties
storeFile=/Users/you/keys/atv-optimizer-upload.jks
storePassword=…
keyAlias=atv-optimizer-upload
keyPassword=…
```

`app/build.gradle.kts` reads that file first, then falls back to the environment:

| Property | Environment variable |
| --- | --- |
| `storeFile` (or `path`) | `ATVOPT_KEYSTORE_PATH` |
| `storePassword` | `ATVOPT_KEYSTORE_PASSWORD` |
| `keyAlias` | `ATVOPT_KEYSTORE_ALIAS` |
| `keyPassword` | `ATVOPT_KEYSTORE_KEY_PASSWORD` |

A relative `storeFile` resolves against `src-tauri/gen/android/`. If neither source is complete, any
release `assemble*`/`bundle*`/`package*` task **fails** with a message naming the missing values;
debug builds are unaffected. For a deliberate local unsigned release (for example to exercise
`scripts/verify-release-apk.py`), set `ATVOPT_ALLOW_UNSIGNED_RELEASE=1`; never upload that
artifact. A release AAB also fails unless `ATVOPT_DISTRIBUTION=play` is set, because an AAB is the
Play upload format and a non-Play build carries offline key entry. `keystore.properties`, `key.properties`,
`*.jks`, `*.keystore` and `*.p12` are ignored in both `mobile/.gitignore` and
`src-tauri/gen/android/.gitignore`.

**Use Play App Signing.** Enrol the app so Google holds the app signing key and the key above is
only the *upload* key. That makes a lost or compromised upload key recoverable (Play support can
reset it) instead of terminal for the listing. It also lets Play re-sign per-ABI splits from a
single AAB.

## 2. Bump the version

```
mobile/scripts/bump-version.sh 0.2.0
```

That writes `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and the workspace
`Cargo.lock`, then prints the Android `versionCode`.

`tauri android build` regenerates `src-tauri/gen/android/app/tauri.properties` (gitignored) from
`tauri.conf.json`; `app/build.gradle.kts` reads `tauri.android.versionName` and
`tauri.android.versionCode` out of it. `versionName` is the `tauri.conf.json` version verbatim.
`versionCode`, unless overridden, is

```
versionCode = major * 1000000 + minor * 1000 + patch      # 0.1.0 -> 1000
```

Pre-release identifiers are ignored by that formula, so `0.2.0-beta.1` and `0.2.0` both derive
`2000`. Play rejects a re-used `versionCode`, so for anything shipped on a test track set an
explicit code:

```json
"bundle": { "android": { "versionCode": 2001 } }
```

(`bundle.android.autoIncrementVersionCode` is the alternative, but it requires committing
`tauri.properties`, which is currently gitignored. Ceiling is 2,100,000,000.)

## 3. Run the gates

From `v2/`:

```
cargo fmt --all --check
cargo clippy -p atv-optimizer-core -p atv-optimizer-mobile -p tauri-plugin-atv-adb -p tauri-plugin-atv-billing --all-targets -- -D warnings
cargo test -p atv-optimizer-core -p atv-optimizer-mobile
```

From `v2/mobile/`:

```
npm run check     # svelte-check: 0 errors / 0 warnings
npm run build
```

## 4. Regenerate third-party notices

```
mobile/scripts/gen-notices.sh
```

Rewrites `THIRD-PARTY-NOTICES.md` and `src/lib/notices.generated.ts` (the same text as a TS module
for in-app display; it is a few hundred KB, so import it dynamically to keep it in its own chunk).
The Cargo inventory comes from `cargo-about` + `about.toml`; the non-Cargo components (Geist fonts,
Material Symbols, the embedded scrcpy server, the vendored `adb_client` patch, npm runtime
packages) are hand-maintained in `scripts/notices-header.md`.

The script **fails** if any dependency is GPL / LGPL / AGPL. Treat that as a release blocker rather
than something to work around: it is the licence check that keeps the app sellable.

## 5. Build

For the owner-authorized Play rollout, `scripts/build-play-release.py` reads signing inputs from
`~/.config/atv-optimizer/play-upload.json` and the app's real Play Console RSA public key from
`~/.config/atv-optimizer/play-license-key`. Both stay outside Git. It verifies the key parses,
the upload keystore opens, the privacy page is live, source is clean, capacity is available and
the proposed `versionCode` exceeds the operator-confirmed highest code on every track. It
refuses fixture mode and unsigned-release overrides, keeps build jobs at one and sets Play mode.

```sh
python3 scripts/build-play-release.py --version-code 1000 --previous-version-code 0 --preflight-only
python3 scripts/build-play-release.py --version-code 1000 --previous-version-code 0
```

Use `--previous-version-code 0` only when the Console confirms no upload exists. Set
`JAVA_HOME`, `ANDROID_HOME` and `NDK_HOME` first. The default builds all four Android targets;
`--target aarch64` narrows a deliberately arm64-only candidate. The build receipt records source,
targets, artifact hashes, policy hash and public-key/certificate fingerprints; it deliberately
leaves signature/bundletool/APK verification, 16 KiB runtime, Play pre-launch and device/purchase
acceptance open. The command never uploads or installs anything.
`scripts/verify-play-bundle.py` closes the signature, bundletool and APK gates for that output
(CI runs it with the same arguments; see the workflow's Verify step).

### Build-time inputs for a Play build

| Variable | Value | Effect |
| --- | --- | --- |
| `ATVOPT_DISTRIBUTION` | `play` | Play build: offline license-key entry hidden, `activate_license` refused. Unset or anything else = sideload/dev build. |
| `ATVOPT_PLAY_LICENSE_KEY` | Play Console → the app → **Monetize with Play → Monetization setup → Licensing** → "Base64-encoded RSA public key" | Compiled in; verifies every purchase signature. Public, not a secret, but keep it out of Git so a fork can't ship with it by accident. Without it, purchases show "unavailable in this build" and Play never grants Pro. A `play` **release** build without a plausible key fails in `src-tauri/build.rs`. |
| signing (`keystore.properties` or `ATVOPT_KEYSTORE_*`) | the upload key | Required for any release task (see §1). |

Both `ATVOPT_*` billing variables are read by Cargo at compile time (`option_env!`), so export them
in the same shell that runs `tauri android build`; changing either triggers a rebuild of the app
crate.

```
export ATVOPT_DISTRIBUTION=play
export ATVOPT_PLAY_LICENSE_KEY='MIIBIjANBgkqh…'   # one line, from Play Console
npm run tauri android build -- --aab
```

The product ids are constants in `src-tauri/src/play_billing.rs`: `PRO_PRODUCT_ID = "atvopt_pro"`,
the two retired pay-more tiers in `SUPPORT_PRODUCT_IDS` (`atvopt_pro_support_1`,
`atvopt_pro_support_2`; never created in Play, still Pro if owned) and the consumable tips in
`TIP_PRODUCT_IDS` (`atvopt_tip_2`, `atvopt_tip_5`, `atvopt_tip_10`, `atvopt_tip_20`).

Tauri drives Gradle, and the generated `RustPlugin` already defines one product flavor per ABI
(`universal`, `arm64`, `arm`, `x86`, `x86_64`), so per-ABI output needs CLI flags, not Gradle edits.

```
# Play upload artifact — one AAB, all ABIs (runs Gradle bundleUniversalRelease)
ATVOPT_DISTRIBUTION=play ATVOPT_PLAY_LICENSE_KEY=… npm run tauri android build -- --aab

# Per-ABI AABs and APKs
npm run tauri android build -- --aab --apk --split-per-abi

# Sideloadable arm64 APK only (fast; what a real TV-side test needs)
npm run tauri android build -- --apk --target aarch64
```

Outputs land under `src-tauri/gen/android/app/build/outputs/`:

- `apk/universal/release/app-universal-release.apk`
- `apk/arm64/release/app-arm64-release.apk` (with `--split-per-abi`)
- `bundle/universalRelease/app-universal-release.aab`

Confirm the artifact is actually signed before uploading:

```
$ANDROID_HOME/build-tools/36.0.0/apksigner verify --print-certs \
  src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

Verify the AAB signature before uploading (an AAB is a JAR-signed ZIP):

```
jarsigner -verify -verbose -certs \
  src-tauri/gen/android/app/build/outputs/bundle/universalRelease/app-universal-release.aab | tail -5
```

## Telemetry endpoint

Anonymous reports are compiled in only when the build environment sets `ATVOPT_TELEMETRY_URL` to
the owner-operated Worker's `https://` base URL (no trailing path; non-HTTPS URLs other than
loopback are ignored). Without it the app never sends reports or
fetches support tiers, and More shows the setting as unavailable. Set it for the release build:

```bash
ATVOPT_DISTRIBUTION=play ATVOPT_PLAY_LICENSE_KEY=… \
  ATVOPT_TELEMETRY_URL=https://telemetry.example.workers.dev npm run tauri android build -- --aab
```

`option_env!` bakes the value in at compile time, so changing it needs a rebuild of the shared
core (Cargo tracks the variable). Check the Data safety answers against `DATA-INVENTORY.md` before
uploading a build that has it set. Purchase records (order id, token, price, product) are never
included in reports; a Buy attempt reports only its outcome (see `DATA-INVENTORY.md`).

## 6. Owner setup in Play Console for Pro (one time)

**Click-by-click version:** [`PLAY-CONSOLE-WALKTHROUGH.md`](PLAY-CONSOLE-WALKTHROUGH.md) covers the
whole launch in critical-path order: account verification, payments profile, store listing, Data
safety answers, content rating, closed test, promo codes and production access. Its links were
checked against Google's pages on 2026-11-01. Where it differs from the summary below, follow the
walkthrough.

The code is ready for these; none of it can be done from the repo. Order matters: Play only lets
you create the in-app product after an AAB that declares `com.android.vending.BILLING` has been
uploaded to some track.

1. **Upload key.** Create it with §1's `keytool` command, store the `.jks` and both passwords in
   1Password with an offline backup. It is the upload key only.
2. **Create the app** in Play Console with package `com.atvoptimizer.mobile` (permanent after the
   first upload), category Tools, free download with in-app purchases.
3. **Play App Signing.** Accept Google-managed app signing on the first upload (default for new
   apps). Record the app-signing and upload certificate SHA-256 fingerprints from **Protected with
   Play → Play Store protection → Manage Play app signing** in 1Password (new apps get hybrid
   signing, which shows three app-signing fingerprints).
4. **Payments profile.** Manage account → Play apps settings → Monetization settings →
   **Payments profile**: create or link the merchant/payments profile, bank account and tax
   details. Selling the product is blocked until it is verified, which can take days, so start
   it first.
5. **License key.** Monetize with Play → Monetization setup → copy the Base64 RSA public key into
   1Password as `ATVOPT_PLAY_LICENSE_KEY`. It is per-app and never rotates.
6. **First upload.** Build the AAB above (with the key and `ATVOPT_DISTRIBUTION=play`), choose a
   new `versionCode` (§2), upload it to **Internal testing**.
7. **Product.** Monetize with Play → Products → **One-time products** → create product id
   **`atvopt_pro`** (exactly; it is permanent), name "ATV Optimizer Pro", one purchase option, buy
   (not rent), US price **$4.99** and let Play derive other countries' prices. Activate it. The app
   shows Play's localized price, never a hard-coded one. Then create the four **tips** the same
   way (multi-quantity off). Play has no consumable switch: they are consumable because the app
   consumes each verified tip, which lets it be bought again. `atvopt_tip_2` at **$2**, `atvopt_tip_5`
   at **$5**, `atvopt_tip_10` at **$10** and `atvopt_tip_20` at **$20**. A tip unlocks nothing,
   so its name and description must not promise anything. Don't create the retired **Support me**
   tiers (`atvopt_pro_support_1`, `atvopt_pro_support_2`); the app still counts the ids as Pro, so
   never reuse them. See
   [`PLAY-CONSOLE-WALKTHROUGH.md`](PLAY-CONSOLE-WALKTHROUGH.md) §3.3.
8. **License testers.** Settings → **License testing**: add the Google accounts of everyone testing
   purchases: the owner and closed-track testers who will try the purchase flow, so they can
   test-purchase Pro without being charged. Leave Ko-fi supporters who get a promo code (step 10)
   off this list, so their redemption is a normal, permanent purchase. License testers' purchases
   use test instruments ("Test instrument, always approves", "Slow test card, approves after a few
   minutes" for PENDING, "…always declines" for errors) and are never charged. Set the license
   response to RESPOND_NORMALLY.
9. **Closed testing track (done).** The developer account is personal and recently created, so
   Google required a closed test (12 testers opted in for 14 consecutive days) before production
   access. It ran on `alpha` with the `atv-optimizer-testers` Google Group; production access
   was applied for on 2026-12-07 and granted on 2026-12-08. The track stays: every tag still releases to it first (see
   [Production releases](#production-releases)).
10. **Ko-fi supporters get Pro free.** Monetize with Play → **Promo codes** → Create promo code
    for `atvopt_pro` (at most 500 codes per quarter) and send each past Ko-fi supporter one
    code. A redeemed code arrives as a normal purchase (no order id) and goes through the same verification
    and restore. It works the same on a production or a closed-track install.
    No separate key, APK or bypass. Keep the supporter list and codes out of this repo.

### Purchase test script (license tester, closed or internal track build installed from Play)

`atvopt_pro` is non-consumable, so an account that owns it gets "already owned" instead of a new
payment sheet. Run the cases **in this order on one license-tester account**; each starts from
the state the previous one leaves. To rerun a case that needs Free, first refund the test order
with the entitlement removed (Order management) and reopen the app. Prove acknowledgment in Order
management plus a relaunch, not by waiting inside the app. See
[`PLAY-CONSOLE-WALKTHROUGH.md`](PLAY-CONSOLE-WALKTHROUGH.md) §4.3.

Starting state: Free (the account doesn't own `atvopt_pro`).

1. Fresh install, Free: More shows Play's price in local currency; Optimize shows the lock card
   with no "Already have a key?" link.
2. Cancel the sheet: no message, still Free. Buy with "always declines": an error, still Free.
3. Buy with "Slow test card, approves after a few minutes": "Purchase pending" and still Free;
   after it completes, returning to the app unlocks Pro. **Now owned.**
4. Acknowledgment: 5 minutes later Order management shows the order still charged, not refunded
   (unacknowledged tester purchases are refunded after 3 minutes); force-stop and relaunch, still
   Pro, and More shows "Source: Google Play purchase".
5. Uninstall/reinstall, or a second phone on the same account: Restore purchases (or just launch)
   restores Pro without charging.
6. Airplane mode while owned: Pro stays (up to 7 days offline); then Free until Play is reachable.
7. Refund the order with "Remove entitlement" in Order management, reopen the app: back to Free;
   More → Emergency recovery and Apps → re-enable still work. **Now Free.**
8. Buy with "always approves": Pro unlocks at once; repeat the step 4 acknowledgment check.
9. Tip, while owning Pro: More → Licensing → **Leave a tip** lists the tip prices in local
   currency. Tap one and pay with "always approves": a one-line thank-you, Pro and its source
   unchanged. 5 minutes later Order management shows the tip still charged (consumed, so not
   refunded). Tip the same amount again: a new sheet opens (no "already owned"). Pay a tip with
   the slow test card: "pending", then it finishes on its own after returning to the app. Free
   accounts and sideload builds show no tip link.
10. Promo code, on an account that doesn't own Pro (a supporter account that isn't a license
   tester, or this one after another refund as in step 7): redeem in the Play Store app, then open
   the app: Pro unlocks.

## 7. Upload

1. Play Console → Internal testing → create release → upload the AAB.
2. Check the pre-launch report; `minSdk` is 24 and `targetSdk` 36.
3. Complete Data safety from the verified final artifact, actual data inventory and owner-approved
   disclosures; see `DATA-INVENTORY.md` and [Change the Data safety
   declaration](#change-the-data-safety-declaration). Do not reuse preset
   LAN-only/no-backend/no-analytics answers. Include user-initiated external navigation and review
   the resolved SDK graph.
4. Promote a build to production only after a real device has exercised it end to end; see
   [Production releases](#production-releases).

## Publish the store listing

`v2/mobile/store-listing/` (`listing.json`, `icon.png`, `feature-graphic.png`, `screenshots/`) is
the source of the en-US store page. `play-publish.py listing` compares it with Play and applies it.
The local credential is `~/.config/atv-optimizer/play-service-account.json`; its service account
needs the Play Console permission to edit the store listing (Users and permissions → the account →
App permissions → Store presence: "Edit store listing, pricing & distribution").

```bash
# Read-only: opens an edit, prints what differs (or "in sync"), discards the edit.
python3 v2/mobile/scripts/play-publish.py listing diff \
  --service-account ~/.config/atv-optimizer/play-service-account.json

# Applies only what differs, in one edit, then commits it.
python3 v2/mobile/scripts/play-publish.py listing publish \
  --service-account ~/.config/atv-optimizer/play-service-account.json \
  --confirm com.atvoptimizer.mobile
```

Always run `diff` first and read it. Before it sends anything, `publish` checks text lengths
(title ≤ 30, short description ≤ 80, full description ≤ 4000 characters), that every file exists
and has a PNG signature, 2-8 phone screenshots with sides of 320-3840 px at most 2.3:1, a 512×512
icon and a 1024×500 feature graphic. Alpha and bit depth are checked by `npm run store-assets`
and by Play at upload, where a rejection discards the edit. It refuses unless `--confirm` is the
package name, updates the text (keeping any promo video) only if it changed, and replaces an image
type (all its images, in `listing.json` order) only if any of them changed. Any failure discards
the edit, so nothing is half-applied. After the commit it re-reads Play through a fresh edit and
fails if the text or any image SHA-256 still differs; that failure means the commit succeeded and
only the re-read disagreed. If the commit request itself fails, its outcome is unknown: run `diff`
before publishing again. The images API carries no alt text, so after a publish that replaces
screenshots, add or re-check each one's alt text from `listing.json` in Play Console. A committed
listing change goes through Google's review before the public page shows it. Like every commit,
`listing publish` refuses while something else is in review
([While Google is reviewing a change](#while-google-is-reviewing-a-change)).

## Change the Data safety declaration

`v2/mobile/store-listing/data-safety.csv` is the whole Data safety declaration, in Play Console's
own CSV format (one row per answer: question id, response id, value, answer requirement, label).
`play-data-safety.py` checks it and sends it over the Play Developer API (`POST
applications/com.atvoptimizer.mobile/dataSafety`), so no Play Console step is needed. Play
replaces the whole declaration with the file, so it must hold every answer, not just the change.
[`PLAY-CONSOLE-WALKTHROUGH.md`](PLAY-CONSOLE-WALKTHROUGH.md) §2.2a explains each answer and
[`DATA-INVENTORY.md`](DATA-INVENTORY.md) is the source of truth for what the app sends.

To change it, edit the value column of the rows that change (`true`, `false` or empty; take
ids only from a Play Console export or the existing rows, never invent them), update §2.2a and
`DATA-INVENTORY.md` in the same PR, then:

```bash
# Check only: validates the file and prints every answer; sends nothing.
python3 v2/mobile/scripts/play-data-safety.py

# Send it to Play.
python3 v2/mobile/scripts/play-data-safety.py --apply \
  --service-account ~/.config/atv-optimizer/play-service-account.json
```

The check refuses a row that isn't on the form (the script lists every question and response id
of Play's 2026 export; take new ids from a fresh export when Google changes the form), a missing
row, a changed answer requirement, a value other than `true`, `false` or empty, and answers that
contradict each other: a usage answer for an undeclared data type, a declared type that is neither
collected nor shared or has no required/optional answer, purposes that don't match collected or
shared, more than one answer to a single-choice question, "collects data" disagreeing with the
declared types, or a follow-up left blank (encryption, account deletion URL, an "Other"
description). CI runs the check
(`mobile-release-preflight.yml`). After `--apply`, read the public page
(<https://play.google.com/store/apps/datasafety?id=com.atvoptimizer.mobile>); it can lag. On
2026-12-16 Play accepted the file with an empty response, the existing service account was
enough, and nothing entered Google's review (a commit with `ERROR_IF_IN_REVIEW` right after
succeeded), so `mobile-internal` pushes were not blocked. If a later change does go into review,
see [While Google is reviewing a change](#while-google-is-reviewing-a-change).

## Testing-candidate gates

This is a preparation checklist, not approval to create credentials, upload or install a build.
No purchase, trial or pricing policy is selected. Release polish takes priority over new features.

- [ ] Record exact commit, lockfiles, SDK/NDK/JDK versions and selected ABIs.
- [ ] Run host Rust fmt/clippy/tests, mobile `npm test`, check and build. Host CI is not an Android build.
- [ ] Resolve and review the Android release runtime dependency graph and its notices (see
      `ANDROID-DEPENDENCIES.md`); notices for declaration sites are not a complete resolved graph.
- [ ] Confirm signing-key ownership and durable custody through the owner. Do not generate keys
      merely to make a build pass. Existing Gradle config can emit an unsigned release when absent.
- [ ] Choose a new, never-uploaded `versionCode` across all tracks and build the candidate locally.
- [ ] Verify the APK with `python3 scripts/verify-release-apk.py candidate.apk`, using SDK tool
      paths via `--apksigner`, `--zipalign`, `--apkanalyzer` as needed. All missing tools, signature,
      debug-certificate/debuggable, package-id, target/version, ZIP and architecture-aware native ELF alignment failures
      reject the artifact. ELF load segments require 16 KB alignment for arm64-v8a/x86_64;
      valid 4 KB armeabi-v7a/x86 libraries are accepted, with ABI/header consistency checked.
      The receipt certifies ELF LOAD alignment only, not full ELF/16 KB compatibility. It does
      not validate GNU_RELRO layout or overlap; retain those checks (including NDK r27-and-earlier
      hazards) and actual 16 KB runtime validation as separate gates. It never signs, installs or uploads. A successful check does not prove
      the signing fingerprint is the owner's, or that the versionCode exceeds Play's latest value.
- [ ] For Play, separately verify the AAB signature, bundletool output and generated APKs, then
      Play's pre-launch report. The APK checker deliberately does not accept AABs.
- [ ] Check the new bundle's DEX size and optimization in App Bundle Explorer. Launch the
      optimized app and exercise discovery, native document selection and billing. Check that
      system bars, cutouts and the keyboard leave controls reachable on Android 14 and earlier
      and on Android 15 and later.
- [ ] Run on an Android 16 KB page-size environment; static alignment checks are not runtime tests.
- [ ] Perform the physical matrix in `PAIRING-PLAN.md` and `LIFECYCLE-EVIDENCE.md`: Shield legacy
      debugging; fresh Google TV code pairing; wrong code; rotated port; replaced endpoint;
      denied/unavailable discovery; reconnect; Home/background/Back/Recents; recreation/process
      death; fresh install and upgrade; restore/undo; free and legitimately licensed Pro behavior.
      Preserve #93 and #105 until their actual acceptance evidence exists.
- [ ] Review release disclosures, risk copy, accessibility, support contact and listing assets.
      `DATA-INVENTORY.md` is a code-grounded draft, not a published privacy policy.
- [ ] Owner completes §6 (payments profile, `atvopt_pro`, license testers) and the purchase test
      script passes on a Play-installed build. There is no trial. Offline key entry is not offered
      in Play builds. Listing and paywall copy may promise only what is true: one-time purchase,
      no subscription, and "re-enabling apps and emergency recovery are always free". Do not
      promise free undo of settings, Home app or snapshots (tracked as unbuilt in #459).
- [ ] Check the account's current Play Console requirements and warnings before a production
      promotion (production access was granted on 2026-12-08); none are verified here.

### Implemented, not fully physically validated

Android 11+ SPAKE2 code pairing is implemented in `src-tauri/src/wireless_adb.rs` and the vendored
transport. Signed Ed25519 offline licensing, persistence and debug-only development keys are
implemented; see `LICENSING.md`. Neither implementation establishes current phone/TV end-to-end readiness.

### Still missing or unresolved

SAF import/export, verified signed APK/AAB evidence, complete resolved
Android dependency notices (now including the Play Billing Library) and privacy/store disclosures
remain open. Play billing v1 is implemented but has not run against a real Play account.
The `mobile-release-preflight.yml` workflow unit-tests the release scripts with synthetic artifacts and
mocked SDK/Play responses. `mobile-play-release.yml` builds, signs, verifies and uploads (see
[Automated release (CI)](#automated-release-ci)); neither validates the native Android transport.

### Current external requirements to verify at submission

The configuration targets API 36 (the mobile requirement effective August 31, 2026), with minSdk24.
Check current rules again before submission:

- https://support.google.com/googleplay/android-developer/answer/11926878
- https://developer.android.com/guide/practices/page-sizes
- https://developer.android.com/google/play/billing/integrate
- https://support.google.com/googleplay/android-developer/answer/9858738
- https://support.google.com/googleplay/android-developer/answer/10144311

For local-network access, SDK36 and SDK37 have different requirements; do not add/request a
future permission speculatively: https://developer.android.com/privacy-and-security/local-network-permission

## Open issues to recheck before a candidate

Re-read the tracker before cutting a candidate; close an issue only after its actual acceptance
evidence is reviewed.

| Issue | Release disposition / exact remaining evidence |
|---|---|
| [#93 Saved-TV discovery/reconnect](https://github.com/bryanroscoe/shield_optimizer/issues/93) | Physical gate: Shield without mDNS, rotated Google TV port, changed address, cached identity/name isolation and honest reconnect results. Browser coverage does not close this. |
| [#105 Restart/lifecycle report](https://github.com/bryanroscoe/shield_optimizer/issues/105) | Physical gate: distinguish Home/background, Back, Recents, recreation and process death. Do not claim restored live state or replay mutations from browser reconstruction. |
| [#123 Glance/Daydream](https://github.com/bryanroscoe/shield_optimizer/issues/123) | Current screensaver controls are not proof that the reporter's server-delivered Glance variant is covered. Obtain exact package/device behavior and reporter confirmation; retain vendor restore/reconnect tests. |
| [#161 Launcher sources/default](https://github.com/bryanroscoe/shield_optimizer/issues/161) | Desktop shows source-site links for installed and current-default launchers, and mobile parity includes them. Confirm the requested case and release availability; do not reimplement or auto-close. |
| [#162 Logcat](https://github.com/bryanroscoe/shield_optimizer/issues/162) | Desktop has a read-only Logs tab; mobile does not expose it. Confirm the requested filtering/live-display acceptance and release availability; it is not a reason to add mobile features before release. |

## Promote an already tested candidate without rebuilding

`Promote verified mobile candidate` (`mobile-play-promote.yml`) is a manual, Internal-only
handoff from the existing signed-build and 16 KB runtime workflows. It never compiles, signs,
changes runner permissions, or uploads to production. It reuses the existing `google-play`
environment and service account; no additional credentials are needed.

1. Run `Mobile Play release` in `build` mode on the selected merged source and retain its
   successful run ID and exact APK/AAB hashes. Its native build/signature checks must pass.
2. Require the exact source's main `v2 Tests` run, including all six substantive jobs and its
   aggregate verdict. A PR merge-ref test or a skipped job is not the exact main-source gate.
3. Run `Mobile 16 KB runtime QA` on that retained APK; inspect the successful receipt for
   the same source, artifact, version and byte hashes. Any permission opt-in still requires
   separate approval for the concrete runtime job; promotion never supplies that approval.
4. Dispatch `Promote verified mobile candidate` on main with `build_run_id`, `source_sha`,
   `apk_sha256`, `aab_sha256`, `runtime_run_id` and `ci_run_id`. Choose `draft` (the default)
   to leave an Internal draft or `completed` only when rollout to existing Internal testers
   is authorized. This workflow has no arbitrary track input.

The promotion rejects missing/expired/ambiguous artifacts, foreign or unsuccessful runs,
non-main source/QA revisions, incomplete current-attempt CI jobs, mismatched receipts/hashes,
and a certificate different from the configured upload certificate. The explicit AAB hash
is checked again inside the uploader before opening a Play edit. The uploader rechecks Play's
highest versionCode, requires Google's returned bundle hash to match, validates, then commits.
The release concurrency group is shared with the existing build/publish workflow, so those
jobs cannot race one another. External Console edits can still conflict; do not retry an
uncertain upload/commit until Play's actual state is checked. A code already accepted by Play
cannot be reused. No workflow retries publication automatically.

Promotion records source/QA/CI identities, qualified-byte hashes and the actual upload receipt
for 30 days. A draft is not a rollout, and a committed rollout can still take time to appear
on the phone. Verify Console and the enrolled account's Store view before saying Update is
available. This path establishes automated candidate gates, not physical phone/TV, ARM64,
Play-generated split, billing or pre-launch acceptance; those requirements remain separate.
