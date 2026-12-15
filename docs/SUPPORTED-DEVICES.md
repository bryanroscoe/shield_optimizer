# Supported devices

ATV Optimizer shows each connected TV's support status next to its name. Support tiers are **informational only** — they never weaken the do-not-disable list, Home guard or safety checks, and re-enabling apps and **Emergency recovery** stay available on every device.

> Snapshot from the weekly [Device support report (#273)](https://github.com/bryanroscoe/shield_optimizer/issues/273), updated **2026-12-01** against [`v2/crates/core/data/device-support.json`](../v2/crates/core/data/device-support.json) (407 observed TV models). Install counts use random installation IDs, so they are approximate.

## What each status means

| Glyph | Status | What it means |
|---|---|---|
| ● | **Fully supported** | Hardware-tested directly by the developer using [`DEVICE-TEST-SCRIPT.md`](DEVICE-TEST-SCRIPT.md). |
| ◐ | **Beta** | Assigned from real community reports; actions mostly succeed, though firmware behavior varies. |
| ○ | **Not verified** | No matching rule yet, or the TV did not report its model. May still connect and work over compatible Wi-Fi ADB. |
| ✕ | **Not supported** | Confirmed platform restriction (such as Amazon Fire OS blocking some system-app and stock-launcher changes). |

*(There are currently no models assigned to the intermediate `Supported` tier — models move from `Beta` to `Supported` through the criteria in [`DEVICE-SUPPORT.md`](DEVICE-SUPPORT.md).)*

## Assigned tiers (2026-12-01 snapshot)

### ● Fully supported

| Device | Codename | Installs | Action success |
|---|---|---:|---:|
| **NVIDIA SHIELD TV Pro (2019)** | `mdarcy` | 629 | 97.4% |
| **NVIDIA SHIELD TV (2017)** | `darcy` | 153 | 97.8% |
| **NVIDIA SHIELD TV (2019 Tube)** | `sif` | 84 | 98.6% |
| **NVIDIA SHIELD TV (2015)** | `foster` | 45 | 92.2% |

### ◐ Beta — strong community results

| Device | Codename | Installs | Action success |
|---|---|---:|---:|
| **Google TV Streamer (2024)** | `kirkwood` | 58 | 96.9% |
| **onn. 4K Pro Streaming Device** | `jarvis2` | 43 | 100% |
| **Chromecast with Google TV (4K)** | `sabrina` | 40 | 98.2% |
| **TCL Smart TV Pro** | `G08` | 39 | 100% |
| **Xiaomi Mi TV** (`MiTV-AFMU0`) | `twilight` | 33 | 100% |
| **onn. Streaming Device 4K Pro** | `SNA` | 29 | 97.4% |
| **onn. 4K Streaming Box** | `YOC` | 19 | 100% |
| **Xiaomi Mi TV** (`MiTV-AESP0`) | `aquaman` | 15 | 100% |
| **SEI Robotics Box R 4K Plus** | `YYJ` | 15 | 94.3% |
| **Xiaomi Mi TV** (`MiTV-MOOQ1`) | `tarzan` | 13 | 100% |
| **TCL Smart TV / Smart TV Pro** | `G10` | 22 | 100% |
| **Xiaomi Mi TV** (`MiTV-AYFR0`) | `soul` | 9 | 92.7% |
| **Xiaomi Mi TV** (`MiTV-MOOQ0`) | `croods` | 6 | 100% |
| **Google W2** | `p281` | 5 | 100% |

### ◐ Beta — mixed results, under review

These models currently match a Beta rule in `device-support.json`, but #273 flagged elevated `unknown` error rates or lower success rates that are still under owner review:

- **Xiaomi Mi Box** (`MIBOX4` / `oneday`, `MIBOX3` / `once`)
- **Sony BRAVIA** (`BRAVIA_ATV3_4K`, `BRAVIA_VH1`)
- **TCL** (`BeyondTV4`, `G05`, `G07`, `UnionTV`)

### ○ Reported by users — not yet rated (`Not verified`)

The app currently displays **Not verified** for these models because they do not yet have rules in `device-support.json`, though community telemetry shows them working:

| Device | Codename | Installs | Action success |
|---|---|---:|---:|
| **Chromecast with Google TV (HD)** | `boreal` | 12 | 90.3% |
| **onn. 4K Plus Streaming** | `coffey` | 10 | 95.2% |
| **Xiaomi Mi TV** (`MiTV-AFKR0`) | `jaws` | 10 | 85.7% |
| **Sony BRAVIA 4K VH2** | `BRAVIA_VH2` | 10 | 82.6% |
| **Sony BRAVIA 4K UR3** | `BRAVIA_UR3` | 8 | 100% |
| **Haier Android TV FF Pro** | `daan` | 7 | 91.2% |
| **onn. 4K Streaming Device** | `wayne` | 6 | 100% |
| **Changhong AI PONT** | `ikebukuro` | 6 | 97.0% |
| **Hisense SmartTV 4K FFM** | `hengshan` | 5 | 100% |

### ✕ Not supported

- **Amazon Fire TV** (`AFT*` models) — Fire OS blocks some changes (`com.amazon.tv.launcher` and core Fire OS system packages stay on ATV Optimizer's protected list). For launcher switching, ATV Optimizer leaves Amazon's launcher enabled, verifies picked launcher APKs against pinned signing certificates before sideloading, and enables the launcher's own accessibility service only at the user's request (currently Projectivy Launcher). This flow has not yet been tested on Fire TV hardware, so the tier remains **Not supported** until hardware evidence is collected. Newer Fire TVs running Vega OS aren't Android and can't be reached over ADB.

## Help us rate your TV

Keeping [anonymous device & error reports](../README.md#privacy) enabled sends your TV's make, model, codename, Android version and action outcomes (never your IP, serial number, TV name or app list) so more models can be rated accurately in the weekly report. Maintainer tier-change criteria live in [`DEVICE-SUPPORT.md`](DEVICE-SUPPORT.md).
