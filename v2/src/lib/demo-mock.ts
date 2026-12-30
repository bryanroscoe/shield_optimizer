// Demo fixture layer for screenshots and offline UI work.
//
// When the app runs with VITE_DEMO=1 there is no Tauri host, so
// `@tauri-apps/api`'s `invoke()` (which reads `window.__TAURI_INTERNALS__`)
// has nothing to talk to. This module installs a stand-in that answers every
// command with realistic data for one fictional-but-faithful Nvidia Shield —
// real package names, real launcher catalog, the real merged app list — so
// the screenshot pipeline (and any browser-only dev session) renders every
// screen without a device attached.
//
// It is wired in `+layout.ts` behind the VITE_DEMO flag and never ships in a
// real build.

import demoApps from "./demo-apps.json";
import safetySource from "../../crates/core/src/engine/safety.rs?raw";
import { rustSafetyConst, rustSafetyTable } from "./rust-safety-tables";
import { DEMO_SCREEN_PNG } from "./demo-screen";
import pkg from "../../package.json";
import type {
  AdbEngine,
  AdbEngineStatus,
  AppEntry,
  ApplyResult,
  BackgroundRestrictionLevel,
  BackgroundRestrictionMode,
  BackgroundRestrictionState,
  CrashDigest,
  Device,
  DisabledSystemUpdate,
  HealthReport,
  LauncherStatus,
  MediaCapabilities,
  NetworkCheckReport,
  OptimizePlan,
  OptimizePlanItem,
  PerformanceTuningAction,
  RecentBackgroundApp,
  ReclaimUpdatesResult,
  SnapshotApplyPlan,
  SnapshotDriftReport,
  SnapshotFile,
  SnapshotRestoreSelection,
  StopAdbOnQuit,
  TrimCachesResult,
  TrimMemoryResult,
  TweaksState,
} from "./types";

const SERIAL = "192.168.1.42:5555";

const device: Device = {
  id: 1,
  serial: SERIAL,
  name: "NVIDIA SHIELD Android TV",
  model: "SHIELD Android TV (2019 Pro)",
  device_type: "shield",
  tv_evidence: "tv",
  status: "device",
  connection: "network",
  properties: {
    friendly_name: "NVIDIA SHIELD Android TV",
    brand: "NVIDIA",
    model: "SHIELD Android TV",
    device_codename: "mdarcy",
    manufacturer: "NVIDIA",
    android_release: "11",
    sdk_level: "30",
    build_id: "PPR1.180610.011",
    board_platform: "tegra",
    characteristics: "tv",
    // Shaped like a real ro.serialno so the Profile row renders at a realistic
    // width in the generated screenshots.
    serial_number: "0323220012345",
    leanback: true,
    product: "mdarcy",
  },
  support: {
    tier: "fully_supported",
    note: "NVIDIA SHIELD is the device this app is built and tested on.",
  },
};

/// A box that never said what it is. `ro.build.characteristics` reads
/// `nosdcard` and `pm has-feature` gave no answer, which is exactly what the
/// Xiaomi TV Box S in #120 reports. Unreadable is not "not a TV": it is
/// openable, and labelled UNCONFIRMED TV.
const unconfirmedDevice: Device = {
  id: 2,
  serial: "192.168.1.77:5555",
  name: "Living Room Box",
  model: "MiBOX4",
  device_type: "unknown",
  tv_evidence: "unknown",
  status: "device",
  connection: "network",
  properties: {
    friendly_name: "Living Room Box",
    brand: "Xiaomi",
    model: "MiBOX4",
    device_codename: "cezanne",
    manufacturer: "Xiaomi",
    android_release: "12",
    sdk_level: "31",
    build_id: "STTE.240115.001",
    board_platform: "amlogic",
    characteristics: "nosdcard",
    serial_number: "9AB4C21D7E03",
    leanback: null,
    product: "cezanne",
  },
  // No rule matches a Xiaomi box, so it claims nothing.
  support: { tier: "unknown", note: null },
};

/// A cabled device. Forget is `adb disconnect`, which has nothing to do on
/// USB, so this row must never offer it.
const usbDevice: Device = {
  id: 3,
  serial: "0323220054321",
  name: "Workshop Shield",
  model: "Shield TV (2019 Tube)",
  device_type: "shield",
  tv_evidence: "tv",
  status: "device",
  connection: "usb",
  properties: {
    friendly_name: "Workshop Shield",
    brand: "NVIDIA",
    model: "SHIELD Android TV",
    device_codename: "sif",
    manufacturer: "NVIDIA",
    android_release: "11",
    sdk_level: "30",
    build_id: "PPR1.180610.011",
    board_platform: "tegra",
    characteristics: "tv",
    serial_number: "0323220054321",
    leanback: true,
    product: "sif",
  },
  support: {
    tier: "fully_supported",
    note: "NVIDIA SHIELD is the device this app is built and tested on.",
  },
};

/// A device that positively said it is not a TV: a phone characteristic and
/// no leanback feature. Listed, labelled, and only opened after "Open anyway"
/// (#120). Behind the `notTv` demo flag so the gallery is unchanged.
const phoneDevice: Device = {
  id: 4,
  serial: "192.168.1.88:37015",
  name: "Pixel Tablet",
  model: "Pixel Tablet",
  device_type: "unknown",
  tv_evidence: "not_tv",
  status: "device",
  connection: "network",
  properties: {
    friendly_name: "Pixel Tablet",
    brand: "google",
    model: "Pixel Tablet",
    device_codename: "tangorpro",
    manufacturer: "Google",
    android_release: "15",
    sdk_level: "35",
    build_id: "AP4A.250105.002",
    board_platform: "gs201",
    characteristics: "nosdcard,tablet",
    serial_number: "3A171FDJH00ZX4",
    leanback: false,
    product: "tangorpro",
  },
  support: { tier: "unknown", note: null },
};

/// A Fire TV Stick: Fire OS blocks the changes the app makes, so it is
/// `not_supported`. Behind the `fireTv` demo flag so the gallery is unchanged.
const fireTvDevice: Device = {
  id: 5,
  serial: "192.168.1.91:5555",
  name: "Fire TV Stick",
  model: "AFTKA",
  device_type: "google_tv",
  tv_evidence: "tv",
  status: "device",
  connection: "network",
  properties: {
    friendly_name: "Fire TV Stick",
    brand: "Amazon",
    model: "AFTKA",
    device_codename: "kara",
    manufacturer: "Amazon",
    android_release: "9",
    sdk_level: "28",
    build_id: "PS7633",
    board_platform: "mt8696",
    characteristics: "tv",
    serial_number: "G4N1AB12345678CD",
    leanback: true,
    product: "kara",
    build_version_name: "Fire OS 8.1.8.5 (RS8185.3891N)",
  },
  support: {
    tier: "not_supported",
    note: "Fire OS blocks some changes, including disabling Amazon's launcher.",
  },
};

/// Opt-in demo switches, set from a test's init script. Off by default so the
/// generated gallery keeps showing the ordinary state of the app.
function demoValue(name: string): string | null {
  try {
    return localStorage.getItem(`shieldopt.demo.${name}`);
  } catch {
    return null;
  }
}

function demoFlag(name: string): boolean {
  try {
    return localStorage.getItem(`shieldopt.demo.${name}`) === "1";
  } catch {
    return false;
  }
}

/// A TV that hasn't allowed this computer: `approvalTv` adds it, and
/// `approvalAutoAllow` makes it choose Allow 4 seconds after it is asked, so
/// the approval dialog can be seen waiting and then closing by itself. Other
/// flags vary how the request ends (see `approvalDemoFlags`).
const APPROVAL_TV = "192.168.1.88:5555";
/// The key the TV's row keeps when its approved transport is folded into
/// another row by hardware id (`approvalMerges`).
const APPROVAL_TV_MERGED = "192.168.1.88:40001";
type ApprovalDemoState = "not_allowed" | "asked" | "allowing" | "allowed";
const approvalDemo: {
  state: ApprovalDemoState;
  allowAt: number | null;
  listedAt: number | null;
  refuseAt: number | null;
  lateAllowAt: number | null;
  requests: number;
  scanned: boolean;
} = { state: "not_allowed", allowAt: null, listedAt: null, refuseAt: null, lateAllowAt: null, requests: 0, scanned: false };
/// - `approvalGap`: after Allow the prompt is gone 3 seconds before the TV is
///   listed (the request is still open meanwhile).
/// - `approvalMerges`: once allowed, the TV is listed under another key.
/// - `approvalRefuses`: the request ends without Allow 2 seconds after it
///   asks; `approvalLateAllow` then lists the TV as allowed 3 seconds later.
/// - `approvalUnreachable`: every request fails after 1.2 seconds.
/// - `approvalFirstRequestFails`: the first request fails after 1.5 seconds.
/// - `approvalTvAfterScan`: the TV is listed only once Scan LAN ran.
/// - `transportStateFails` / `transportStateSlow`: the cheap per-transport
///   read used while platform-tools waits fails, or takes 3 seconds.
function approvalState(): ApprovalDemoState {
  const now = Date.now();
  if (approvalDemo.state === "asked" && approvalDemo.allowAt !== null && now >= approvalDemo.allowAt) {
    approvalDemo.state = demoFlag("approvalGap") ? "allowing" : "allowed";
    approvalDemo.listedAt = approvalDemo.allowAt + 3000;
  }
  if (approvalDemo.state === "allowing" && approvalDemo.listedAt !== null && now >= approvalDemo.listedAt) {
    approvalDemo.state = "allowed";
  }
  if (approvalDemo.state === "asked" && approvalDemo.refuseAt !== null && now >= approvalDemo.refuseAt) {
    approvalDemo.state = "not_allowed";
    approvalDemo.lateAllowAt = demoFlag("approvalLateAllow") ? approvalDemo.refuseAt + 3000 : null;
    approvalDemo.refuseAt = null;
  }
  if (approvalDemo.state === "not_allowed" && approvalDemo.lateAllowAt !== null && now >= approvalDemo.lateAllowAt) {
    approvalDemo.state = "allowed";
  }
  return approvalDemo.state;
}
function askApprovalTv() {
  const now = Date.now();
  approvalDemo.state = "asked";
  approvalDemo.allowAt = demoFlag("approvalAutoAllow") ? now + 4000 : null;
  approvalDemo.refuseAt = demoFlag("approvalRefuses") ? now + 2000 : null;
  approvalDemo.lateAllowAt = null;
}
function endApprovalWait() {
  if (approvalState() === "asked") approvalDemo.state = "not_allowed";
  approvalDemo.allowAt = null;
  approvalDemo.refuseAt = null;
}
function approvalTvListed(): boolean {
  return demoFlag("approvalTv") && (!demoFlag("approvalTvAfterScan") || approvalDemo.scanned);
}
function approvalTvRow(): Device {
  if (approvalState() === "allowed") {
    const serial = demoFlag("approvalMerges") ? APPROVAL_TV_MERGED : APPROVAL_TV;
    return { ...device, id: 9, serial, name: "Bedroom TV", model: "SHIELD Android TV (2019 Tube)" };
  }
  return {
    id: 9, serial: APPROVAL_TV, name: "Bedroom TV", model: "", device_type: "unknown",
    tv_evidence: "unknown", status: "unauthorized", connection: "network", properties: null,
    support: { tier: "unknown", note: null },
  };
}
function demoDelay<T>(ms: number, run: () => T): Promise<T> {
  return new Promise((resolve, reject) => setTimeout(() => {
    try {
      resolve(run());
    } catch (e) {
      reject(e);
    }
  }, ms));
}

/// A saved TV that sleeps (#411): the Xiaomi box in that report drops off the
/// network while asleep, so a scan never finds it. It is saved, the launch
/// dial gets no answer, and it answers a Connect only once the
/// `savedBoxAwake` flag says it has been woken, or a few seconds after
/// Connect sent it a wake packet (so the retry after the wake is what lands).
const SAVED_BOX_ADDRESS = "192.168.1.64:5555";
const savedBoxDevice: Device = {
  id: 6,
  serial: SAVED_BOX_ADDRESS,
  name: "Bedroom Xiaomi Box",
  model: "MiTV-AFKR0",
  device_type: "google_tv",
  tv_evidence: "tv",
  status: "device",
  connection: "network",
  properties: {
    friendly_name: "Bedroom Xiaomi Box",
    brand: "Xiaomi",
    model: "MiTV-AFKR0",
    device_codename: "patrick",
    manufacturer: "Xiaomi",
    android_release: "12",
    sdk_level: "31",
    build_id: "STT2.230410.001",
    board_platform: "amlogic",
    characteristics: "tv",
    serial_number: "XMS3B0042A",
    leanback: true,
    product: "patrick",
  },
  support: { tier: "unknown", note: null },
};
let savedBoxConnected = false;
const SAVED_BOX_MAC = "a4:5e:60:1d:42:0a";
/// When a wake packet sent to the box has it answering, as `Date.now()`.
let savedBoxWokenAt: number | null = null;
const savedBoxAwake = () => demoFlag("savedBoxAwake") || (savedBoxWokenAt !== null && Date.now() >= savedBoxWokenAt);

/// The saved-devices list the demo starts with: the Shield (online), the
/// sleeping Xiaomi box (didn't answer) and the Living Room Box, which was
/// unsaved and so stays under "Other devices". `noSavedDevices` starts
/// empty, as does `noDevices`; an existing list (a test's own) is left alone.
function seedSavedDevices() {
  try {
    const key = "shieldopt.savedDevices.v1";
    if (demoFlag("noSavedDevices") || demoFlag("noDevices") || localStorage.getItem(key) !== null) return;
    const ago = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();
    localStorage.setItem(key, JSON.stringify({
      devices: [
        {
          hardwareId: "0323220012345",
          address: SERIAL,
          name: device.name,
          model: device.model,
          manufacturer: "NVIDIA",
          deviceType: "shield",
          mac: "00:04:4b:8c:21:5e",
          lastConnected: ago(20),
        },
        {
          hardwareId: "XMS3B0042A",
          address: SAVED_BOX_ADDRESS,
          name: savedBoxDevice.name,
          model: savedBoxDevice.model,
          manufacturer: "Xiaomi",
          deviceType: "google_tv",
          mac: SAVED_BOX_MAC,
          lastConnected: ago(50),
        },
      ],
      unsaved: ["9AB4C21D7E03"],
    }));
  } catch {
    /* storage blocked: the demo simply starts with nothing saved */
  }
}

const DEMO_MACS: Record<string, string> = {
  "0323220012345": "00:04:4b:8c:21:5e",
  XMS3B0042A: SAVED_BOX_MAC,
  "9AB4C21D7E03": "a4:5e:60:9a:b4:c2",
};

function demoDevices(): Device[] {
  if (demoFlag("noDevices")) return [];
  const list = [device, unconfirmedDevice, usbDevice];
  if (savedBoxConnected) list.push(savedBoxDevice);
  if (approvalTvListed()) list.push(approvalTvRow());
  if (demoFlag("notTv")) list.push(phoneDevice);
  if (demoFlag("fireTv")) list.push(fireTvDevice);
  return list;
}

let debugLogging = false;

/// Anonymous reports. The notice starts dismissed so the gallery isn't
/// covered by it; the `telemetryNotice` flag shows it, and
/// `telemetryUnavailable` stands in for a build without an endpoint.
let telemetry: { enabled: boolean; notice_seen: boolean } | null = null;
/// The install id reports carry. Shown only while reports are on and the
/// build has an endpoint, as the real backend does.
const DEMO_SUPPORT_ID = "7f3a9c21-4b8e-4d2a-9e61-0c5d8b2f1a37";
function telemetrySettings() {
  telemetry ??= { enabled: true, notice_seen: !demoFlag("telemetryNotice") };
  const available = !demoFlag("telemetryUnavailable");
  if (demoFlag("testBuild")) {
    // A test build: reports always off, the upload id still shown when it
    // can upload at all.
    return {
      enabled: false,
      notice_seen: true,
      available,
      support_id: available ? DEMO_SUPPORT_ID : null,
      test_build: "4f156e4 (merge commit; PR head 9a8b7c6)",
    };
  }
  return {
    ...telemetry,
    available,
    support_id: available && telemetry.enabled ? DEMO_SUPPORT_ID : null,
  };
}
/// Every report the UI handed to the backend, for tests to read back.
function recordTelemetry(command: string, args: Record<string, unknown>): null {
  const w = window as unknown as { __TELEMETRY__?: { command: string; args: Record<string, unknown> }[] };
  (w.__TELEMETRY__ ??= []).push({ command, args });
  return null;
}
// The native setting lasts as long as the app process, which a webview reload
// does not end, so it is kept where a reload leaves it. Tests remove it to
// stand in for a relaunch.
const NATIVE_STOP_ADB_ON_QUIT = "shieldopt.demo.native.stopAdbOnQuit";

function nativeStopAdbOnQuit(): StopAdbOnQuit {
  try {
    const stored = sessionStorage.getItem(NATIVE_STOP_ADB_ON_QUIT);
    if (stored) return JSON.parse(stored);
  } catch {
    // Fall through to the launch default.
  }
  return { enabled: false, generation: 0 };
}

function storeNativeStopAdbOnQuit(next: StopAdbOnQuit): StopAdbOnQuit {
  try {
    sessionStorage.setItem(NATIVE_STOP_ADB_ON_QUIT, JSON.stringify(next));
  } catch {
    // Lasts until the next call reads the default again.
  }
  return next;
}

/// The ADB engine setting, kept in memory like the real one for the app
/// process. Flags: `adbEngineBuiltin` starts on the built-in engine,
/// `adbEngineFallback` has the built-in engine selected but unable to start,
/// `adbEngineEnv` stands in for an ATV_OPTIMIZER_TRANSPORT override, and
/// `builtinUnavailable` for a build without the built-in engine.
const DEMO_FALLBACK_REASON =
  "The built-in engine couldn't set up its key, so this session uses Google platform-tools. Existing keys were not replaced. Details: demo storage is read-only.";
let adbEngine: AdbEngineStatus | null = null;

function adbEngineStatus(): AdbEngineStatus {
  if (!adbEngine) {
    const fallback = demoFlag("adbEngineFallback");
    const selected: AdbEngine = fallback || demoFlag("adbEngineBuiltin") ? "builtin" : "platform_tools";
    adbEngine = {
      selected,
      source: demoFlag("adbEngineEnv") ? "env" : selected === "builtin" ? "saved" : "default",
      active: fallback ? "platform_tools" : selected,
      fallback_reason: fallback ? DEMO_FALLBACK_REASON : null,
      builtin_available: !demoFlag("builtinUnavailable"),
    };
  }
  return { ...adbEngine };
}

function setAdbEngine(engine: AdbEngine): AdbEngineStatus {
  const current = adbEngineStatus();
  if (current.source === "env") {
    throw "ATV_OPTIMIZER_TRANSPORT chooses the ADB engine for this launch. Remove it and reopen the app to use this setting.";
  }
  if (engine === "builtin" && !current.builtin_available) throw "This build doesn't include the built-in engine.";
  const failsToStart = engine === "builtin" && demoFlag("adbEngineFallback");
  adbEngine = {
    ...current,
    selected: engine,
    source: "saved",
    active: failsToStart ? "platform_tools" : engine,
    fallback_reason: failsToStart ? DEMO_FALLBACK_REASON : null,
  };
  return { ...adbEngine };
}

// Replies to the Stop ADB when quitting commands that a test holds back, for
// the `stopAdbOnQuitHeld` flag. The command takes effect at once; only its
// reply waits, like a slow IPC answer, until the test releases it.
const heldReplies: Array<() => void> = [];
const LOG_DIR = "/Users/you/Library/Application Support/ATVOptimizer/logs";

/// Stand-in for the real `collect_diagnostics`, in the same shape: host facts,
/// then one device's identity and TV evidence, then a log tail. No package
/// inventory, here or there.
function demoDiagnostics(serial: string | null): string {
  const target = serial ? demoDevices().find((d) => d.serial === serial) : null;
  const lines = [
    "## ATV Optimizer diagnostics",
    "",
    `- App version: ${pkg.version}`,
    "- OS: macos (aarch64)",
    "- adb path: /opt/homebrew/bin/adb",
    "- adb version: Android Debug Bridge version 1.0.41",
    "",
  ];
  if (!target) {
    lines.push("### Device", "", "No device selected.", "");
  } else {
    const p = target.properties;
    lines.push(
      `### Device \`${target.serial}\``,
      "",
      `- Transport: ${target.connection === "network" ? "network (ADB over TCP)" : "USB"}`,
      `- Detected type: ${target.device_type}`,
      `- TV evidence: ${target.tv_evidence}`,
      "",
      "#### Properties",
      "",
      `- ro.product.brand: \`${p?.brand ?? ""}\``,
      `- ro.product.model: \`${p?.model ?? ""}\``,
      `- ro.build.characteristics: \`${p?.characteristics ?? ""}\``,
      `- android.software.leanback: \`${p?.leanback === null || p?.leanback === undefined ? "(no answer)" : String(p.leanback)}\``,
      "",
      "#### HOME handlers",
      "",
      "- `com.google.android.tvlauncher/.MainActivity`",
      "",
    );
  }
  lines.push("### Recent log", "", "```", "INFO atv_optimizer_lib: adb located", "```", "");
  return lines.join("\n");
}

const apps = demoApps as AppEntry[];

let disabledSystemUpdates: DisabledSystemUpdate[] = [
  {
    package: "com.google.android.youtube.tv",
    name: "YouTube",
    apk_path: "/data/app/~~aBcD1234==/com.google.android.youtube.tv-xyZ==/base.apk",
    app_bytes: 124_518_400,
  },
  {
    package: "com.nvidia.tegrazone3",
    name: "NVIDIA Games",
    apk_path: "/data/app/~~eFgH5678==/com.nvidia.tegrazone3-uvW==/base.apk",
    app_bytes: 68_157_440,
  },
];

function demoNetworkCheck(): NetworkCheckReport {
  if (demoFlag("netPrivateDns")) {
    return {
      connection: "wifi",
      interface: "wlan0",
      gateway_ip: "192.168.1.1",
      wifi: { rssi_dbm: -54, link_speed_mbps: 866, frequency_mhz: 5180, band: "5 GHz" },
      gateway_ping: { target: "192.168.1.1", transmitted: 5, received: 5, loss_percent: 0, min_ms: 1.1, avg_ms: 1.4, max_ms: 1.9, mdev_ms: 0.2 },
      internet_ping: { target: "1.1.1.1", transmitted: 5, received: 5, loss_percent: 0, min_ms: 11.2, avg_ms: 13.0, max_ms: 15.4, mdev_ms: 1.1 },
      dns: { host: "www.google.com", resolved: false, resolved_ip: null, error: "ping: unknown host www.google.com" },
      private_dns_mode: "hostname",
      private_dns_specifier: "broken.dns.example",
      verdict: {
        culprit: "private_dns",
        severity: "problem",
        headline: "Check Private DNS (broken.dns.example)",
        detail: "The TV reached the internet but couldn't find www.google.com by name. Private DNS is set to broken.dns.example. Try Automatic in Tweaks or TV Settings.",
      },
    };
  }
  if (demoFlag("netWeakWifi")) {
    return {
      connection: "wifi",
      interface: "wlan0",
      gateway_ip: "192.168.1.1",
      wifi: { rssi_dbm: -79, link_speed_mbps: 39, frequency_mhz: 2437, band: "2.4 GHz" },
      gateway_ping: { target: "192.168.1.1", transmitted: 5, received: 3, loss_percent: 40, min_ms: 14.2, avg_ms: 48.0, max_ms: 92.5, mdev_ms: 26.4 },
      internet_ping: { target: "1.1.1.1", transmitted: 5, received: 3, loss_percent: 40, min_ms: 28.0, avg_ms: 61.0, max_ms: 110.0, mdev_ms: 28.0 },
      dns: { host: "www.google.com", resolved: true, resolved_ip: "142.250.80.4", error: null },
      private_dns_mode: "opportunistic",
      private_dns_specifier: null,
      verdict: {
        culprit: "weak_wifi",
        severity: "problem",
        headline: "Weak Wi-Fi may be causing delays",
        detail: "40% of router checks got no reply (-79 dBm, 39 Mbps, 2.4 GHz). Try moving the router closer or connecting the TV with Ethernet.",
      },
    };
  }
  return {
    connection: "wifi",
    interface: "wlan0",
    gateway_ip: "192.168.1.1",
    wifi: { rssi_dbm: -53, link_speed_mbps: 866, frequency_mhz: 5180, band: "5 GHz" },
    gateway_ping: { target: "192.168.1.1", transmitted: 5, received: 5, loss_percent: 0, min_ms: 1.0, avg_ms: 1.3, max_ms: 1.8, mdev_ms: 0.2 },
    internet_ping: { target: "1.1.1.1", transmitted: 5, received: 5, loss_percent: 0, min_ms: 10.4, avg_ms: 12.1, max_ms: 14.5, mdev_ms: 1.0 },
    dns: { host: "www.google.com", resolved: true, resolved_ip: "142.250.80.4", error: null },
    private_dns_mode: "opportunistic",
    private_dns_specifier: null,
    verdict: {
      culprit: "healthy",
      severity: "ok",
      headline: "No connection problems found",
      detail: "The TV reached the internet over Wi-Fi (-53 dBm, 866 Mbps, 5 GHz) and found the test website. If one app still buffers, restart it or check the streaming service.",
    },
  };
}

const demoCrashDigest: CrashDigest = {
  uptime_seconds: 1_382_400,
  uptime_days: 16,
  uptime_long: true,
  oldest_dropbox_date: "2026-11-22",
  dropbox_available: true,
  total_crashes: 4,
  total_anrs: 2,
  apps: [
    {
      package: "com.plexapp.android",
      system: false,
      protected: false,
      can_clear_data: true,
      crashes: 2,
      anrs: 1,
      total: 3,
      last_seen: "2026-12-10 21:14:00",
    },
    {
      package: "com.google.android.katniss",
      system: true,
      protected: false,
      can_clear_data: false,
      crashes: 1,
      anrs: 1,
      total: 2,
      last_seen: "2026-12-09 18:02:11",
    },
    {
      package: "com.android.systemui",
      system: true,
      protected: true,
      can_clear_data: false,
      crashes: 1,
      anrs: 0,
      total: 1,
      last_seen: "2026-12-08 07:45:00",
    },
  ],
};

const health: HealthReport = {
  display: {
    resolution: "3840x2160",
    refresh_hz: 60,
    hdr_types: ["HDR10", "Dolby Vision", "HLG"],
  },
  ram: { total_mb: 2956, used_mb: 1894, free_mb: 1062, swap_mb: 512 },
  storage: { total: "15G", used: "9.2G", available: "5.1G", used_percent: 64 },
  // A warm Shield reading with its own sensor threshold, so the Temperature
  // card shows the sensor context and how far the reading sits below the
  // throttling point the TV reports for that sensor.
  temperature_c: 78,
  temperature_reading: {
    celsius: 78,
    source: "hardware_properties",
    sensor_name: "CPU temperatures[0]",
    sensor_type: "CPU",
    status: null,
    throttling_c: 89,
    shutdown_c: 102.5,
  },
  thermal_status: 0,
  audio_device: "Dolby Atmos over HDMI (eARC)",
  // Full process names as `dumpsys meminfo` reports them, from a real Shield.
  // The native rows, the `:background` subprocess and the package-shaped
  // `com.google.process.gservices` (nothing installed by that name) are the
  // cases the memory table has to keep apart from apps.
  top_memory: [
    { process: "com.netflix.ninja", pid: 2201, package: "com.netflix.ninja", mb: 312 },
    { process: "com.amazon.amazonvideo.livingroom", pid: 2410, package: "com.amazon.amazonvideo.livingroom", mb: 268 },
    { process: "vendor.nvidia.hardware.graphics.composer@2.0-service", pid: 3405, package: null, mb: 245.7 },
    { process: "com.google.android.youtube.tv", pid: 2533, package: "com.google.android.youtube.tv", mb: 241 },
    { process: "com.plexapp.android", pid: 27976, package: "com.plexapp.android", mb: 198 },
    { process: "com.google.android.tvlauncher", pid: 4012, package: "com.google.android.tvlauncher", mb: 176 },
    { process: "system", pid: 3739, package: null, mb: 171.3 },
    { process: "com.nvidia.tegrazone3", pid: 4977, package: "com.nvidia.tegrazone3", mb: 154 },
    { process: "com.google.android.gms", pid: 32081, package: "com.google.android.gms", mb: 142 },
    { process: "com.disney.disneyplus", pid: 5120, package: "com.disney.disneyplus", mb: 131 },
    { process: "com.spotify.tv.android", pid: 5388, package: "com.spotify.tv.android", mb: 118 },
    { process: "tv.twitch.android.app", pid: 5671, package: "tv.twitch.android.app", mb: 104 },
    { process: "com.android.systemui", pid: 3918, package: "com.android.systemui", mb: 96 },
    { process: "surfaceflinger", pid: 3443, package: null, mb: 77.5 },
    { process: "com.nvidia.shield.remote.server", pid: 4734, package: "com.nvidia.shield.remote.server", mb: 71 },
    { process: "com.android.vending:background", pid: 2188, package: "com.android.vending", mb: 24.6 },
    { process: "com.google.process.gservices", pid: 18105, package: "com.google.process.gservices", mb: 10.1 },
  ],
};

const media: MediaCapabilities = {
  video: [
    { label: "H.264 / AVC", mime: "video/avc", advertised: true, acceleration_unknown: true, software: true },
    { label: "HEVC / H.265", mime: "video/hevc", advertised: true, acceleration_unknown: true, software: true },
    { label: "VP9", mime: "video/x-vnd.on2.vp9", advertised: true, acceleration_unknown: true, software: true },
    { label: "AV1", mime: "video/av01", advertised: true, acceleration_unknown: false, software: true },
    { label: "Dolby Vision", mime: "video/dolby-vision", advertised: true, acceleration_unknown: true, software: false },
    { label: "MPEG-2", mime: "video/mpeg2", advertised: true, acceleration_unknown: true, software: false },
  ],
  hdr_types: ["Dolby Vision", "HDR10", "HLG"],
  modes: [
    { width: 3840, height: 2160, fps: 59.94, active: true },
    { width: 3840, height: 2160, fps: 29.97, active: false },
    { width: 3840, height: 2160, fps: 23.976, active: false },
    { width: 1920, height: 1080, fps: 60.0, active: false },
    { width: 1920, height: 1080, fps: 23.976, active: false },
  ],
  audio: {
    mode: "manual",
    enabled_formats: [
      "Dolby Digital (AC-3)",
      "Dolby Digital Plus (E-AC-3)",
      "Dolby Atmos over DD+ (E-AC-3 JOC)",
      "Dolby TrueHD",
      "DTS",
      "DTS-HD",
    ],
    raw_formats: "5,6,18,14,7,8",
  },
  match_content_frame_rate: "2",
  verdicts: [
    {
      level: "info",
      title: "24p mode reported (23.976 Hz)",
      detail:
        "A matching display mode is available. Actual switching depends on the player, device and display; this setting alone does not guarantee film-rate output.",
    },
    {
      level: "info",
      title: "Surround passthrough is on a manual allow-list",
      detail:
        "Android is configured with an explicit format list. Actual output still depends on the player and connected equipment.",
    },
    {
      level: "info",
      title: "Configuration, not a playback test",
      detail:
        "Codec entries describe available configuration. They do not verify runtime registration, acceleration, profiles, DRM or playback performance.",
    },
  ],
};

const playStore = (pkg: string) => `https://play.google.com/store/apps/details?id=${pkg}`;

const PROJECTIVY_FIRE_OS = {
  accessibility_service:
    "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService",
  apk_signer_sha256: ["f6697bf4082ee97511e4de07863193884a015b7ab5860430321bda1042b0aadd"],
  release_url: "https://github.com/spocky/miproja1/releases",
};

let fireTvProjectivyInstalled = false;
let fireTvActiveLauncher: string | null = null;

function fireTvLaunchers(): LauncherStatus[] {
  return [
    {
      entry: {
        name: "Amazon TV Launcher (Stock)",
        package: "com.amazon.tv.launcher",
        source_url: null,
      },
      installed: true,
      enabled: true,
      stock: true,
      other: false,
      setup_helper: false,
    },
    {
      entry: {
        name: "Projectivy Launcher",
        package: "com.spocky.projengmenu",
        source_url: playStore("com.spocky.projengmenu"),
        other_sources: ["https://github.com/spocky/miproja1/releases"],
        fire_os: PROJECTIVY_FIRE_OS,
      },
      installed: fireTvProjectivyInstalled || demoFlag("fireTvProjectivyInstalled"),
      enabled: fireTvProjectivyInstalled || demoFlag("fireTvProjectivyInstalled"),
      stock: false,
      other: false,
      setup_helper: false,
    },
    ...launchers.filter((l) => !l.stock && l.entry.package !== "com.spocky.projengmenu").map((l) => ({
      ...l,
      installed: false,
      enabled: false,
    })),
  ];
}

const launchers: LauncherStatus[] = [
  {
    entry: {
      name: "Android TV Launcher (Stock)",
      package: "com.google.android.tvlauncher",
      source_url: null,
    },
    installed: true,
    enabled: true,
    stock: true,
    other: false,
    setup_helper: false,
  },
  { entry: { name: "Projectivy Launcher", package: "com.spocky.projengmenu", source_url: playStore("com.spocky.projengmenu"), other_sources: ["https://github.com/spocky/miproja1/releases"], fire_os: PROJECTIVY_FIRE_OS }, installed: true, enabled: true, stock: false, other: false, setup_helper: false },
  { entry: { name: "FLauncher", package: "me.efesser.flauncher", source_url: playStore("me.efesser.flauncher") }, installed: true, enabled: true, stock: false, other: false, setup_helper: false },
  { entry: { name: "ATV Launcher", package: "com.sweech.launcher", source_url: playStore("com.sweech.launcher") }, installed: false, enabled: false, stock: false, other: false, setup_helper: false },
  { entry: { name: "Wolf Launcher", package: "com.wolf.firelauncher", source_url: playStore("com.wolf.firelauncher") }, installed: false, enabled: false, stock: false, other: false, setup_helper: false },
  { entry: { name: "Monet Launcher", package: "com.klevico.monet", source_url: "https://github.com/Klevico/Monet-Launcher" }, installed: false, enabled: false, stock: false, other: false, setup_helper: false },
];

const tweaks: TweaksState = {
  hdmi_control_enabled: "1",
  hdmi_control_auto_wakeup_enabled: "0",
  hdmi_control_auto_device_off_enabled: "0",
  hdmi_system_audio_control_enabled: "1",
  match_content_frame_rate: "2",
  long_press_timeout: "400",
  window_animation_scale: "0.5",
  transition_animation_scale: "0.5",
  animator_duration_scale: "0.5",
  background_process_limit: null,
  cached_process_limit: 32,
  encoded_surround_output: "3",
  encoded_surround_output_enabled_formats: "5,6,18,14,7,8",
  screensaver_components: "com.google.android.backdrop/.Backdrop",
  screensaver_enabled: "1",
  performance: {
    device_config_supported: true,
    max_cached_processes_override: null,
    use_compaction_live: false,
    use_compaction_override: null,
    slow_service_restarts: "off",
    bg_cpu_limit: "off",
    activity_manager_constants: null,
    fewer_wakeups: "off",
    alarm_wakeups: "off",
    alarm_backend: "global_constants",
    jobscheduler_wakeups: "off",
    jobscheduler_backend: "global_constants",
    alarm_manager_constants: null,
    job_scheduler_constants: null,
  },
};

const DEMO_SLOW_RESTARTS: ReadonlyArray<readonly [string, string]> = [
  ["service_restart_duration", "30000"],
  ["service_min_restart_time_between", "60000"],
];
const DEMO_BG_CPU: ReadonlyArray<readonly [string, string]> = [
  ["power_check_interval", "60000"],
  ["power_check_max_cpu_1", "10"],
  ["power_check_max_cpu_2", "10"],
  ["power_check_max_cpu_3", "5"],
  ["power_check_max_cpu_4", "2"],
];
const DEMO_ALARM_WAKEUPS: ReadonlyArray<readonly [string, string]> = [
  ["min_interval", "900000"],
  ["allow_while_idle_long_time", "1800000"],
];
const DEMO_JOBSCHEDULER_API30: ReadonlyArray<readonly [string, string]> = [
  ["max_job_max_bg_on_normal", "2"],
  ["max_job_max_bg_off_normal", "2"],
  ["min_ready_non_active_jobs_count", "10"],
];

function demoComposeConstants(
  existing: string | null,
  managed: ReadonlyArray<readonly [string, string]>,
  enabled: boolean,
): string | null {
  const entries: Array<[string, string]> = [];
  if (existing && existing.trim() && existing.trim() !== "null") {
    for (const part of existing.trim().split(",")) {
      const idx = part.indexOf("=");
      if (idx <= 0) continue;
      const k = part.slice(0, idx).trim();
      const v = part.slice(idx + 1).trim();
      if (!k) continue;
      const hit = entries.find((e) => e[0] === k);
      if (hit) hit[1] = v;
      else entries.push([k, v]);
    }
  }
  if (enabled) {
    for (const [k, v] of managed) {
      const hit = entries.find((e) => e[0] === k);
      if (hit) hit[1] = v;
      else entries.push([k, v]);
    }
  } else {
    const keys = new Set(managed.map(([k]) => k));
    for (let i = entries.length - 1; i >= 0; i--) {
      if (keys.has(entries[i][0])) entries.splice(i, 1);
    }
  }
  return entries.length === 0 ? null : entries.map(([k, v]) => `${k}=${v}`).join(",");
}

let savedSnapshots = 0;
const snapshots: SnapshotFile[] = [
  {
    path: "/Users/you/Library/Application Support/ATVOptimizer/snapshots/shield-living-room-2026-05-12.json",
    filename: "shield-living-room-2026-05-12.json",
    saved_at: "2026-05-12T18:42:09Z",
    label: "After debloat + Projectivy",
    device_name: "NVIDIA SHIELD Android TV",
    device_serial: SERIAL,
    hardware_id: "0323220012345",
    device_type: "shield",
    disabled_count: 23,
    settings_count: 6,
    launcher: "com.spocky.projengmenu",
  },
  {
    path: "/Users/you/Library/Application Support/ATVOptimizer/snapshots/shield-bedroom-2026-04-28.json",
    filename: "shield-bedroom-2026-04-28.json",
    saved_at: "2026-04-28T09:15:33Z",
    label: null,
    device_name: "SHIELD (Bedroom)",
    device_serial: "192.168.1.57:5555",
    hardware_id: "0323220099999",
    device_type: "shield",
    disabled_count: 19,
    settings_count: 4,
    launcher: "me.efesser.flauncher",
  },
];

// Deterministic per-package state so the App List screen shows a believable
// mix without random churn between renders. A few of the default-optimize
// bloat entries read as already-disabled; a couple of optional packages as
// not-installed; everything else enabled.
const DISABLED = new Set([
  "com.nvidia.stats",
  "com.nvidia.diagtools",
  "com.amazon.amazonvideo.livingroom",
  "com.facebook.katana",
  // A Caution-list package that is already disabled. The Optimize tab must
  // resolve safety for every row, not only the ones it proposes to act on, and
  // this is the shape of row whose verdict matters most.
  // tests/optimize-safety-all-rows.mjs reads it.
  "com.android.providers.tv",
]);
const MISSING = new Set(["com.disney.disneyplus", "com.wolf.firelauncher"]);
// `pm list packages -3`: what the demo TV's owner installed. Netflix and
// YouTube came with the Shield, so their review rows suggest Disable; these
// store apps suggest Uninstall.
const USER_INSTALLED = new Set([
  "com.plexapp.android",
  "com.spotify.tv.android",
  "tv.twitch.android.app",
  "com.hulu.livingroomplus",
  "com.wbd.stream",
  "com.crunchyroll.crunchyroid",
  "com.apple.atve.androidtv.appletv",
  "com.spocky.projengmenu",
  "me.efesser.flauncher",
  "com.teamsmart.videomanager.tv",
  "ca.devmesh.overseerrtv",
  "org.smarttube.beta",
  "com.aurora.store",
  "org.fdroid.fdroid",
  "air.com.shirogames.evoland12",
  "com.overdevs.at4k",
  "net.eightbitape.dungeoncrawl",
]);

function demoInstallSource(pkg: string): "user" | "preinstalled" | "unknown" {
  if (MISSING.has(pkg)) return "unknown";
  return USER_INSTALLED.has(pkg) ? "user" : "preinstalled";
}

// The engine's planner, by hand: the Android demo imports this file, so it
// can't pull in recommendation.ts and its `$lib` imports. A review row
// follows `suggested_method`; a default row keeps `safe_method`.
function demoPlanMethod(entry: AppEntry): "disable" | "uninstall" {
  if (entry.review && !entry.default_optimize) {
    return "disable";
  }
  return entry.method === "uninstall" && !(entry.play_store || entry.defunct) ? "disable" : entry.method;
}

function packageStates(packages: string[]): Record<string, "enabled" | "disabled" | "missing"> {
  const out: Record<string, "enabled" | "disabled" | "missing"> = {};
  for (const p of packages) {
    out[p] = MISSING.has(p) ? "missing" : DISABLED.has(p) ? "disabled" : "enabled";
  }
  return out;
}

function optimizePlan(mode: "optimize" | "restore"): OptimizePlan {
  const memoryByPkg: Record<string, number> = {};
  for (const m of health.top_memory) {
    if (m.package) memoryByPkg[m.package] = (memoryByPkg[m.package] ?? 0) + m.mb;
  }
  // Mirror the real backend (engine::compute_plan): include every installed
  // catalog app with its natural action, regardless of default_optimize. The
  // wizard UI is what applies the per-app default (non-default apps default to
  // Skip), so the plan must carry the full set for that to be visible.
  const items: OptimizePlanItem[] = apps
    .filter(
      (entry, index) =>
        // The first sixteen, plus the disabled Caution package above — the
        // plan has to carry a row whose verdict the wizard must still resolve
        // even though it proposes no action on it — plus one enabled
        // medium-risk app, so the plan has a Caution row that is actionable
        // and starts at Keep — plus one
        // uninstall-method app with no store listing, which Optimize must
        // offer Disable for and never Uninstall — plus TV Recommendations, for
        // tests/tvrecommendations-safety.mjs.
        index < 16
        || entry.package === "com.android.providers.tv"
        || entry.package === "com.nvidia.tegrazone3"
        || entry.package === "com.nvidia.osc"
        || entry.package === "com.philo.philo"
        || entry.package === "com.google.android.tvrecommendations"
        || (demoFlag("reviewedCatalog") && entry.review),
    )
    .map((entry) => {
      const state = MISSING.has(entry.package)
        ? "missing"
        : DISABLED.has(entry.package) && !(demoFlag("reviewedCatalog") && entry.review)
          ? "disabled"
          : "enabled";
      let action: OptimizePlanItem["action"];
      if (mode === "optimize") {
        action =
          state === "missing"
            ? { kind: "skip", reason: "not_installed" }
            : state === "disabled"
              ? { kind: "skip", reason: "already_disabled" }
              : demoPlanMethod(entry) === "uninstall"
                ? { kind: "uninstall" }
                : { kind: "disable" };
      } else {
        action =
          state === "disabled" ? { kind: "enable" } : { kind: "skip", reason: "already_enabled" };
      }
      return {
        entry,
        action,
        memory_mb: memoryByPkg[entry.package] ?? null,
        install_source: demoInstallSource(entry.package),
      };
    });
  return { mode, items };
}

/// A USB drive plugged into the demo TV, mounted as portable storage.
const DEMO_USB = "/storage/1A2B-3C4D";

function demoFiles(path: string) {
  if (path === "/") {
    return [
      { name: "data", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-05-28 19:02" },
      { name: "sdcard", is_dir: false, is_symlink: true, size_bytes: 21, modified: "2026-01-01 00:00" },
      { name: "system", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-01-01 00:00" },
    ];
  }
  if (path === "/sdcard") {
    return [
      { name: "Download", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-05-28 19:02" },
      { name: "Movies", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-04-11 21:47" },
      { name: "Projectivy", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-05-12 18:40" },
      { name: "device-report.txt", is_dir: false, is_symlink: false, size_bytes: 18432, modified: "2026-06-01 09:15" },
      { name: "screen-test.png", is_dir: false, is_symlink: false, size_bytes: 2411724, modified: "2026-05-30 20:08" },
    ];
  }
  if (path === DEMO_USB) {
    return [
      { name: "Movies", is_dir: true, is_symlink: false, size_bytes: 4096, modified: "2026-05-20 20:11" },
      { name: "holiday-2025.mkv", is_dir: false, is_symlink: false, size_bytes: 1503238553, modified: "2026-05-20 20:14" },
    ];
  }
  return [
    { name: "smarttube-backup.json", is_dir: false, is_symlink: false, size_bytes: 9216, modified: "2026-05-12 18:41" },
    { name: "wallpaper.jpg", is_dir: false, is_symlink: false, size_bytes: 1048576, modified: "2026-05-12 18:40" },
  ];
}

function demoShellOutput(command: string): string {
  if (command.includes("packages -d")) {
    return [...DISABLED].map((p) => `package:${p}`).join("\n");
  }
  if (command.includes("packages -3")) {
    return [
      "package:com.plexapp.android",
      "package:com.spocky.projengmenu",
      "package:com.liskovsoft.smarttubetv.beta",
      "package:org.jellyfin.androidtv",
    ].join("\n");
  }
  if (command.includes("getprop")) {
    return [
      "[ro.product.brand]: [NVIDIA]",
      "[ro.product.device]: [mdarcy]",
      "[ro.product.manufacturer]: [NVIDIA]",
      "[ro.product.model]: [SHIELD Android TV]",
      "[ro.product.name]: [darcy]",
    ].join("\n");
  }
  if (command.includes("uptime")) {
    return " 21:14:07 up 6 days,  3:22,  0 users,  load average: 0.84, 0.61, 0.55";
  }
  return "ok";
}

const PROTECTED = rustSafetyTable(safetySource, "NEVER_DISABLE");
const HIGH_RISK = rustSafetyTable(safetySource, "HIGH_RISK");
const MAINLINE_OVERLAY_PREFIX = rustSafetyConst(safetySource, "MAINLINE_OVERLAY_PREFIX");
const MAINLINE_OVERLAY_REASON = rustSafetyConst(safetySource, "MAINLINE_OVERLAY_REASON");
const MAINLINE_OVERLAY_BASE = MAINLINE_OVERLAY_PREFIX.replace(/\.$/, "");

function ruleVerdict(pkg: string) {
  if (PROTECTED[pkg]) return { kind: "never_disable", reason: PROTECTED[pkg], source: "protected_list" };
  if (pkg === MAINLINE_OVERLAY_BASE || pkg.startsWith(MAINLINE_OVERLAY_PREFIX)) {
    return { kind: "never_disable", reason: MAINLINE_OVERLAY_REASON, source: "protected_list" };
  }
  if (HIGH_RISK[pkg]) return { kind: "high_risk", reason: HIGH_RISK[pkg], source: "high_risk_list" };
  return null;
}

const DEMO_STRICT_BACKGROUND_OPS = [
  "RUN_ANY_IN_BACKGROUND",
  "RUN_IN_BACKGROUND",
  "WAKE_LOCK",
  "START_FOREGROUND",
] as const;

const demoMemoryMap: Record<string, number> = {
  "com.teamsmart.videomanager.tv": 184.2,
  "com.netflix.ninja": 243.7,
  "com.amazon.amazonvideo.livingroom.nvidia": 126.5,
  "com.spocky.projengmenu": 92.1,
  "com.google.android.feedback": 12.4,
  "com.google.android.videos": 58.9,
  "com.google.android.music": 31.2,
  "com.Funimation.FunimationNow.androidtv": 142.6,
};

const demoBgLevels = new Map<string, BackgroundRestrictionLevel>([
  ["com.google.android.videos", "keep_asleep"],
]);

function demoBackgroundState(pkg: string): BackgroundRestrictionState {
  if (demoFlag("bgUnsupported")) {
    return {
      package: pkg,
      supported: false,
      level: "unsupported",
      ops: DEMO_STRICT_BACKGROUND_OPS.map((op) => ({ op, mode: "unsupported" })),
      note: "Requires Android 9 or newer (RUN_ANY_IN_BACKGROUND is not supported on this TV).",
    };
  }
  const level = demoBgLevels.get(pkg) ?? "default";
  return {
    package: pkg,
    supported: true,
    level,
    ops: DEMO_STRICT_BACKGROUND_OPS.map((op) => {
      if (level === "strict") return { op, mode: "ignore" as const };
      if (level === "keep_asleep") {
        return { op, mode: op === "RUN_ANY_IN_BACKGROUND" ? ("ignore" as const) : ("default" as const) };
      }
      return { op, mode: "default" as const };
    }),
    note: null,
  };
}

const DEMO_BOOT_PACKAGES = [
  "com.android.vending",
  "com.google.android.feedback",
  "com.google.android.videos",
  "com.nvidia.shield.remote.server",
  "com.plexapp.android",
  "com.spocky.projengmenu",
  "com.teamsmart.videomanager.tv",
];

const DEMO_RECENT_BACKGROUND: RecentBackgroundApp[] = [
  { package: "com.plexapp.android", process_count: 2, background_percent: 18.0, cached_percent: 10.0, summary: "Bg 18.0% · Cached 10.0%" },
  { package: "com.netflix.ninja", process_count: 1, background_percent: 4.2, cached_percent: 18.0, summary: "Bg 4.2% · Cached 18.0%" },
  { package: "com.google.android.feedback", process_count: 1, background_percent: 2.1, cached_percent: 14.5, summary: "Bg 2.1% · Cached 14.5%" },
  { package: "com.teamsmart.videomanager.tv", process_count: 1, background_percent: 1.5, cached_percent: 24.0, summary: "Bg 1.5% · Cached 24.0%" },
  { package: "com.google.android.videos", process_count: 1, background_percent: 0.8, cached_percent: null, summary: "Bg 0.8%" },
];

const DEMO_APP_ICONS: Record<string, { label: string; from: string; to: string }> = {
  "com.netflix.ninja": { label: "N", from: "#b91c1c", to: "#450a0a" },
  "com.google.android.youtube.tv": { label: "Y", from: "#dc2626", to: "#7f1d1d" },
  "com.plexapp.android": { label: "P", from: "#d97706", to: "#451a03" },
  "com.amazon.amazonvideo.livingroom": { label: "A", from: "#0284c7", to: "#0c4a6e" },
  "com.disney.disneyplus": { label: "D", from: "#2563eb", to: "#172554" },
  "com.crunchyroll.crunchyroid": { label: "C", from: "#ea580c", to: "#7c2d12" },
  "org.videolan.vlc": { label: "V", from: "#f97316", to: "#7c2d12" },
  "com.teamsmart.videomanager.tv": { label: "S", from: "#0d9488", to: "#134e4a" },
  "org.xbmc.kodi": { label: "K", from: "#0ea5e9", to: "#082f49" },
  "com.spocky.projengmenu": { label: "P", from: "#65a30d", to: "#1a2e05" },
  "com.spotify.tv.android": { label: "S", from: "#16a34a", to: "#052e16" },
};
const demoAppIconCache = new Map<string, string>();

// Draw a 96x96 rounded monogram PNG at runtime so demo mode shows crisp app
// tiles without committing third-party logos. Returns null for unknown apps
// (including com.example.homecam) so fallback badges are exercised.
function demoAppIcon(pkg: string): { package: string; mime: string; base64: string; background: null } | null {
  if (typeof document === "undefined") return null;
  const spec = Object.prototype.hasOwnProperty.call(DEMO_APP_ICONS, pkg) ? DEMO_APP_ICONS[pkg] : null;
  if (!spec) return null;
  let base64 = demoAppIconCache.get(pkg);
  if (!base64) {
    const canvas = document.createElement("canvas");
    canvas.width = 96;
    canvas.height = 96;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    const r = 20;
    const w = 96;
    const h = 96;
    ctx.beginPath();
    ctx.moveTo(r, 0);
    ctx.lineTo(w - r, 0);
    ctx.quadraticCurveTo(w, 0, w, r);
    ctx.lineTo(w, h - r);
    ctx.quadraticCurveTo(w, h, w - r, h);
    ctx.lineTo(r, h);
    ctx.quadraticCurveTo(0, h, 0, h - r);
    ctx.lineTo(0, r);
    ctx.quadraticCurveTo(0, 0, r, 0);
    ctx.closePath();
    const grad = ctx.createLinearGradient(0, 0, w, h);
    grad.addColorStop(0, spec.from);
    grad.addColorStop(1, spec.to);
    ctx.fillStyle = grad;
    ctx.fill();
    ctx.fillStyle = "rgba(255,255,255,0.14)";
    ctx.fillRect(0, 0, w, 2);
    ctx.fillStyle = "#f8fafc";
    ctx.font = "700 46px system-ui, -apple-system, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(spec.label, 48, 51);
    base64 = canvas.toDataURL("image/png").split(",")[1] ?? "";
    if (!base64) return null;
    demoAppIconCache.set(pkg, base64);
  }
  return { package: pkg, mime: "image/png", base64, background: null };
}

// Map of command name → handler. Unlisted commands fall through to a benign
// success so a stray click during capture never throws. Exported so the mobile
// app's demo layer answers the commands both apps share from the same fixtures.
export function handle(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "adb_status":
      if (adbEngineStatus().active === "builtin") {
        return {
          backend: "direct",
          available: true,
          path: null,
          last_probe: "Built-in ADB (demo); no host adb server",
          connections: {
            pending: [],
            awaiting_authorization: approvalTvListed() && approvalState() === "asked" ? [APPROVAL_TV] : [],
            requesting: approvalTvListed() && ["asked", "allowing"].includes(approvalState()) ? [APPROVAL_TV] : [],
            not_allowed: approvalTvListed() && approvalState() === "not_allowed" ? [APPROVAL_TV] : [],
            ready: [],
            failed: [],
          },
        };
      }
      return { backend: "subprocess", available: true, path: "/opt/homebrew/bin/adb", last_probe: "2026-06-02T14:40:00Z" };
    case "adb_engine":
      return adbEngineStatus();
    case "set_adb_engine":
      return setAdbEngine(args.engine as AdbEngine);
    case "get_stop_adb_on_quit":
      if (demoFlag("stopAdbOnQuitReadFails")) throw "demo: the setting could not be read";
      return nativeStopAdbOnQuit();
    case "set_stop_adb_on_quit": {
      if (demoFlag("stopAdbOnQuitFails")) throw "demo: the setting could not be changed";
      let current = nativeStopAdbOnQuit();
      // Another change lands first, so this one arrives from an outdated view.
      if (demoFlag("stopAdbOnQuitRaced")) {
        current = storeNativeStopAdbOnQuit({ ...current, generation: current.generation + 1 });
      }
      if (!args.enabled || args.generation === current.generation) {
        current = storeNativeStopAdbOnQuit({ enabled: Boolean(args.enabled), generation: current.generation + 1 });
      }
      // The change landed, but its reply never makes it back.
      if (demoFlag("stopAdbOnQuitReplyFails")) throw "demo: the reply was lost";
      return current;
    }
    case "plugin:app|version":
      // Tests stand in for a specific installed build to walk an upgrade
      // sequence; everything else sees the real version.
      return demoValue("version") ?? pkg.version;
    case "check_for_update":
      // Real version so screenshots never show a stale header badge.
      return {
        current: demoValue("version") ?? pkg.version,
        // "API ahead of manifest": GitHub has published a tag that the
        // updater's latest.json has not caught up with yet. Opt-in, because
        // the ordinary state of the app is the one the gallery should show.
        latest: demoFlag("updateAhead") ? "2.9.9" : pkg.version,
        update_available: demoFlag("updateAhead"),
        url: "https://github.com/bryanroscoe/shield_optimizer/releases",
        // The app reads its own notes from the bundled CHANGELOG.md and never
        // from here. Null is what a failed or timed-out GitHub call returns.
        current_notes: null,
      };
    case "update_channel":
      return demoFlag("flatpak") ? "flatpak" : demoFlag("packaged") ? "package" : "self";
    case "list_devices":
      // The built-in engine is network-only, so it never lists a USB device.
      return adbEngineStatus().active === "builtin"
        ? demoDevices().filter((d) => d.connection !== "usb")
        : demoDevices();
    case "list_scan_networks":
      return {
        networks: [
          { interface: "Wi-Fi", subnet: "192.168.1", gateway: true, automatic: true },
          { interface: "Ethernet 2", subnet: "192.168.15", gateway: false, automatic: true },
          { interface: "vEthernet (External)", subnet: "192.168.50", gateway: false, automatic: false },
        ],
        overridden: false,
        skipped: null,
      };
    case "scan_network": {
      approvalDemo.scanned = true;
      const connected = demoDevices().filter(d => d.connection === "network").map(d => d.serial);
      return { subnet: null, found: connected, connected, unauthorized: [], failed: [], needs_pairing: [],
        message: connected.length ? `Found ${connected.length} devices.` : "No devices found." };
    }
    case "device_profile":
      // A folded alias resolves to the row it was folded into, as
      // `resolve_profile` does by hardware id.
      if (approvalTvListed() && String(args.serial) === APPROVAL_TV) return approvalTvRow();
      return demoDevices().find((d) => d.serial === String(args.serial ?? "")) ?? device;
    case "transport_state": {
      const read = () => {
        if (demoFlag("transportStateFails")) throw "demo: adb devices failed";
        if (approvalTvListed() && String(args.serial) === APPROVAL_TV) {
          return approvalState() === "allowed" ? "device" : "unauthorized";
        }
        return demoDevices().find((d) => d.serial === String(args.serial))?.status ?? null;
      };
      return demoFlag("transportStateSlow") ? demoDelay(3000, read) : read();
    }
    case "collect_diagnostics":
      return demoDiagnostics((args.serial as string | null) ?? null);
    case "telemetry_settings":
      return telemetrySettings();
    case "set_telemetry_enabled":
      telemetrySettings();
      telemetry!.enabled = Boolean(args.enabled);
      return telemetrySettings();
    case "dismiss_telemetry_notice":
      telemetrySettings();
      telemetry!.notice_seen = true;
      return telemetrySettings();
    case "telemetry_action":
    case "telemetry_error":
      return recordTelemetry(cmd, args);
    case "upload_diagnostics":
      // "Send logs to developer". Nothing leaves the page: the call is
      // recorded for tests, and `uploadFails` stands in for a failed upload.
      recordTelemetry(cmd, args);
      if (demoFlag("uploadFails")) throw "Log upload failed: the server responded with 503 Service Unavailable.";
      return { support_id: DEMO_SUPPORT_ID, bytes: 48_213, report_id: 41 };
    case "send_bug_report":
      // Report a bug › Send to developer. Nothing leaves the page either;
      // `bugReportLimited` stands in for the server's daily cap.
      recordTelemetry(cmd, args);
      if (!String(args.note ?? "").trim()) throw "Describe the problem before sending the report.";
      if (demoFlag("bugReportLimited")) {
        throw "Bug report limit reached: this app has sent today's maximum. Try again tomorrow, or report it on GitHub instead.";
      }
      return { support_id: DEMO_SUPPORT_ID, bytes: 48_490, report_id: 42 };
    case "plugin:updater|check":
      // The updater manifest has nothing newer. Without this the catch-all
      // answer below reads as an update and puts "Update now" in the header.
      return null;
    case "get_debug_logging":
      return debugLogging;
    case "set_debug_logging":
      debugLogging = Boolean(args.enabled);
      return debugLogging;
    case "log_dir_path":
      return LOG_DIR;
    case "open_log_dir":
      return null;
    case "local_network_access":
      // The `localNetworkBlocked` flag shows the macOS notice; otherwise the
      // demo is a computer with nothing to report.
      return { status: demoFlag("localNetworkBlocked") ? "blocked" : "not_applicable" };
    case "open_local_network_settings":
      return null;
    case "log_ui_event":
      return null;
    case "health_report":
      return health;
    case "app_list_for_device":
      return apps;
    case "package_states":
      return packageStates((args.packages as string[]) ?? []);
    case "user_installed_packages":
      return [...USER_INSTALLED];
    case "app_permission_state":
      return "granted";
    // Every installed package, catalog entries included. The Health tab uses
    // this to tell a memory row that really is an installed app from a process
    // name it cannot tie to one — without it, every row reads "not a package".
    // Deliberately omits the native processes in top_memory (surfaceflinger
    // and friends), because those genuinely are not packages.
    case "list_installed_packages":
      return [
        ...apps.map((a) => ({
          package: a.package,
          system: !USER_INSTALLED.has(a.package),
          enabled: true,
          name: a.name,
        })),
        { package: "com.netflix.ninja", system: true, enabled: true, name: "Netflix" },
        { package: "com.plexapp.android", system: false, enabled: true, name: "Plex" },
        // The installed launchers from `launchers` above, so the Launcher tab's
        // Advanced picker can offer them (tests/launcher-rows.mjs).
        { package: "com.spocky.projengmenu", system: false, enabled: true, name: "Projectivy Launcher" },
        { package: "me.efesser.flauncher", system: false, enabled: true, name: "FLauncher" },
        { package: "com.disney.disneyplus", system: false, enabled: true, name: "Disney+" },
        { package: "com.spotify.tv.android", system: false, enabled: true, name: "Spotify" },
        { package: "tv.twitch.android.app", system: false, enabled: true, name: "Twitch" },
        { package: "com.nvidia.tegrazone3", system: true, enabled: true, name: "NVIDIA Games" },
        { package: "com.google.android.tvlauncher", system: true, enabled: true, name: null },
        { package: "com.nvidia.shield.remote.server", system: true, enabled: true, name: null },
        { package: "com.teamsmart.videomanager.tv", system: false, enabled: true, name: "SmartTube" },
        { package: "ca.devmesh.overseerrtv", system: false, enabled: true, name: "Overseerr (TV)" },
        { package: "org.smarttube.beta", system: false, enabled: true, name: "SmartTube (Beta)" },
        { package: "air.com.shirogames.evoland12", system: false, enabled: true, name: "Evoland 2" },
        { package: "com.overdevs.at4k", system: false, enabled: true, name: "AT4K (Apple TV 4K launcher)" },
        { package: "net.eightbitape.dungeoncrawl", system: false, enabled: true, name: "Dungeon Crawl" },
        { package: "com.android.vending", system: true, enabled: true, name: null },
        { package: "com.android.providers.media", system: true, enabled: true, name: null },
        { package: "com.nvidia.ota", system: true, enabled: false, name: null },
        // On the demo Shield's CleanYourTV list and in no catalog of ours, so
        // Optimize shows one row from the list once it is chosen.
        { package: "android.autoinstalls.config.nvidia", system: true, enabled: true, name: null },
      ];
    case "list_other_packages":
      return [
        { package: "air.com.shirogames.evoland12", system: false, enabled: true, name: "Evoland 2", description: "A game from Shiro Games." },
        { package: "com.overdevs.at4k", system: false, enabled: true, name: "AT4K (Apple TV 4K launcher)", description: "A third-party Home screen styled after Apple TV." },
        { package: "net.eightbitape.dungeoncrawl", system: false, enabled: true, name: "Dungeon Crawl", description: null },
        { package: "com.android.vending", system: true, enabled: true, name: "Google Play Store", description: "Google's app store." },
        { package: "com.android.providers.media", system: true, enabled: true, name: "Media Storage", description: "Indexes photos, music and video for apps." },
        { package: "com.nvidia.ota", system: true, enabled: false, name: null },
      ];
    // Covers the rows the App List actually shows first, so the RAM and
    // Last used columns read as columns in the gallery rather than as a
    // stack of em dashes.
    case "app_memory_map":
      return { ...demoMemoryMap };
    case "boot_packages":
      return [...DEMO_BOOT_PACKAGES];
    case "recent_background_packages":
      return DEMO_RECENT_BACKGROUND;
    case "app_background_state":
      return demoBackgroundState(String(args.package ?? ""));
    case "set_app_background_restriction": {
      const pkg = String(args.package ?? "");
      const mode = args.mode as BackgroundRestrictionMode;
      const verdict = ruleVerdict(pkg);
      if (mode !== "reset" && (verdict?.kind === "never_disable" || pkg === "system")) {
        const reason = verdict?.reason ?? "Android system process. Restricting its background activity can destabilize the TV.";
        return {
          ok: false,
          message: `Refusing to restrict ${pkg}: ${reason}`,
          state: null,
          unsupported_ops: [],
        };
      }
      if (demoFlag("bgUnsupported")) {
        const state = demoBackgroundState(pkg);
        return {
          ok: false,
          message: "This TV doesn't support RUN_ANY_IN_BACKGROUND (requires Android 9+).",
          state,
          unsupported_ops: ["RUN_ANY_IN_BACKGROUND"],
        };
      }
      if (mode === "keep_asleep") {
        demoBgLevels.set(pkg, "keep_asleep");
        const state = demoBackgroundState(pkg);
        return { ok: true, message: `Kept ${pkg} asleep in background (verified).`, state, unsupported_ops: [] };
      }
      if (mode === "strict") {
        demoBgLevels.set(pkg, "strict");
        delete demoMemoryMap[pkg];
        const state = demoBackgroundState(pkg);
        return { ok: true, message: `Applied strict background block for ${pkg} and stopped background processes.`, state, unsupported_ops: [] };
      }
      demoBgLevels.set(pkg, "default");
      const state = demoBackgroundState(pkg);
      return { ok: true, message: `Restored default background behavior for ${pkg}.`, state, unsupported_ops: [] };
    }
    // Installed storage (disk, not RAM). Shaped like a real `dumpsys
    // diskstats` read: data includes cache. Evoland 2 is left out on
    // purpose so its panel shows the APK-size fallback instead.
    case "app_storage_map":
      return {
        "com.teamsmart.videomanager.tv": { app_bytes: 83_800_064, data_bytes: 360_448, cache_bytes: 40_960 },
        "com.netflix.ninja": { app_bytes: 141_557_760, data_bytes: 96_206_848, cache_bytes: 61_865_984 },
        "com.amazon.amazonvideo.livingroom.nvidia": { app_bytes: 77_824, data_bytes: 36_864, cache_bytes: 16_384 },
        "com.spocky.projengmenu": { app_bytes: 24_862_720, data_bytes: 268_578_816, cache_bytes: 268_132_352 },
        "com.google.android.feedback": { app_bytes: 122_880, data_bytes: 36_864, cache_bytes: 16_384 },
        "com.google.android.videos": { app_bytes: 38_486_016, data_bytes: 2_179_072, cache_bytes: 405_504 },
        "com.google.android.music": { app_bytes: 5_083_136, data_bytes: 36_864, cache_bytes: 16_384 },
        "com.Funimation.FunimationNow.androidtv": { app_bytes: 61_276_160, data_bytes: 4_087_808, cache_bytes: 3_682_304 },
        "com.hulu.plus": { app_bytes: 97_517_568, data_bytes: 12_574_720, cache_bytes: 233_472 },
        "com.android.vending": { app_bytes: 99_647_488, data_bytes: 30_748_672, cache_bytes: 20_463_616 },
        "ca.devmesh.overseerrtv": { app_bytes: 45_031_424, data_bytes: 89_952_256, cache_bytes: 89_919_488 },
      };
    case "app_apk_size":
      return { app_bytes: 11_534_336, data_bytes: null, cache_bytes: null };
    case "app_usage_map":
      return {
        "com.netflix.ninja": { last_used: "2026-06-05 20:10:00", launch_count: 412 },
        "com.teamsmart.videomanager.tv": { last_used: "2026-06-04 21:30:00", launch_count: 88 },
        "com.hulu.plus": { last_used: "2026-03-12 19:02:00", launch_count: 4 },
        "com.showtime.standalone": { last_used: null, launch_count: 0 },
        "com.google.android.feedback": { last_used: "2026-06-01 08:14:00", launch_count: 3 },
        "com.android.printspooler": { last_used: null, launch_count: 0 },
        "com.android.gallery3d": { last_used: null, launch_count: 0 },
        "com.google.android.videos": { last_used: "2025-11-02 21:40:00", launch_count: 6 },
        "com.google.android.music": { last_used: null, launch_count: 0 },
        "com.Funimation.FunimationNow.androidtv": { last_used: null, launch_count: 0 },
      };
    // Process names from a memory report never consult the catalog — an
    // unverified string must not inherit a curated verdict. The rule tables
    // still apply, to the package before any `:name` suffix.
    case "process_safety_info": {
      const proc = String(args.process ?? "");
      const rule = ruleVerdict(proc.split(":")[0]);
      if (rule) return rule;
      return {
        kind: "unknown",
        reason:
          "This is a process name, not a verified package, so no reviewed verdict applies to it. Inspection only.",
        source: "no_record",
      };
    }
    case "safety_info": {
      // Mirrors crates/core/src/engine/safety.rs, including its precedence:
      // protected > caution > reviewed catalog > unknown. It has to, or the
      // demo layer paints a picture of the product that isn't true: a
      // catalog-blind mock shows every curated app as "Unknown".
      const pkg = String(args.package ?? "");
      const rule = ruleVerdict(pkg);
      if (rule) return rule;
      const entry = (demoApps as AppEntry[]).find((a) => a.package === pkg);
      if (entry) {
        const detail = entry.optimize_description?.trim();
        if (entry.risk === "safe") {
          return {
            kind: "safe",
            reason: detail || "Reviewed for Android TV.",
            source: "reviewed_catalog",
          };
        }
        if (entry.risk === "medium") {
          return {
            kind: "caution",
            reason: detail || "Removable feature trade-off — you may notice it gone.",
            source: "reviewed_catalog",
          };
        }
        if (entry.risk === "advanced") {
          return {
            kind: "high_risk",
            reason: detail
              ? `Advanced — ${detail}`
              : "Advanced — for people who already know what this does.",
            source: "reviewed_catalog",
          };
        }
        return {
          kind: "high_risk",
          reason: detail || "High risk — removing this breaks a core TV capability.",
          source: "reviewed_catalog",
        };
      }
      if (launchers.some((l) => !l.stock && l.entry.package === pkg)) {
        return {
          kind: "caution",
          reason:
            "A third-party Home screen you installed. Nothing else on the TV depends on it, so removing it only matters if it is your current Home app. ATV Optimizer refuses to disable or uninstall the last enabled launcher; to stop using this one, switch Home in Launcher first.",
          source: "launcher_list",
        };
      }
      return {
        kind: "unknown",
        reason:
          "This app isn't in the catalog, so what it does and what removing it would break are both unknown. Check it yourself before removing it.",
        source: "no_record",
      };
    }
    case "list_launchers":
      if (String(args.serial ?? "") === fireTvDevice.serial) return fireTvLaunchers();
      return launchers;
    case "current_launcher":
      if (String(args.serial ?? "") === fireTvDevice.serial) {
        return { package: "com.amazon.tv.launcher", activity: ".ui.HomeActivity_vNext" };
      }
      // `activity` is the activity alone, as `resolve-activity --brief` reports
      // it once the package has been split off — not the whole component.
      return { package: "com.spocky.projengmenu", activity: ".MainActivity" };
    case "fire_os_launcher_status":
      if (demoFlag("fireOsUnknown")) {
        return {
          fire_os: "unknown",
          active_launcher: null,
          registered_launchers: [],
          restore_pending_launchers: [],
          accessibility_enabled: null,
          enabled_services: [],
          settings_readable: false,
          services_readable: false,
          enabled_readable: false,
        };
      }
      // `fireOsSettingsUnreadable`: Fire OS, but the accessibility settings
      // couldn't be read.
      if (String(args.serial ?? "") === fireTvDevice.serial && demoFlag("fireOsSettingsUnreadable")) {
        return {
          fire_os: "fire_os",
          active_launcher: null,
          registered_launchers: [],
          restore_pending_launchers: [],
          accessibility_enabled: null,
          enabled_services: [],
          settings_readable: false,
          services_readable: false,
          enabled_readable: false,
        };
      }
      // `fireOsRegisteredInactive`: component registered while accessibility_enabled=0.
      if (String(args.serial ?? "") === fireTvDevice.serial && demoFlag("fireOsRegisteredInactive")) {
        return {
          fire_os: "fire_os",
          active_launcher: null,
          registered_launchers: ["com.spocky.projengmenu"],
          restore_pending_launchers: [],
          accessibility_enabled: false,
          enabled_services: [PROJECTIVY_FIRE_OS.accessibility_service],
          settings_readable: true,
          services_readable: true,
          enabled_readable: true,
        };
      }
      // `fireOsRestorePending`: component already gone, accessibility_enabled still 1.
      if (String(args.serial ?? "") === fireTvDevice.serial && demoFlag("fireOsRestorePending")) {
        return {
          fire_os: "fire_os",
          active_launcher: null,
          registered_launchers: [],
          restore_pending_launchers: ["com.spocky.projengmenu"],
          accessibility_enabled: true,
          enabled_services: [],
          settings_readable: true,
          services_readable: true,
          enabled_readable: true,
        };
      }
      if (String(args.serial ?? "") === fireTvDevice.serial) {
        return {
          fire_os: "fire_os",
          active_launcher: fireTvActiveLauncher,
          registered_launchers: fireTvActiveLauncher ? [fireTvActiveLauncher] : [],
          restore_pending_launchers: [],
          accessibility_enabled: fireTvActiveLauncher !== null,
          enabled_services: fireTvActiveLauncher ? [PROJECTIVY_FIRE_OS.accessibility_service] : [],
          settings_readable: true,
          services_readable: true,
          enabled_readable: true,
        };
      }
      return {
        fire_os: "not_fire_os",
        active_launcher: null,
        registered_launchers: [],
        restore_pending_launchers: [],
        accessibility_enabled: null,
        enabled_services: [],
        settings_readable: false,
        services_readable: false,
        enabled_readable: false,
      };
    case "enable_fire_os_launcher": {
      const pkg = String(args.package ?? "");
      if (pkg !== "com.spocky.projengmenu") {
        return {
          ok: false,
          message: `${pkg} doesn't have a Fire OS accessibility configuration. Nothing was changed.`,
          active_launcher: fireTvActiveLauncher,
          accessibility_enabled: fireTvActiveLauncher !== null,
          enabled_services: fireTvActiveLauncher ? [PROJECTIVY_FIRE_OS.accessibility_service] : [],
          diagnostics: [],
        };
      }
      fireTvActiveLauncher = pkg;
      return {
        ok: true,
        message:
          "Projectivy Launcher accessibility service enabled. Amazon's launcher stays untouched; Projectivy Launcher may open whenever Amazon's home screen appears.",
        active_launcher: pkg,
        accessibility_enabled: true,
        enabled_services: [PROJECTIVY_FIRE_OS.accessibility_service],
        diagnostics: [],
      };
    }
    case "disable_fire_os_launcher": {
      fireTvActiveLauncher = null;
      return {
        ok: true,
        message:
          "Turned off Projectivy Launcher's accessibility service. Projectivy Launcher no longer replaces Amazon's home screen.",
        active_launcher: null,
        accessibility_enabled: false,
        enabled_services: [],
        diagnostics: [],
      };
    }
    case "open_app_details": {
      const pkg = String(args.package ?? "");
      return {
        ok: true,
        message: `Opened App Info on the TV for ${pkg}.`,
      };
    }
    case "open_fire_os_setting": {
      const setting = String(args.setting ?? "");
      return {
        ok: true,
        message: `Opened ${setting.replaceAll("_", " ")} on the TV.`,
      };
    }
    case "list_fire_os_uninstallable_apps": {
      if (String(args.serial ?? "") !== fireTvDevice.serial) {
        return {
          supported: false,
          apps: [],
          note: "This TV doesn't expose Amazon's uninstallable system-apps list (available on Fire OS 8).",
        };
      }
      return {
        supported: true,
        apps: [
          { package: "com.amazon.cloud9", name: "Amazon Silk", state: "full", size_kb: 179_200 },
          { package: "com.amazon.bueller.music", name: "Amazon Music", state: "full", size_kb: 42_000 },
          { package: "com.amazon.minitv.android.app", name: "Amazon miniTV", state: "stub", size_kb: null },
        ],
        note: null,
      };
    }
    case "install_verified_launcher_apk": {
      const path = String(args.apkPath ?? args.batch ?? "");
      if (path.toLowerCase().includes("mismatch")) {
        return {
          ok: false,
          path,
          message:
            "This APK's signing certificate does not match the official developer certificate for com.spocky.projengmenu. Nothing was installed.",
          hint: null,
        };
      }
      fireTvProjectivyInstalled = true;
      return {
        ok: true,
        path,
        message: "Success",
        hint: null,
      };
    }
    case "channel_provider_disabled":
      return false;
    case "media_report":
      return media;
    case "resource_sample":
      return {
        cpu_percent: 18.4,
        interfaces: [{ name: "eth0", rx_bytes_per_s: 11_534_336, tx_bytes_per_s: 204_800 }],
        interval_ms: 1000,
      };
    case "network_check":
      return demoNetworkCheck();
    case "crash_digest":
      return demoCrashDigest;
    case "force_stop": {
      const pkg = String(args.package ?? "");
      return { ok: true, message: `Force-stopped ${pkg}.`, partial: false };
    }
    case "clear_app_data": {
      const pkg = String(args.package ?? "");
      if (PROTECTED[pkg]) {
        return {
          ok: false,
          message: `Refusing to clear data for ${pkg}: ${PROTECTED[pkg]}`,
          partial: false,
        };
      }
      if (!USER_INSTALLED.has(pkg)) {
        return {
          ok: false,
          message: `Refusing to clear data for ${pkg}: Clear Data is only allowed for non-system apps.`,
          partial: false,
        };
      }
      return { ok: true, message: `Cleared app data for ${pkg}.`, partial: false };
    }
    case "trim_memory": {
      const res: TrimMemoryResult = {
        ok: true,
        trimmed_count: 3,
        trimmed_processes: [
          "com.plexapp.android",
          "com.teamsmart.videomanager.tv",
          "com.spotify.tv.android",
        ],
        before_available_mb: 1062.0,
        after_available_mb: 1104.5,
        delta_mb: 42.5,
        message: "Asked 3 background processes to free up RAM. 42.5 MB more RAM is available.",
      };
      return res;
    }
    case "trim_caches": {
      const res: TrimCachesResult = {
        ok: true,
        fstrim_ok: true,
        before_available_mb: 5222.4,
        after_available_mb: 5340.8,
        freed_mb: 118.4,
        message: "Caches cleared. 118.4 MB freed.",
      };
      return res;
    }
    case "list_disabled_system_updates":
      return disabledSystemUpdates.map((item) => ({ ...item }));
    case "reclaim_disabled_system_updates": {
      const requested = Array.isArray(args.packages) ? (args.packages as string[]) : null;
      const targets = requested
        ? disabledSystemUpdates.filter((u) => requested.includes(u.package))
        : [...disabledSystemUpdates];
      if (targets.length === 0) {
        const empty: ReclaimUpdatesResult = {
          ok: true,
          reclaimed_count: 0,
          failed_count: 0,
          before_available_mb: 5222.4,
          after_available_mb: 5222.4,
          reclaimed_mb: 0.0,
          packages: [],
          message: "No updates found for disabled preinstalled apps.",
        };
        return empty;
      }
      const targetSet = new Set(targets.map((t) => t.package));
      const freedMb =
        Math.round(
          targets.reduce((sum, t) => sum + (t.app_bytes ?? 64 * 1024 * 1024) / (1024 * 1024), 0) *
            10,
        ) / 10;
      disabledSystemUpdates = disabledSystemUpdates.filter((u) => !targetSet.has(u.package));
      const res: ReclaimUpdatesResult = {
        ok: true,
        reclaimed_count: targets.length,
        failed_count: 0,
        before_available_mb: 5222.4,
        after_available_mb: Math.round((5222.4 + freedMb) * 10) / 10,
        reclaimed_mb: freedMb,
        packages: targets.map((t) => ({
          package: t.package,
          ok: true,
          data_app_removed: true,
          remained_disabled: true,
          message: "Update removed. App is disabled.",
        })),
        message: targets.length === 1
          ? `Removed updates from 1 app. It is disabled. ${freedMb.toFixed(1)} MB freed.`
          : `Removed updates from ${targets.length} apps. All are disabled. ${freedMb.toFixed(1)} MB freed.`,
      };
      return res;
    }
    case "read_device_logs": {
      const options = args.options as { package?: string; tag?: string };
      return {
        package: options.package ?? null,
        pid: options.package ? 1234 : null,
        output: {
          stdout: "10-08 12:00:00.000  1234  1234 I " + (options.tag || "ActivityManager") + ": Synthetic demo log entry\n",
          stderr: "", exit_code: 0, termination: "completed",
        },
      };
    }
    case "run_shell": {
      const command = String(args.command ?? "");
      // Mirror the real safety gate so the demo/screenshot layer cannot show
      // a refusal-free shell that the shipping app would never allow.
      if (/\b(disable|disable-user|uninstall|hide|suspend)\b/.test(command) &&
          /\b(android|com\.android\.systemui|com\.android\.shell|com\.google\.android\.gms)\b/.test(command)) {
        return {
          stdout: "",
          stderr: "",
          exit_code: null,
          termination: "completed",
          blocked: true,
          blocked_reason:
            "Refused: this command would disable or remove com.android.systemui, which is on the do-not-disable list. System UI — the launcher's host process. Disabling makes the device unusable.",
        };
      }
      return {
        stdout: demoShellOutput(command),
        stderr: "",
        exit_code: 0,
        termination: "completed",
        blocked: false,
        blocked_reason: null,
      };
    }
    case "get_tweaks":
      return tweaks;
    case "set_performance_tuning": {
      const action = args.action as PerformanceTuningAction;
      const perf = tweaks.performance!;
      switch (action.kind) {
        case "background_process_cap": {
          if (action.preset === "moderate") {
            tweaks.cached_process_limit = 8;
            perf.max_cached_processes_override = "8";
            return {
              ok: true,
              unsupported: false,
              message: "Background process cap set to 8 apps (CUR_MAX_CACHED_PROCESSES=8).",
            };
          }
          if (action.preset === "strict") {
            tweaks.cached_process_limit = 4;
            perf.max_cached_processes_override = "4";
            return {
              ok: true,
              unsupported: false,
              message: "Background process cap set to 4 apps (CUR_MAX_CACHED_PROCESSES=4).",
            };
          }
          tweaks.cached_process_limit = 32;
          perf.max_cached_processes_override = null;
          return {
            ok: true,
            unsupported: false,
            message: "Background process cap reset to system default (CUR_MAX_CACHED_PROCESSES=32).",
          };
        }
        case "app_compaction":
          perf.use_compaction_live = action.enabled;
          perf.use_compaction_override = action.enabled ? "true" : null;
          return {
            ok: true,
            unsupported: false,
            message: action.enabled
              ? "App compaction enabled (CachedAppOptimizer use_compaction=true)."
              : "App compaction reset to system default (use_compaction=false).",
          };
        case "slow_service_restarts":
          perf.activity_manager_constants = demoComposeConstants(
            perf.activity_manager_constants,
            DEMO_SLOW_RESTARTS,
            action.enabled,
          );
          perf.slow_service_restarts = action.enabled ? "on" : "off";
          return {
            ok: true,
            unsupported: false,
            message: action.enabled
              ? "Slow service restarts enabled."
              : "Slow service restarts reset to system default.",
          };
        case "bg_cpu_limit":
          perf.activity_manager_constants = demoComposeConstants(
            perf.activity_manager_constants,
            DEMO_BG_CPU,
            action.enabled,
          );
          perf.bg_cpu_limit = action.enabled ? "on" : "off";
          return {
            ok: true,
            unsupported: false,
            message: action.enabled
              ? "Background CPU limit enabled."
              : "Background CPU limit reset to system default.",
          };
        case "fewer_wakeups":
          perf.alarm_manager_constants = demoComposeConstants(
            perf.alarm_manager_constants,
            DEMO_ALARM_WAKEUPS,
            action.enabled,
          );
          perf.job_scheduler_constants = demoComposeConstants(
            perf.job_scheduler_constants,
            DEMO_JOBSCHEDULER_API30,
            action.enabled,
          );
          perf.alarm_wakeups = action.enabled ? "on" : "off";
          perf.jobscheduler_wakeups = action.enabled ? "on" : "off";
          perf.fewer_wakeups = action.enabled ? "on" : "off";
          return {
            ok: true,
            unsupported: false,
            message: action.enabled
              ? "Fewer background wake-ups enabled (Alarm Manager + JobScheduler verified)."
              : "Background wake-up limits reset to system defaults.",
          };
      }
    }
    case "list_dir":
      return demoFiles(args.path as string);
    case "list_storage_volumes":
      return [{ path: DEMO_USB, uuid: "1A2B-3C4D", read_only: false, fs_type: "exfat" }];
    // The real command refuses anything that is not a regular file. The demo
    // cannot stat a path, so a last segment with no extension stands in for a
    // dropped folder.
    case "push_file": {
      const local = String(args.localPath ?? "");
      const name = local.split(/[\\/]/).filter(Boolean).pop() ?? local;
      if (!name.includes(".")) throw `Not a file: ${local}`;
      return { ok: true, message: `Uploaded ${name} to ${args.remoteDir}.`, local_path: null };
    }
    case "get_display_scaling":
      return { size: "1920x1080 (default)", density: "320 (default)" };
    case "get_private_dns":
      return { mode: "opportunistic", hostname: null };
    case "set_private_dns":
      return { ok: true, message: "Private DNS updated.", reverted: false };
    case "list_snapshots":
      return [...snapshots];
    case "save_snapshot": {
      const label = typeof args.label === "string" ? args.label : null;
      // Each save is a new file, as on disk: the Snapshot list keys rows by path.
      savedSnapshots++;
      const filename = `shield-living-room-2026-06-02-${String(savedSnapshots).padStart(2, "0")}.json`;
      const saved: SnapshotFile = {
        path: `/Users/you/Library/Application Support/ATVOptimizer/snapshots/${filename}`,
        filename,
        saved_at: new Date(Date.UTC(2026, 5, 2, 14, 51, 10) + savedSnapshots * 60_000)
          .toISOString()
          .replace(".000Z", "Z"),
        label,
        device_name: "NVIDIA SHIELD Android TV",
        device_serial: SERIAL,
        hardware_id: "0323220012345",
        device_type: "shield",
        disabled_count: DISABLED.size,
        settings_count: 6,
        launcher: "com.spocky.projengmenu",
      };
      snapshots.unshift(saved);
      return saved;
    }
    case "delete_snapshot": {
      const index = snapshots.findIndex((snapshot) => snapshot.path === args.snapshotPath);
      if (index === -1) throw new Error("Snapshot not found");
      snapshots.splice(index, 1);
      return;
    }
    case "snapshot_dir_path":
      return "/Users/you/Library/Application Support/ATVOptimizer/snapshots";
    case "find_files":
      return { hits: [], unsearched: [] };
    case "list_apks_in_folder":
      return [];
    case "companion_status": {
      const fireOs = args.serial === fireTvDevice.serial ? "fire_os" : "not_fire_os";
      return {
        package_id: "com.atvoptimizer.mobile",
        installed: false,
        enabled: false,
        version_name: null,
        version_code: null,
        fire_os: fireOs,
        self_adb_supported: fireOs !== "fire_os",
        can_launch: false,
        summary:
          fireOs === "fire_os"
            ? "Not installed on this Fire TV. You can still push the TV companion APK for on-TV viewing, while Fire OS package changes stay over LAN ADB from your phone or computer."
            : "Not installed on this TV yet. Push the tv-sideload companion APK to run ATV Optimizer directly on the TV.",
      };
    }
    case "launch_companion_on_tv":
      return { ok: true, message: "Opened ATV Optimizer on this TV." };
    case "install_companion_apk":
      return {
        ok: true,
        installed: true,
        launched: args.launchAfter !== false,
        package_id: "com.atvoptimizer.mobile",
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        message:
          args.launchAfter !== false
            ? "Installed and opened ATV Optimizer on this TV."
            : "Installed ATV Optimizer on this TV.",
        hint: null,
        launch_message: args.launchAfter !== false ? "Opened ATV Optimizer on this TV." : null,
      };
    case "preview_apply": {
      // Mirrors the engine: the launcher is a change only when the snapshot's
      // differs from the one holding Home now (Projectivy, per current_launcher
      // above), and "Now" carries the device's value for every key mentioned.
      const snap = snapshots.find((s) => s.path === args.snapshotPath) ?? snapshots[0];
      const homeNow = "com.spocky.projengmenu";
      const now = Object.fromEntries(
        Object.entries({
          "global.hdmi_control_enabled": tweaks.hdmi_control_enabled,
          "secure.match_content_frame_rate": tweaks.match_content_frame_rate,
          "global.window_animation_scale": tweaks.window_animation_scale,
          "global.transition_animation_scale": tweaks.transition_animation_scale,
          "global.animator_duration_scale": tweaks.animator_duration_scale,
          "global.encoded_surround_output": tweaks.encoded_surround_output,
        }).filter((entry): entry is [string, string] => entry[1] != null),
      );
      return {
        packages_to_disable: [
          "com.google.android.feedback",
          "com.android.printspooler",
          "com.google.android.videos",
          "com.google.android.music",
        ],
        // No verified saved-TV hardware identity: recorded absence is not an action.
        packages_absent_in_snapshot: [],
        packages_absent_skipped: ["tv.twitch.android.app"],
        packages_already_disabled: ["com.amazon.amazonvideo.livingroom", "com.facebook.katana"],
        packages_not_installed: ["com.disney.disneyplus", "com.quibi.qlient"],
        launcher_to_set: snap.launcher && snap.launcher !== homeNow ? snap.launcher : null,
        current_launcher: homeNow,
        launcher_not_installed: null,
        launcher_disabled: null,
        launcher_skipped_fire_os: null,
        packages_kept: [],
        packages_protected: [],
        settings_to_write: {
          "global.hdmi_control_enabled": "0",
          "secure.match_content_frame_rate": "1",
          "global.window_animation_scale": "1.0",
        },
        settings_to_delete: ["global.encoded_surround_output"],
        settings_already_set: ["global.transition_animation_scale", "global.animator_duration_scale"],
        current_values: now,
        cross_device_warning: null,
      } satisfies SnapshotApplyPlan;
    }
    case "set_home_any": {
      // Only real Home apps are accepted; anything else gets the honest refusal
      // the command gives on a device.
      const pkg = String(args.package ?? "");
      const home = launchers.some((l) => l.entry.package === pkg && l.installed);
      return home
        ? { ok: true, current_launcher: pkg, declares_home: true, stock_holds_home: false, message: `${pkg} is now the Home app.`, diagnostics: [] }
        : {
            ok: false,
            current_launcher: "com.spocky.projengmenu",
            declares_home: false,
            stock_holds_home: false,
            message: `Android didn't accept ${pkg} as Home; it doesn't declare a Home screen. Nothing was disabled. Home is still com.spocky.projengmenu.`,
            diagnostics: [],
          };
    }
    case "disable_setup_helper":
      return { ok: true, message: "Setup Wraith is disabled." };
    case "disable_stock_launcher":
      return {
        ok: true,
        strategy: "disable_stock_takeover",
        current_launcher: String(args.target ?? ""),
        last_error: null,
        stock_takeover_available: false,
        diagnostics: [],
      };
    case "check_snapshot_drift": {
      const snap = snapshots.find((s) => s.path === args.snapshotPath);
      if (!snap) throw new Error("Snapshot not found");
      const target =
        [device, unconfirmedDevice, usbDevice].find((d) => d.serial === args.serial) ?? device;
      const devHw = target.properties?.serial_number?.trim() ?? "";
      const snapHw = snap.hardware_id?.trim() ?? "";
      if (!snapHw) {
        throw new Error(
          "this snapshot does not record a verified hardware ID; save a new snapshot on this TV or use Preview restore instead",
        );
      }
      if (!devHw || devHw.toLowerCase() === "unknown") {
        throw new Error("this TV did not report a verified hardware ID, so drift cannot be checked");
      }
      if (snapHw !== devHw) {
        throw new Error(
          "this snapshot belongs to a different TV (hardware ID mismatch); use Preview restore to copy its setup",
        );
      }
      const clean =
        demoFlag("driftClean") || snap.filename.includes("2026-06-02");
      return {
        snapshot_name: snap.label?.trim() || snap.device_name,
        device_name: target.name,
        android_version: target.properties?.android_release ?? "11",
        update_context: clean ? null : "firmware built Dec 10, 2025",
        items: clean
          ? []
          : [
              {
                kind: "app",
                key: "com.google.android.feedback",
                label: "Google Feedback",
                change: "re-enabled",
                expected: "disabled",
                actual: "enabled",
              },
              {
                kind: "app",
                key: "com.android.printspooler",
                label: "Print Spooler",
                change: "re-enabled",
                expected: "disabled",
                actual: "enabled",
              },
              {
                kind: "setting",
                key: "global.window_animation_scale",
                label: "Window animation scale",
                change: "changed",
                expected: "0.5×",
                actual: "1×",
              },
              {
                kind: "setting",
                key: "global.hdmi_control_enabled",
                label: "HDMI-CEC",
                change: "changed",
                expected: "Off",
                actual: "On",
              },
            ],
      } satisfies SnapshotDriftReport;
    }
    case "apply_snapshot": {
      const sel = args.selection as SnapshotRestoreSelection | undefined;
      if (sel) {
        const disabled = sel.packages_to_disable ?? [];
        const written = sel.settings_to_write ?? [];
        const deleted = sel.settings_to_delete ?? [];
        const launcherSet = Boolean(sel.apply_launcher);
        return {
          packages_disabled: disabled,
          packages_failed: [],
          packages_absent_skipped: ["tv.twitch.android.app"],
          launcher_set: launcherSet,
          launcher_message: launcherSet ? "Set Projectivy as default." : null,
          settings_written: written,
          settings_deleted: deleted,
          settings_failed: [],
          summary: `Disabled ${disabled.length} apps (0 failed). Launcher: ${launcherSet ? "set" : "unchanged"}. ${written.length} settings updated, ${deleted.length} reset (0 failed). Left 1 recorded absent app unchanged.`,
        } satisfies ApplyResult;
      }
      return {
        packages_disabled: ["com.google.android.feedback", "com.android.printspooler"],
        packages_failed: [],
        packages_absent_skipped: ["tv.twitch.android.app"],
        launcher_set: true,
        launcher_message: "Set Projectivy as default.",
        settings_written: ["global.hdmi_control_enabled", "secure.match_content_frame_rate"],
        settings_deleted: ["global.encoded_surround_output"],
        settings_failed: [],
        summary: "Applied snapshot: 2 disabled, launcher set, 2 settings updated, 1 reset. Left 1 recorded absent app unchanged.",
      } satisfies ApplyResult;
    }
    case "prepare_optimize":
      return optimizePlan((args.mode as "optimize" | "restore") ?? "optimize");
    case "report_all":
      return [{ serial: SERIAL, name: device.name, report: health, error: null }];
    case "pair_device":
      return { ok: true, message: "Paired.", instance: "adb-DEMO0001-a1B2c3" };
    case "connect_device":
      if (String(args.address) === SAVED_BOX_ADDRESS) {
        return demoDelay(1500, () => {
          if (!savedBoxAwake()) {
            return { ok: false, message: `failed to connect to '${SAVED_BOX_ADDRESS}': Operation timed out` };
          }
          savedBoxConnected = true;
          return { ok: true, message: `connected to ${SAVED_BOX_ADDRESS}` };
        });
      }
      return { ok: true, message: `connected to ${String(args.address)}` };
    case "wake_device":
      return demoDelay(700, () => {
        if (String(args.mac).toLowerCase() === SAVED_BOX_MAC && savedBoxWokenAt === null) {
          savedBoxWokenAt = Date.now() + 1800;
        }
        return { sent: 4 };
      });
    case "device_mac_address": {
      const row = demoDevices().find((d) => d.serial === String(args.serial));
      const id = row?.properties?.serial_number ?? null;
      return { hardware_id: id, mac: id ? DEMO_MACS[id] ?? null : null };
    }
    // Nothing advertised: the gallery's pairing frame shows the waiting state.
    // tests/pairing-flow.mjs overrides this for the success and timeout paths.
    case "probe_paired_connect":
      return { state: "waiting" };
    case "restart_adb":
      return { ok: true, server_ready: true, message: "ADB server restarted." };
    case "local_address_for":
      return "192.168.1.10";
    case "reprompt_device":
      if (approvalTvListed() && String(args.serial) === APPROVAL_TV && approvalState() !== "allowed") {
        askApprovalTv();
        return { ok: true, status: "unauthorized", message: "Approval requested again." };
      }
      return {
        ok: true,
        status: "unauthorized",
        message:
          'Approval requested again. Check the device for the debugging prompt, select "Always allow from this computer" if offered, and choose Allow.',
      };
    // Built-in engine: the demo TVs already allow this computer.
    case "request_device_approval":
      if (approvalTvListed() && String(args.serial) === APPROVAL_TV && approvalState() !== "allowed") {
        approvalDemo.requests += 1;
        if (demoFlag("approvalUnreachable")) {
          return demoDelay(1200, () => {
            throw `The TV at ${APPROVAL_TV} didn't respond within 20 seconds, so it wasn't asked. Check that it's awake and on the same network, then try again.`;
          });
        }
        if (demoFlag("approvalFirstRequestFails") && approvalDemo.requests === 1) {
          return demoDelay(1500, () => {
            throw "SIMULATED stale request failure";
          });
        }
        askApprovalTv();
        return { ok: true, status: "waiting", message: "Choose Allow on the TV." };
      }
      return { ok: true, status: "device", message: "Connected. This TV already allows this computer." };
    case "cancel_device_approval":
      endApprovalWait();
      return null;
    case "forget_device":
      // Forget ends a request's wait, as the built-in engine's disconnect does.
      if (String(args.serial) === APPROVAL_TV) endApprovalWait();
      if (String(args.serial) === SAVED_BOX_ADDRESS) savedBoxConnected = false;
      return {
        ok: true,
        disconnected: [String(args.serial)],
        still_advertised: false,
        message: `Disconnected ${String(args.serial)}.`,
      };
    case "plugin:dialog|open": {
      const override = demoValue("openPath");
      if (override !== null) return override;
      const options = (args.options ?? args) as { directory?: boolean } | undefined;
      if (options?.directory) return "/Users/demo/Downloads";
      return "/Users/demo/Downloads/ProjectivyLauncher-4.74-c101-xda-release.apk";
    }
    case "plugin:dialog|save":
      // The save dialog picks a fixed path; Cancel is a stored null.
      return demoValue("savePath") ?? "/Users/demo/Downloads/app-report.json";
    case "save_app_report": {
      // Kept on the page so a test can read back exactly what would be written.
      const w = window as unknown as { __SAVED_APP_REPORTS__?: { path: unknown; contents: unknown }[] };
      (w.__SAVED_APP_REPORTS__ ??= []).push({ path: args.path, contents: args.contents });
      return null;
    }
    case "list_launchable_apps":
      // What the Remote's Open app picker lists: named where the catalog knows the
      // app, one sideload the lists don't know, and a phone-only app.
      return [
        { package: "com.amazon.amazonvideo.livingroom", name: "Amazon Prime Video", tv: true },
        { package: "com.crunchyroll.crunchyroid", name: "Crunchyroll", tv: true },
        { package: "com.netflix.ninja", name: "Netflix", tv: true },
        { package: "com.plexapp.android", name: "Plex", tv: true },
        { package: "org.videolan.vlc", name: "VLC", tv: true },
        { package: "com.google.android.youtube.tv", name: "YouTube", tv: true },
        { package: "com.example.homecam", name: null, tv: true },
        { package: "com.example.phoneonly", name: null, tv: false },
      ];
    case "get_app_icon":
      return demoAppIcon(String(args.package ?? ""));
    case "launch_app":
      return { ok: true, message: `Opened ${String(args.package)}.`, transport: "shell" };
    case "capture_screen_frame":
      return { base64: DEMO_SCREEN_PNG };
    case "volume_route":
      return { cec_volume_off: false, shield_setup: true };
    case "remote_open":
      return { generation: "1" };
    case "remote_close":
      return null;
    default:
      // Mutating commands (disable_package, set_default_launcher, …) aren't
      // exercised during capture; answer benignly just in case.
      return { ok: true, message: "demo mode — no-op" };
  }
}

export function installDemoMock(): void {
  seedSavedDevices();
  const w = window as unknown as { __TAURI_INTERNALS__?: unknown; __demoHeldReplies?: unknown };
  w.__TAURI_INTERNALS__ = {
    invoke: (cmd: string, args: Record<string, unknown> = {}) => {
      const reply = new Promise((resolve) => resolve(handle(cmd, args)));
      if (!cmd.endsWith("_stop_adb_on_quit") || !demoFlag("stopAdbOnQuitHeld")) return reply;
      return new Promise((resolve, reject) => heldReplies.push(() => reply.then(resolve, reject)));
    },
    transformCallback: (cb: unknown) => cb,
    unregisterCallback: () => {},
    convertFileSrc: (path: string) => path,
  };
  w.__demoHeldReplies = {
    count: () => heldReplies.length,
    release: (which: "oldest" | "newest") => (which === "oldest" ? heldReplies.shift() : heldReplies.pop())?.(),
  };
}
