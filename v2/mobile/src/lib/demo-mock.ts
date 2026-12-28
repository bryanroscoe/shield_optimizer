// Demo fixture layer for the mobile screenshot pipeline and browser-only dev.
//
// With VITE_DEMO=1 there is no Tauri host, so this installs a stand-in for
// `window.__TAURI_INTERNALS__`. Commands the phone shares with desktop are
// answered by the desktop fixtures (one Nvidia Shield, the real merged app
// list), so both galleries describe the same TV; only the mobile-only
// commands (wireless transport, licensing, files, imports, backups) are answered here.
//
// Wired in main.ts behind the VITE_DEMO flag and never ships in a real build.

import { handle as sharedHandle } from "../../../src/lib/demo-mock";
import type { BackupEntry, Device, FileEntry } from "./types";

const HOST = "192.168.1.42";
const PORT = 5555;
const SERIAL = `${HOST}:${PORT}`;
let activeSerial = SERIAL;
const DATA_DIR = "/data/user/0/com.atvoptimizer.mobile";

// A stand-in TV frame for the screenshot preview, drawn at runtime so no image ships.
function demoScreenBase64(clock?: string): string {
  const canvas = document.createElement("canvas");
  canvas.width = 640;
  canvas.height = 360;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.fillStyle = "#101418";
    ctx.fillRect(0, 0, 640, 360);
    ctx.fillStyle = "#c9f24e";
    ctx.font = "bold 30px sans-serif";
    ctx.fillText("Demo TV screen", 40, 170);
    ctx.fillStyle = "#c7cdd6";
    ctx.font = "20px sans-serif";
    ctx.fillText("Fixture image, no device connected", 40, 210);
    if (clock) ctx.fillText(clock, 40, 250);
  }
  return canvas.toDataURL("image/png").split(",")[1] ?? "";
}

const backups: BackupEntry[] = [
  {
    package: "com.teamsmart.videomanager.tv",
    path: "/data/user/0/com.atvoptimizer.app/files/backups/com.teamsmart.videomanager.tv.apks",
    size_bytes: 83_800_064,
    apk_count: 3,
    complete: true,
    saved_at: "2026-10-02T19:14:08Z",
  },
  {
    package: "com.spocky.projengmenu",
    path: "/data/user/0/com.atvoptimizer.app/files/backups/com.spocky.projengmenu.apks",
    size_bytes: 24_862_720,
    apk_count: 1,
    complete: true,
    saved_at: "2026-09-21T08:40:51Z",
  },
];

// Mock Google Play billing. The gallery shows a Play build that owns Pro.
// `?billing=free|pending|unavailable` in the URL previews the other states;
// in `free`, Buy succeeds after a short delay, as Play's sheet would. A tip
// (offered once Pro is owned) is thanked after the same delay and changes
// nothing else.
type DemoBilling = "owned" | "free" | "pending" | "unavailable";
let demoBilling: DemoBilling = (() => {
  const wanted = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("billing");
  return wanted === "free" || wanted === "pending" || wanted === "unavailable" ? wanted : "owned";
})();

function billingStatus() {
  const owned = demoBilling === "owned";
  const play =
    demoBilling === "owned"
      ? { state: "owned", acknowledged: true, verified_at_ms: Date.parse("2026-10-31T12:00:00Z"), cached: false }
      : demoBilling === "pending"
        ? { state: "pending" }
        : demoBilling === "unavailable"
          ? { state: "unavailable", reason: "Purchases aren't available in this build of the app." }
          : { state: "not_owned" };
  return {
    entitlement: owned ? "pro" : "free",
    sources: owned ? ["play"] : [],
    distribution: "play",
    license_key_entry: false,
    available: demoBilling !== "unavailable",
    play,
    offer:
      demoBilling === "unavailable"
        ? null
        : { product_id: "atvopt_pro", formatted_price: "$4.99", title: "ATV Optimizer Pro (ATV Optimizer)", name: "ATV Optimizer Pro", description: "Unlock every Pro tool." },
    tips_available: demoBilling !== "unavailable",
    // The backend asks Play for tip prices only while Pro is unlocked.
    tip_offers: owned
      ? [
          { product_id: "atvopt_tip_2", formatted_price: "$2.00", title: "Tip $2 (ATV Optimizer)", name: "Tip $2", description: "" },
          { product_id: "atvopt_tip_5", formatted_price: "$5.00", title: "Tip $5 (ATV Optimizer)", name: "Tip $5", description: "" },
          { product_id: "atvopt_tip_10", formatted_price: "$10.00", title: "Tip $10 (ATV Optimizer)", name: "Tip $10", description: "" },
          { product_id: "atvopt_tip_20", formatted_price: "$20.00", title: "Tip $20 (ATV Optimizer)", name: "Tip $20", description: "" },
        ]
      : [],
    tip_pending: false,
    ack_pending: false,
    product_id: "atvopt_pro",
  };
}

async function handleAsync(cmd: string, args: Record<string, unknown>): Promise<unknown> {
  if (cmd === "billing_purchase") {
    if (demoBilling === "unavailable")
      return { outcome: "unavailable", message: "Purchases aren't available in this build of the app.", status: billingStatus() };
    await new Promise((resolve) => setTimeout(resolve, 600));
    demoBilling = "owned";
    return { outcome: "purchased", message: "Pro unlocked. Thank you!", status: billingStatus() };
  }
  if (cmd === "billing_tip") {
    await new Promise((resolve) => setTimeout(resolve, 600));
    return { outcome: "thanked", message: "Thank you for the tip!", status: billingStatus() };
  }
  return handle(cmd, args);
}

let telemetryEnabled = true;
let demoFreeDisablesRemaining = 1;
const demoPackageOverrides = new Map<string, "disabled" | "enabled">();

let demoRemotes = [
  {
    id: "r2:demo-shield-1",
    short: "4A91F2",
    name: "NVIDIA SHIELD Android TV",
    lastHost: "192.168.1.42",
    lastPort: 6466,
    model: "SHIELD Android TV",
    vendor: "NVIDIA",
    pairedAt: "2026-10-21T20:14:00Z",
    lastUsed: "2026-10-21T20:14:00Z",
    adbLink: {
      hardwareId: "0323220012345",
      verifiedAt: "2026-10-21T20:14:00Z",
      method: "adb_loopback",
    },
  },
  {
    id: "r2:demo-bedroom-2",
    short: "8C3E10",
    name: "Bedroom Google TV",
    lastHost: "192.168.1.88",
    lastPort: 6466,
    model: "Chromecast",
    vendor: "Google",
    pairedAt: "2026-10-20T18:00:00Z",
    lastUsed: "2026-10-20T18:00:00Z",
    adbLink: null,
  },
];

let demoRemote2Status: {
  tvId: string | null;
  generation: number;
  liveness: "idle" | "connecting" | "live" | "reconnecting" | "lost";
  power: "on" | "standby" | "unknown";
  volume: { level: number; max: number; muted: boolean } | null;
  textField: { label: string | null } | null;
  currentApp: string | null;
  lastError?: string | null;
} = {
  tvId: null,
  generation: 0,
  liveness: "idle",
  power: "unknown",
  volume: null,
  textField: null,
  currentApp: null,
  lastError: null,
};

let demoPairings = new Map<string, { host: string; port: number; advertisedName: string | null }>();
let demoPairSeq = 0;

function handle(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "get_entitlement":
      return demoBilling === "owned" ? "pro" : "free";
    case "free_disable_status":
      return { remaining: demoFreeDisablesRemaining, limit: 1 };
    case "activate_license":
      throw "License keys aren't used in the Google Play version. Use Buy Pro or Restore purchases.";
    case "billing_status":
    case "billing_refresh":
      return billingStatus();
    // Read-only Optimize / Restore preview is Free.
    case "package_states": {
      const states = { ...(sharedHandle(cmd, args) as Record<string, string>) };
      for (const [pkg, override] of demoPackageOverrides) {
        if (pkg in states) states[pkg] = override;
      }
      return states;
    }
    case "prepare_optimize": {
      const plan = sharedHandle(cmd, args) as {
        mode: "optimize" | "restore";
        items: Array<{
          entry: { package: string };
          action: { kind: string; reason?: string };
          memory_mb: number | null;
          install_source?: string;
        }>;
      };
      if (demoPackageOverrides.size === 0) return plan;
      return {
        ...plan,
        items: plan.items.map((item) => {
          const override = demoPackageOverrides.get(item.entry.package);
          if (!override) return item;
          if (plan.mode === "optimize") {
            if (override === "disabled") return { ...item, action: { kind: "skip", reason: "already_disabled" } };
            if (override === "enabled" && item.action.kind === "skip" && item.action.reason === "already_disabled") {
              return { ...item, action: { kind: "disable" } };
            }
          } else {
            if (override === "disabled") return { ...item, action: { kind: "enable" } };
            if (override === "enabled") return { ...item, action: { kind: "skip", reason: "already_enabled" } };
          }
          return item;
        }),
      };
    }
    case "disable_package": {
      const pkg = String(args.package ?? "");
      if (demoBilling !== "owned") {
        const verdict = sharedHandle("safety_info", { package: pkg }) as { kind?: string } | null;
        if (verdict?.kind !== "safe" || demoFreeDisablesRemaining <= 0) throw "LOCKED:curated_debloat";
        const result = sharedHandle(cmd, args) as { ok?: boolean };
        if (result?.ok) {
          demoFreeDisablesRemaining = Math.max(0, demoFreeDisablesRemaining - 1);
          if (pkg) demoPackageOverrides.set(pkg, "disabled");
        }
        return result;
      }
      const result = sharedHandle(cmd, args) as { ok?: boolean };
      if (result?.ok && pkg) demoPackageOverrides.set(pkg, "disabled");
      return result;
    }
    case "enable_package": {
      const pkg = String(args.package ?? "");
      const result = sharedHandle(cmd, args) as { ok?: boolean };
      if (result?.ok && pkg) demoPackageOverrides.set(pkg, "enabled");
      return result;
    }
    case "uninstall_package":
      if (demoBilling !== "owned") throw "LOCKED:curated_debloat";
      return sharedHandle(cmd, args);
    case "apply_performance_settings":
      if (demoBilling !== "owned") throw "LOCKED:tweaks_write";
      return sharedHandle(cmd, args);
    case "list_snapshots":
    case "save_snapshot":
    case "preview_apply":
    case "check_snapshot_drift":
    case "apply_snapshot":
    case "delete_snapshot":
    case "snapshot_dir_path":
      if (demoBilling !== "owned") throw "LOCKED:snapshot";
      return sharedHandle(cmd, args);
    case "set_app_background_restriction": {
      const pkg = String(args.package ?? "");
      const mode = String(args.mode ?? "");
      if (mode !== "reset") {
        const safety = sharedHandle("safety_info", { package: pkg }) as { kind?: string } | null;
        if (safety?.kind === "never_disable" || pkg === "system") {
          return sharedHandle(cmd, args);
        }
      }
      if (demoBilling !== "owned") throw "LOCKED:app_permission_write";
      return sharedHandle(cmd, args);
    }
    // A Play build has no offline license behind its Pro.
    case "license_info":
      return null;
    case "wireless_discover":
      return {
        devices: [
          { name: "adb-0323220012345", friendly_name: "Living Room TV", host: HOST, port: PORT, service: "_adb._tcp" },
          { name: "adb-9AB4C21D7E03-x7Kq2b", friendly_name: "Den TV", host: "192.168.1.77", port: 37215, service: "_adb-tls-connect._tcp" },
        ],
        message: "Found 2 TVs on this network.",
      };
    case "wireless_pair":
      return { ok: true, message: "Paired." };
    case "wireless_connect":
      return { ok: true, message: `Connected to ${String(args.host)}:${String(args.port)}.` };
    case "wireless_disconnect":
      return { ok: true, message: "Disconnected." };
    case "wireless_cancel_connect":
      return null;
    case "wireless_status":
      return { connected: true, serial: SERIAL, host: HOST };
    case "device_mac_address":
      return { hardware_id: "0323220012345", mac: "00:04:4b:8c:21:5e" };
    case "wake_device":
      return { sent: 2 };
    case "remote2_discover":
      return {
        tvs: [
          {
            advertisedName: "Living Room TV",
            host: "192.168.1.91",
            port: 6467,
            identity: { id: "r2:demo-living-3", short: "7B2D9E" },
            savedId: demoRemotes.find((t) => t.id === "r2:demo-living-3")?.id ?? null,
          },
          {
            advertisedName: "NVIDIA SHIELD Android TV",
            host: HOST,
            port: 6467,
            identity: { id: "r2:demo-shield-1", short: "4A91F2" },
            savedId: demoRemotes.find((t) => t.id === "r2:demo-shield-1")?.id ?? null,
          },
        ],
        error: null,
      };
    case "remote2_list_saved":
      return [...demoRemotes];
    case "remote2_pair_start": {
      const pairingId = `pair-${++demoPairSeq}`;
      const host = String(args.host ?? "192.168.1.91");
      const port = Number(args.port ?? 6467);
      const advertisedName = (args.advertisedName ?? args.advertised_name ?? null) as string | null;
      demoPairings.set(pairingId, { host, port, advertisedName });
      const existing = demoRemotes.find((t) => t.lastHost === host);
      return {
        pairingId,
        identity: existing ? { id: existing.id, short: existing.short } : { id: "r2:demo-living-3", short: "7B2D9E" },
        alreadySaved: Boolean(existing),
      };
    }
    case "remote2_pair_finish": {
      const pairingId = String(args.pairingId ?? args.pairing_id ?? "");
      const code = String(args.code ?? "").trim().toUpperCase();
      const pending = demoPairings.get(pairingId);
      if (!pending) throw "REMOTE2_PAIRING_CLOSED: Pairing session ended";
      if (code !== "1A2B3C") throw "REMOTE2_BAD_CODE: Incorrect PIN code";
      demoPairings.delete(pairingId);
      const tvName = String(args.name ?? pending.advertisedName ?? "Living Room TV").trim() || "Living Room TV";
      const now = new Date().toISOString().replace(/\.\d+Z$/, "Z");
      const saved = {
        id: "r2:demo-living-3",
        short: "7B2D9E",
        name: tvName,
        lastHost: pending.host,
        lastPort: 6466,
        model: "Google TV",
        vendor: "Google",
        pairedAt: now,
        lastUsed: now,
        adbLink: null,
      };
      demoRemotes = [saved, ...demoRemotes.filter((t) => t.id !== saved.id)];
      return saved;
    }
    case "remote2_pair_cancel":
      demoPairings.delete(String(args.pairingId ?? args.pairing_id ?? ""));
      return null;
    case "remote2_connect": {
      const tvId = String(args.tvId ?? args.tv_id ?? "");
      const generation = Number(args.generation ?? 1);
      const tv = demoRemotes.find((t) => t.id === tvId) ?? null;
      if (!tv) {
        return { ok: false, code: "REMOTE2_NOT_PAIRED", message: "REMOTE2_NOT_PAIRED: Remote TV is not paired", tv: null };
      }
      demoRemote2Status = {
        tvId: tv.id,
        generation,
        liveness: "live",
        power: "on",
        volume: { level: 12, max: 25, muted: false },
        textField: null,
        currentApp: "com.google.android.tvlauncher",
        lastError: null,
      };
      return { ok: true, code: null, message: `Connected to ${tv.name}.`, tv };
    }
    case "remote2_disconnect":
      if (Number(args.generation ?? demoRemote2Status.generation) === demoRemote2Status.generation) {
        demoRemote2Status = {
          tvId: null,
          generation: demoRemote2Status.generation,
          liveness: "idle",
          power: "unknown",
          volume: null,
          textField: null,
          currentApp: null,
          lastError: null,
        };
      }
      return null;
    case "remote2_status":
      return { ...demoRemote2Status };
    case "remote2_send_key":
    case "remote2_send_text":
    case "remote2_launch_app":
      if (demoRemote2Status.liveness !== "live") {
        return { ok: false, message: "REMOTE2_NOT_READY: Not connected", transport: "remote2", delivered: "not-sent" };
      }
      return { ok: true, message: "Sent.", transport: "remote2", delivered: "written" };
    case "remote2_rename": {
      const tvId = String(args.tvId ?? args.tv_id ?? "");
      const nextName = String(args.name ?? "").trim();
      demoRemotes = demoRemotes.map((t) => (t.id === tvId && nextName ? { ...t, name: nextName } : t));
      const tv = demoRemotes.find((t) => t.id === tvId);
      if (!tv) throw "REMOTE2_NOT_PAIRED: Unknown TV";
      return tv;
    }
    case "remote2_forget": {
      const tvId = String(args.tvId ?? args.tv_id ?? "");
      demoRemotes = demoRemotes.filter((t) => t.id !== tvId);
      if (demoRemote2Status.tvId === tvId) {
        demoRemote2Status = { ...demoRemote2Status, tvId: null, liveness: "idle" };
      }
      return null;
    }
    case "remote2_verify_adb_link": {
      const tvId = String(args.tvId ?? args.tv_id ?? "");
      const verifiedAt = "2026-10-21T20:14:00Z";
      demoRemotes = demoRemotes.map((t) =>
        t.id === tvId ? { ...t, adbLink: { hardwareId: "0323220012345", verifiedAt, method: "adb_loopback" } } : t,
      );
      const tv = demoRemotes.find((t) => t.id === tvId) ?? null;
      return { linked: Boolean(tv), reason: tv ? "match" : "unsupported", tv };
    }
    case "remote2_take_launch_target":
      return null;
    // `?network=cellular_only` previews the mobile-data warning; `&subnets=10.42.0.0/16` previews subnet hints.
    case "phone_network": {
      const params = typeof location === "undefined" ? null : new URLSearchParams(location.search);
      const wanted = params?.get("network");
      const subnetsRaw = params?.get("subnets");
      const localSubnets = subnetsRaw
        ? subnetsRaw.split(",").map((s) => s.trim()).filter(Boolean)
        : [];
      return { state: wanted ?? "local", localSubnets };
    }
    // The phone holds exactly one connection; its serial is the dialed address.
    case "list_devices": {
      const device = sharedHandle("device_profile", { serial: SERIAL }) as Device;
      // The desktop fixture carries `support` once it knows tiers; until then
      // say what the shipped rules say about a SHIELD.
      return [{
        ...device,
        serial: activeSerial,
        support: device.support ?? {
          tier: "fully_supported",
          note: "NVIDIA SHIELD is the device this app is built and tested on.",
        },
      }];
    }
    // Reports on, and the first-launch notice already dismissed so it never
    // covers a gallery frame.
    case "telemetry_settings":
    case "dismiss_telemetry_notice":
      return { enabled: telemetryEnabled, available: true, notice_seen: true, support_id: telemetryEnabled ? "33333333-3333-4333-8333-333333333333" : null };
    case "set_telemetry_enabled":
      telemetryEnabled = Boolean(args.enabled);
      return { enabled: telemetryEnabled, available: true, notice_seen: true, support_id: telemetryEnabled ? "33333333-3333-4333-8333-333333333333" : null };
    case "telemetry_action":
    case "telemetry_error":
      return null;
    case "list_remote_dir":
      return sharedHandle("list_dir", { path: args.path }) as FileEntry[];
    case "pull_file": {
      const remote = String(args.remotePath ?? "");
      const name = remote.split("/").pop() ?? remote;
      return { name, path: `${DATA_DIR}/downloads/${name}`, size_bytes: 18432 };
    }
    case "take_screenshot":
      return { path: `${DATA_DIR}/screenshots/192-168-1-42-5555_2026-11-08_12-00-00.png`, base64: demoScreenBase64() };
    // Remote's screen view: the same stand-in picture with a ticking clock, so a new frame shows.
    case "capture_screen_frame":
      return { base64: demoScreenBase64(new Date().toTimeString().slice(0, 8)) };
    // Save a copy and Share hand off to Android's picker and share sheet, which the demo can't show.
    case "export_file":
      return args.mode === "share"
        ? { status: "share_opened" }
        : { status: "saved", name: "tv-screenshot-2026-11-08_12-00-00.png" };
    // The file picker is Android's own UI; the demo answers as if these were picked.
    case "import_pick":
      return args.purpose === "companion_apk"
        ? {
            status: "picked",
            batch: "import-demo-companion-apk",
            files: [{ name: "atv-optimizer-tv-sideload-0.1.9.apk", size_bytes: 18_432_000 }],
          }
        : args.purpose === "launcher_apk"
        ? {
            status: "picked",
            batch: "import-demo-launcher-apk",
            files: [
              { name: "ProjectivyLauncher-4.74-c101-xda-release.apk", size_bytes: 11_534_336 },
            ],
          }
        : args.purpose === "apk"
          ? {
              status: "picked",
              batch: "import-demo-apk",
              files: [
                { name: "SmartTube_stable_arm64-v8a.apk", size_bytes: 29_884_416 },
              ],
            }
          : { status: "picked", batch: "import-demo-upload", files: [{ name: "holiday-video.mp4", size_bytes: 148_242_432 }] };
    case "discard_import":
      return null;
    case "upload_conflicts":
      return [];
    case "upload_imported": {
      const dir = String(args.remoteDir ?? "/sdcard").replace(/\/$/, "");
      return { status: "uploaded", name: "holiday-video.mp4", remote_path: `${dir}/holiday-video.mp4`, size_bytes: 148_242_432, verified: true };
    }
    case "inspect_imported_apks":
      return {
        files: [{ name: "SmartTube_stable_arm64-v8a.apk", size_bytes: 29_884_416 }],
        abis: ["arm64-v8a"],
        abis_known: true,
        device_abis: ["arm64-v8a", "armeabi-v7a", "armeabi"],
        abi_compatible: true,
      };
    case "install_imported_apks":
      return { ok: true, message: "Success", hint: null };
    case "tv_runtime_info": {
      const params = typeof location === "undefined" ? new URLSearchParams() : new URLSearchParams(location.search);
      const isTv = params.get("tv") === "1" || params.get("tv") === "true";
      const isFireOs = params.get("fireOs") === "1";
      return {
        is_television: isTv,
        has_leanback: isTv,
        fire_os_evidence: isFireOs ? "fire_os" : "not_fire_os",
        android_sdk: 30,
        distribution: isTv ? "tv-sideload" : "play",
        self_adb_supported: !isFireOs,
        self_adb_host: "127.0.0.1",
        self_adb_default_port: 5555,
        self_adb_note: isFireOs
          ? "Local loopback ADB (127.0.0.1) is blocked by Amazon Fire OS. Fire OS 7.6.6.9+ and Fire OS 8.1.0.3+ drop device-local adbd connections with EOF. ATV Optimizer does not use VPN loopback workarounds or exploits; connect to this Fire TV over your local network from the phone or desktop app instead."
          : "Connects to local Network Debugging on 127.0.0.1:5555, or enter the Android 11+ Wireless debugging port if Network Debugging is unavailable.",
      };
    }
    case "wireless_connect_self": {
      const params = typeof location === "undefined" ? new URLSearchParams() : new URLSearchParams(location.search);
      if (params.get("fireOs") === "1") {
        return {
          ok: false,
          message:
            "Local loopback ADB (127.0.0.1) is blocked by Amazon Fire OS. Connect to this Fire TV over your local network from the phone or desktop app instead.",
        };
      }
      const port = Number(args.port ?? 5555);
      activeSerial = `127.0.0.1:${port}`;
      return { ok: true, message: `Connected to 127.0.0.1:${port}`, host: "127.0.0.1" };
    }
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
    case "list_backups":
      return backups;
    case "backup_apk":
      return backups[0];
    case "remote_warm":
      return { transport: "channel", message: "Fast control channel ready." };
    case "send_key":
    case "send_text":
    case "open_settings":
    case "open_volume_setup":
      return { ok: true, message: "", transport: "channel" };
    case "get_app_icon":
      return sharedHandle(cmd, args);
    case "collect_diagnostics":
      if (args.publicReport) {
        return "## ATV Optimizer diagnostics\n\n- App version: Demo\n- OS: android (aarch64)\n- TV connection: connected\n";
      }
      // The desktop fixture, with the phone's host facts: no adb binary, and
      // this app's own log tail.
      return String(sharedHandle(cmd, args))
        .replace("- OS: macos (aarch64)", "- OS: android (aarch64)")
        .replace(
          /- adb path: .*\n- adb version: .*/,
          "- Support ID: 1234-5678\n- adb path: (not applicable: built-in wireless ADB client, no adb binary)\n- adb version: (unavailable)",
        )
        .replace("INFO atv_optimizer_lib: adb located", "INFO atv_optimizer: wireless_connect 192.168.1.42:5555 ok");
    // Report a bug: the summary the phone's Rust builder writes for the demo
    // SHIELD. Send records the call; nothing leaves the page.
    case "prepare_bug_report": {
      const steps = (args.history as { command: string; ok: boolean }[] | undefined) ?? [];
      const text = [
        "## ATV Optimizer bug report (Android)",
        "",
        "- Support ID: 3333-3333 (`33333333-3333-4333-8333-333333333333`)",
        "- App version: 0.1.4",
        "- Phone: android 15, Google Pixel 10 Pro",
        `- Automatic reports: ${telemetryEnabled ? "on" : "off"}`,
        "- ADB: built-in wireless client",
        "",
        "### TV",
        "",
        args.serial
          ? "- network, device: NVIDIA SHIELD Android TV (mdarcy), Android 11 (SDK 30), profile Shield, tier FullySupported"
          : "- No TV connected",
        "",
        "### Recent connection steps",
        "",
        ...(steps.length ? steps.map((s) => `- ${s.command}: ${s.ok ? "ok" : "failed"}`) : ["- None recorded"]),
        "",
      ].join("\n");
      return { id: 1, text, bytes: text.length };
    }
    case "redact_bug_note": {
      // Addresses go the way Rust's redaction sends them.
      const note = String(args.note ?? "").trim().replace(/\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b/g, "<ip>");
      return note || null;
    }
    // Unreviewed system apps: the text engine::app_review writes, from the
    // records the phone hands over. Send records the call; nothing leaves.
    case "prepare_app_review": {
      const records = (args.records as Record<string, unknown>[]).map((r) => ({ kind: "installed_package", ...r }));
      const text = JSON.stringify({ schema_version: 1, truncated: Boolean(args.truncated), records }, null, 2);
      return {
        id: 1,
        text,
        bytes: text.length,
        records: records.length,
        sendable: true,
        support_id: "3333-3333",
        app_version: "0.1.8",
        os: "android 15",
        reports_enabled: telemetryEnabled,
      };
    }
    case "send_app_review":
      (window as unknown as { __APP_REPORTS__?: unknown[] }).__APP_REPORTS__ ??= [];
      (window as unknown as { __APP_REPORTS__: unknown[] }).__APP_REPORTS__.push(args);
      return { support_id: "33333333-3333-4333-8333-333333333333", report_id: 57, records: 4 };
    case "send_bug_report":
      (window as unknown as { __BUG_REPORTS__?: unknown[] }).__BUG_REPORTS__ ??= [];
      (window as unknown as { __BUG_REPORTS__: unknown[] }).__BUG_REPORTS__.push(args);
      if (!String(args.note ?? "").trim()) throw "Describe the problem before sending the report.";
      return { support_id: "33333333-3333-4333-8333-333333333333", bytes: 1_204, report_id: 42 };
    // The output and refusals come from the desktop fixture.
    case "run_shell":
      if (demoBilling !== "owned") throw "LOCKED:shell_runner";
      return sharedHandle(cmd, args);
    case "set_performance_tuning":
      if (demoBilling !== "owned") throw "LOCKED:tweaks_write";
      return sharedHandle(cmd, args);
    case "read_device_logs": {
      const options = args.options as { package?: string | null; tag?: string | null };
      const pid = options.package ? 4321 : 1234;
      const tag = options.tag || "ActivityManager";
      return {
        package: options.package ?? null,
        pid: options.package ? pid : null,
        output: {
          stdout: [
            `11-08 12:00:01.204  ${pid}  ${pid} I ${tag}: Start proc com.google.android.youtube.tv for activity`,
            `11-08 12:00:01.611  ${pid}  ${pid} W ${options.tag || "PackageManager"}: Package org.example.app has no signatures that match`,
            `11-08 12:00:02.019  ${pid}  ${pid} I ${options.tag || "WindowManager"}: Display 0 configuration changed`,
            `11-08 12:00:03.442  ${pid}  ${pid} E ${options.tag || "MediaCodec"}: Codec reported err 0xffffffed`,
          ].join("\n") + "\n",
          stderr: "",
          exit_code: 0,
          termination: "completed",
        },
      };
    }
    case "remote_volume_keys":
      return null;
    case "read_debug_log":
      // The tracing file layer's format, so the debug log shows its colors.
      return [
        "2026-11-08T12:00:01.204512Z  INFO atv_optimizer_mobile: wireless_connect 192.168.1.42:5555 ok",
        "2026-11-08T12:00:01.611087Z  INFO atv_optimizer_core::commands::devices: list_devices 1 device",
        "2026-11-08T12:00:03.442310Z  WARN atv_optimizer_core::adb: slow reply from 192.168.1.42:5555 (2.4 s)",
      ].join("\n");
    case "plugin:opener|open_url":
      return null;
    default:
      return sharedHandle(cmd, args);
  }
}

// What a few visits to Apps leave in More › Unreviewed system apps: packages
// these TVs call preinstalled that the catalog doesn't cover. One is named in
// known-names.json, one is on a CleanYourTV list, one is neither.
function seedUnreviewedApps(): void {
  const key = "atv.unknownDiagnostics.v2";
  const record = (token: string, family: string, os: string, count: number) => ({
    kind: "installed_package",
    token,
    reason: "uncatalogued_package",
    app_version: "0.1.8",
    registry_version: null,
    device_family: family,
    device_os: os,
    first_seen: "2026-11-24T19:02:11.000Z",
    last_seen: "2026-12-01T20:40:37.000Z",
    count,
  });
  try {
    if (localStorage.getItem(key)) return;
    localStorage.setItem(
      key,
      JSON.stringify({
        schema_version: 1,
        truncated: false,
        records: [
          record("com.android.providers.media", "shield", "11", 6),
          record("com.nvidia.shield.remote.server", "shield", "11", 6),
          record("com.android.hotwordenrollment.okgoogle", "google_tv", "12", 2),
          record("com.sony.dtv.demomode", "android_tv", "10", 1),
        ],
      }),
    );
  } catch {
    // No storage: the card shows nothing recorded.
  }
}

export function installDemoMock(): void {
  seedUnreviewedApps();
  const w = window as unknown as { __TAURI_INTERNALS__?: unknown };
  w.__TAURI_INTERNALS__ = {
    invoke: (cmd: string, args: Record<string, unknown> = {}) => handleAsync(cmd, args),
    transformCallback: (cb: unknown) => cb,
    unregisterCallback: () => {},
    convertFileSrc: (path: string) => path,
  };
}
