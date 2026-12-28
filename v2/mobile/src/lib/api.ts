// Typed wrappers around Tauri's `invoke()` — the single point of contact with
// the Rust backend. Every command goes through `call()`, which logs to the
// frontend debug ring buffer (see log.ts) and mirrors to console.
//
// Keep in sync with v2/src/lib (desktop) and crates/core. Argument keys are
// camelCase; Tauri maps them to the snake_case Rust params. Note the
// `pkg` -> `package` mapping and `mode` (NOT `rebootMode`) for reboot — the
// class of silent-failure bug this module exists to prevent.

import { Channel, invoke } from "@tauri-apps/api/core";
import { parseSafety } from "../../../shared/safety";
import type { MediaCapabilities } from "../../../shared/media";
import type { DeviceLogOptions, DeviceLogResult } from "../../../shared/device-logs";
import type { ShellRunResult } from "../../../shared/shell";
import type { VolumeRoute } from "../../../shared/volume-route";
import { observeCall, type Send, type TelemetrySettings } from "../../../shared/telemetry";
import { logCall, summarizeArgs } from "./log";
import { SUPPORT_EMAIL, type BugReportResult, type BugReportSummary, type ConnectionStep } from "./bug-report";
import { connectionGeneration, emitConnectionLost, isConnectionLostError } from "./connectionEvents";
import type { AppReviewPreview, AppReviewRecord, AppReviewResult } from "./unknownDiagnostics";
import type {
  ActionResult,
  AppEntry,
  AppIcon,
  AppStorage,
  AppUsage,
  ApplyResult,
  BackupEntry,
  BillingStatus,
  FileEntry,
  StorageVolume,
  PulledFile,
  ConnectResult,
  CrashDigest,
  CurrentDisplayScaling,
  CurrentLauncher,
  Device,
  DeviceMacAddress,
  DeviceReport,
  DeviceType,
  DisabledSystemUpdate,
  DiscoveryResult,
  DisplayScalePreset,
  DisplayScaleResult,
  Entitlement,
  FreeDisableStatus,
  HealthReport,
  NetworkCheckReport,
  ResourceSample,
  LauncherStatus,
  LicenseInfo,
  OptimizeMode,
  OptimizePlan,
  PerformanceProfile,
  PerformanceResult,
  PerformanceTuningAction,
  PerformanceTuningResult,
  OtherPackage,
  PermissionState,
  PrivateDnsResult,
  PrivateDnsState,
  PurchaseOutcome,
  TipOutcome,
  RebootMode,
  RebootResult,
  ReclaimUpdatesResult,
  RecoveryResult,
  RemoteWarmResult,
  TrimCachesResult,
  TrimMemoryResult,
  Safety,
  ScreenFrame,
  ScreenshotResult,
  SendTextResult,
  LaunchableApp,
  SetHomeAnyResult,
  SetLauncherResult,
  SnapshotApplyPlan,
  SnapshotDriftReport,
  SnapshotFile,
  SnapshotRestoreSelection,
  TweaksState,
  WirelessStatus,
  WriteResult,
  FindResult,
  ExportMode,
  ExportOutcome,
  ApkSetInspection,
  ImportPick,
  ImportPurpose,
  InstallApkResult,
  CompanionInstallResult,
  CompanionLaunchResult,
  CompanionReadiness,
  TvRuntimeInfo,
  UploadConflict,
  UploadOutcome,
  WakeResult,
} from "./types";

type PackageState = "enabled" | "disabled" | "missing";

/// The raw transport for telemetry reports themselves: never observed, never
/// logged, so a report can't trigger another report.
export const sendTelemetry: Send = (command, args) => invoke(command, args);

/// Hand a finished call to the anonymous-report observer. Fire-and-forget:
/// it can't change the call's result or turn a success into a throw.
function observe(command: string, args: Record<string, unknown> | undefined, value: unknown, error?: unknown) {
  try {
    observeCall(sendTelemetry, command, args, value, error);
  } catch {
    // Reporting is never the user's problem.
  }
}

async function call<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  const summary = summarizeArgs(args);
  const generation = connectionGeneration();
  try {
    const result = await invoke<T>(command, args);
    const ok = typeof result !== "object" || result === null ||
      (!("ok" in result) || result.ok !== false) && (!("connected" in result) || result.connected !== false);
    logCall(command, summary, ok);
    observe(command, args, result);
    return result;
  } catch (e) {
    const message = String(e);
    logCall(command, summary, false, message);
    // The backend already evicted the dead socket; let the session flip to
    // "lost" (and try one recovery) instead of leaving a green header up.
    if (isConnectionLostError(message)) emitConnectionLost(generation);
    observe(command, args, undefined, e);
    throw e;
  }
}

/// Like `call()`, for Remote's screen view, which asks for a frame about once
/// a second: a success is not a debug-log entry (it would push everything else
/// out of the ring buffer), a failure is.
async function quietCall<T>(command: string, args: Record<string, unknown>): Promise<T> {
  const generation = connectionGeneration();
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    const message = String(e);
    logCall(command, summarizeArgs(args), false, message);
    if (isConnectionLostError(message)) emitConnectionLost(generation);
    observe(command, args, undefined, e);
    throw e;
  }
}

export const api = {
  // ---- Wireless transport ----
  wirelessDiscover: () => call<DiscoveryResult>("wireless_discover"),
  wirelessPair: (host: string, port: number, code: string) =>
    call<ConnectResult>("wireless_pair", { host, port, code }),
  wirelessConnect: (host: string, port: number, requestId: number, expectedHardwareId?: string, recovery = false) =>
    call<ConnectResult>("wireless_connect", { host, port, requestId, ...(expectedHardwareId ? { expectedHardwareId } : {}), ...(recovery ? { recovery: true } : {}) }),
  wirelessConnectSelf: (requestId: number, port?: number) =>
    call<ConnectResult>("wireless_connect_self", { requestId, ...(port != null ? { port } : {}) }),
  tvRuntimeInfo: () => call<TvRuntimeInfo>("tv_runtime_info"),
  wirelessDisconnect: (requestId: number) => call<ConnectResult>("wireless_disconnect", { requestId }),
  wirelessCancelConnect: (requestId: number, canceledRequestId: number) =>
    call<void>("wireless_cancel_connect", { requestId, canceledRequestId }),
  wirelessStatus: () => call<WirelessStatus>("wireless_status"),
  phoneNetwork: () => call<{ state?: unknown; localSubnets?: unknown }>("phone_network"),

  // ---- Devices ----
  listDevices: () => call<Device[]>("list_devices"),
  deviceProfile: (serial: string) =>
    call<Device>("device_profile", { serial }),
  deviceMacAddress: (serial: string, host: string | null) =>
    call<DeviceMacAddress>("device_mac_address", { serial, host }),
  wakeDevice: (mac: string, host: string | null) =>
    call<WakeResult>("wake_device", { mac, host }),

  // ---- Health / catalog ----
  healthReport: (serial: string) =>
    call<HealthReport>("health_report", { serial }),
  mediaReport: (serial: string) => call<MediaCapabilities>("media_report", { serial }),
  resourceSample: (serial: string) => call<ResourceSample>("resource_sample", { serial }),
  networkCheck: (serial: string) =>
    call<NetworkCheckReport>("network_check", { serial }),
  crashDigest: (serial: string) =>
    call<CrashDigest>("crash_digest", { serial }),
  appListForDevice: (deviceType: DeviceType) =>
    call<AppEntry[]>("app_list_for_device", { deviceType }),
  packageStates: (serial: string, packages: string[]) =>
    call<Record<string, PackageState>>("package_states", { serial, packages }),

  // ---- Apps ----
  listOtherPackages: (serial: string, deviceType: DeviceType) =>
    call<OtherPackage[]>("list_other_packages", { serial, deviceType }),
  /// What this TV's user installed (`pm list packages -3`). Decides whether a
  /// review row suggests Uninstall; a failure leaves every source unknown.
  userInstalledPackages: (serial: string) =>
    call<string[]>("user_installed_packages", { serial }),
  listInstalledPackages: (serial: string) =>
    call<OtherPackage[]>("list_installed_packages", { serial }),
  disablePackage: (serial: string, pkg: string) =>
    call<ActionResult>("disable_package", { serial, package: pkg }),
  enablePackage: (serial: string, pkg: string) =>
    call<ActionResult>("enable_package", { serial, package: pkg }),
  uninstallPackage: (serial: string, pkg: string) =>
    call<ActionResult>("uninstall_package", { serial, package: pkg }),
  forceStop: (serial: string, pkg: string) =>
    call<ActionResult>("force_stop", { serial, package: pkg }),
  clearAppData: (serial: string, pkg: string) =>
    call<ActionResult>("clear_app_data", { serial, package: pkg }),
  /// Backend-audited protected / caution / unknown verdict for one package.
  safetyInfo: async (pkg: string): Promise<Safety> =>
    parseSafety(await call<unknown>("safety_info", { package: pkg })),
  /// Classify a *process* name from a memory report. Catalog-free on purpose —
  /// see the Rust doc on `process_safety_info`.
  processSafetyInfo: async (process: string): Promise<Safety> =>
    parseSafety(await call<unknown>("process_safety_info", { process })),
  /// Runtime permission state. Read-only, free.
  appPermissionState: (serial: string, pkg: string, permission: string) =>
    call<PermissionState>("app_permission_state", { serial, package: pkg, permission }),
  /// Grant/revoke a runtime permission. Pro (AppPermissionWrite).
  setAppPermission: (serial: string, pkg: string, permission: string, grant: boolean) =>
    call<ActionResult>("set_app_permission", { serial, package: pkg, permission, grant }),
  /// Set an appop to allow/ignore. Pro (AppPermissionWrite).
  setAppOp: (serial: string, pkg: string, op: string, allow: boolean) =>
    call<ActionResult>("set_app_op", { serial, package: pkg, op, allow }),
  /// Raw `appops get` mode string for one op. Read-only, free.
  getAppOp: (serial: string, pkg: string, op: string) =>
    call<string>("get_app_op", { serial, package: pkg, op }),
  /// Background appops status (`RUN_ANY_IN_BACKGROUND`, etc.). Read-only, free.
  appBackgroundState: (serial: string, pkg: string) =>
    call<import("./types").BackgroundRestrictionState>("app_background_state", {
      serial,
      package: pkg,
    }),
  /// Apply Keep asleep / Strict block / Wake up background restriction. Pro (AppPermissionWrite).
  setAppBackgroundRestriction: (
    serial: string,
    pkg: string,
    mode: import("./types").BackgroundRestrictionMode,
  ) =>
    call<import("./types").BackgroundRestrictionResult>("set_app_background_restriction", {
      serial,
      package: pkg,
      mode,
    }),
  /// Packages with `BOOT_COMPLETED` receivers. Read-only, free.
  bootPackages: (serial: string) =>
    call<string[]>("boot_packages", { serial }),
  /// Packages with recent background activity from `dumpsys procstats --hours 3`. Read-only, free.
  recentBackgroundPackages: (serial: string) =>
    call<import("./types").RecentBackgroundApp[]>("recent_background_packages", { serial }),

  // ---- Maintenance ----
  trimCaches: (serial: string) =>
    call<TrimCachesResult>("trim_caches", { serial }),
  trimMemory: (serial: string) =>
    call<TrimMemoryResult>("trim_memory", { serial }),
  listDisabledSystemUpdates: (serial: string) =>
    call<DisabledSystemUpdate[]>("list_disabled_system_updates", { serial }),
  reclaimDisabledSystemUpdates: (serial: string, packages: string[] | null = null) =>
    call<ReclaimUpdatesResult>("reclaim_disabled_system_updates", { serial, packages }),
  takeScreenshot: (serial: string) =>
    call<ScreenshotResult>("take_screenshot", { serial }),
  /// Remote's screen view: one PNG frame, nothing saved. Free, like a screenshot.
  captureScreenFrame: (serial: string) =>
    quietCall<ScreenFrame>("capture_screen_frame", { serial }),
  /// Emergency recovery: re-enable every disabled package on the TV.
  panicRecovery: (serial: string) =>
    call<RecoveryResult>("panic_recovery", { serial }),
  rebootDevice: (serial: string, mode: RebootMode) =>
    call<RebootResult>("reboot_device", { serial, mode }),

  // Native lease renewals are plumbing, not user actions or debug-log entries.
  remoteVolumeKeys: (enabled: boolean, owner: string) =>
    invoke<void>("remote_volume_keys", { enabled, owner }),

  // ---- Remote input ----
  sendKey: (serial: string, key: string, forceShell = false) =>
    call<SendTextResult>("send_key", { serial, key, forceShell }),
  sendText: (serial: string, text: string, forceShell = false) =>
    call<SendTextResult>("send_text", { serial, text, forceShell }),
  openSettings: (serial: string) =>
    call<SendTextResult>("open_settings", { serial }),
  volumeRoute: (serial: string) =>
    call<VolumeRoute>("volume_route", { serial }),
  openVolumeSetup: (serial: string) =>
    call<SendTextResult>("open_volume_setup", { serial }),
  listLaunchableApps: (serial: string) =>
    call<LaunchableApp[]>("list_launchable_apps", { serial }),
  getAppIcon: (serial: string, pkg: string, expectedHardwareId: string) =>
    call<AppIcon | null>("get_app_icon", { serial, package: pkg, expectedHardwareId }),
  launchApp: (serial: string, pkg: string) =>
    call<SendTextResult>("launch_app", { serial, package: pkg }),
  /// Nvidia-Shield-only remote locator (gated on device_type in the UI).
  findRemote: (serial: string) =>
    call<ConnectResult>("find_remote", { serial }),

  // ---- Android TV Remote Protocol v2 ----
  remote2Discover: (timeoutMs?: number) =>
    call<import("./remote2Types").Remote2Discovery>(
      "remote2_discover",
      timeoutMs !== undefined ? { timeoutMs } : undefined,
    ),
  remote2ListSaved: () =>
    call<import("./remote2Types").Remote2SavedTv[]>("remote2_list_saved"),
  remote2PairStart: (host: string, port?: number, advertisedName?: string | null) =>
    call<import("./remote2Types").Remote2PairStart>("remote2_pair_start", {
      host,
      ...(port !== undefined ? { port } : {}),
      ...(advertisedName ? { advertisedName } : {}),
    }),
  remote2PairFinish: (pairingId: string, code: string, name?: string | null) =>
    call<import("./remote2Types").Remote2SavedTv>("remote2_pair_finish", {
      pairingId,
      code,
      ...(name ? { name } : {}),
    }),
  remote2PairCancel: (pairingId: string) =>
    call<void>("remote2_pair_cancel", { pairingId }),
  remote2Connect: (
    tvId: import("./remote2Types").Remote2Id,
    generation: number,
    hostHint?: string,
  ) =>
    call<import("./remote2Types").Remote2ConnectResult>("remote2_connect", {
      tvId,
      generation,
      ...(hostHint ? { hostHint } : {}),
    }),
  remote2Disconnect: (generation: number) =>
    call<void>("remote2_disconnect", { generation }),
  remote2Status: () =>
    call<import("./remote2Types").Remote2Status>("remote2_status"),
  remote2SendKey: (
    tvId: import("./remote2Types").Remote2Id,
    generation: number,
    key: string,
    action: import("./remote2Types").Remote2KeyAction,
  ) =>
    call<import("./remote2Types").Remote2SendResult>("remote2_send_key", {
      tvId,
      generation,
      key,
      action,
    }),
  remote2SendText: (
    tvId: import("./remote2Types").Remote2Id,
    generation: number,
    text: string,
  ) =>
    call<import("./remote2Types").Remote2SendResult>("remote2_send_text", {
      tvId,
      generation,
      text,
    }),
  remote2LaunchApp: (
    tvId: import("./remote2Types").Remote2Id,
    generation: number,
    pkg: string,
  ) =>
    call<import("./remote2Types").Remote2SendResult>("remote2_launch_app", {
      tvId,
      generation,
      package: pkg,
    }),
  remote2Rename: (tvId: import("./remote2Types").Remote2Id, name: string) =>
    call<import("./remote2Types").Remote2SavedTv>("remote2_rename", {
      tvId,
      name,
    }),
  remote2Forget: (tvId: import("./remote2Types").Remote2Id) =>
    call<void>("remote2_forget", { tvId }),
  remote2VerifyAdbLink: (
    tvId: import("./remote2Types").Remote2Id,
    serial: string,
  ) =>
    call<import("./remote2Types").Remote2LinkResult>("remote2_verify_adb_link", {
      tvId,
      serial,
    }),
  remote2TakeLaunchTarget: () =>
    call<import("./remote2Types").Remote2LaunchTarget | null>(
      "remote2_take_launch_target",
    ),

  // ---- Optimize ----
  prepareOptimize: (serial: string, deviceType: DeviceType, mode: OptimizeMode) =>
    call<OptimizePlan>("prepare_optimize", { serial, deviceType, mode }),
  applyPerformanceSettings: (
    serial: string,
    profile: PerformanceProfile,
  ) =>
    call<PerformanceResult>("apply_performance_settings", {
      serial,
      profile,
    }),

  // ---- App detail / catalog extras ----
  appMemoryMap: (serial: string) =>
    call<Record<string, number>>("app_memory_map", { serial }),
  appUsageMap: (serial: string) =>
    call<Record<string, AppUsage>>("app_usage_map", { serial }),
  /// Installed storage per package from one `dumpsys diskstats`. Read-only, free.
  appStorageMap: (serial: string) =>
    call<Record<string, AppStorage>>("app_storage_map", { serial }),
  /// One package's APK size (`pm path` + `stat`), for a package diskstats has
  /// no row for. Data and cache come back null. Read-only, free.
  appApkSize: (serial: string, pkg: string) =>
    call<AppStorage>("app_apk_size", { serial, package: pkg }),
  openPlayStore: (serial: string, pkg: string) =>
    call<ActionResult>("open_play_store", { serial, package: pkg }),
  openAppDetails: (serial: string, pkg: string) =>
    call<ActionResult>("open_app_details", { serial, package: pkg }),
  openFireOsSetting: (serial: string, setting: import("./types").FireOsSetting) =>
    call<ActionResult>("open_fire_os_setting", { serial, setting }),
  listFireOsUninstallableApps: (serial: string) =>
    call<import("./types").FireOsUninstallableReport>("list_fire_os_uninstallable_apps", {
      serial,
    }),
  reinstallExisting: (serial: string, pkg: string) =>
    call<ActionResult>("reinstall_existing", { serial, package: pkg }),

  // ---- Launcher (4.2) — set/disable are Pro (LauncherTakeover) ----
  listLaunchers: (serial: string) =>
    call<LauncherStatus[]>("list_launchers", { serial }),
  currentLauncher: (serial: string) =>
    call<CurrentLauncher>("current_launcher", { serial }),
  channelProviderDisabled: (serial: string) =>
    call<boolean>("channel_provider_disabled", { serial }),
  /// `set_default_launcher` takes a per-step progress Channel in core. Pass a
  /// callback to narrate the multi-second switch, or omit for a no-op channel.
  setDefaultLauncher: (
    serial: string,
    pkg: string,
    allowStockDisable = false,
    onProgress?: (msg: string) => void,
  ) => {
    const channel = new Channel<string>();
    if (onProgress) channel.onmessage = onProgress;
    return call<SetLauncherResult>("set_default_launcher", {
      serial,
      package: pkg,
      allowStockDisable,
      onProgress: channel,
    });
  },
  disableLauncher: (serial: string, pkg: string) =>
    call<ActionResult>("disable_launcher", { serial, package: pkg }),
  /// Turn off an enabled Setup Wraith while stock is already disabled. Pro.
  disableSetupHelper: (serial: string, pkg: string) =>
    call<ActionResult>("disable_setup_helper", { serial, package: pkg }),
  /// Advanced picker: try any app as Home. Never disables anything. Pro.
  setHomeAny: (serial: string, pkg: string, activity: string | null = null) =>
    call<SetHomeAnyResult>("set_home_any", { serial, package: pkg, activity }),
  /// The explicit, confirmed step that hands Home from stock to `target`. Pro.
  disableStockLauncher: (serial: string, target: string) =>
    call<SetLauncherResult>("disable_stock_launcher", { serial, target }),
  /// Fire OS detection and accessibility-service launcher state. Free.
  fireOsLauncherStatus: (serial: string) =>
    call<import("./types").FireOsLauncherStatus>("fire_os_launcher_status", { serial }),
  /// Enable a supported launcher's accessibility service on Fire OS. Pro.
  enableFireOsLauncher: (serial: string, pkg: string) =>
    call<import("./types").FireOsLauncherActionResult>("enable_fire_os_launcher", {
      serial,
      package: pkg,
    }),
  /// Turn off a launcher's Fire OS accessibility service (undo). Free.
  disableFireOsLauncher: (serial: string, pkg: string) =>
    call<import("./types").FireOsLauncherActionResult>("disable_fire_os_launcher", {
      serial,
      package: pkg,
    }),
  /// Verify and install a staged Fire OS launcher APK on the TV. Free.
  installVerifiedLauncherApk: (serial: string, pkg: string, batch: string) =>
    call<import("./types").InstallApkResult>("install_verified_launcher_apk", {
      serial,
      package: pkg,
      batch,
    }),

  // ---- Tweaks (5.1) — writes are Pro (TweaksWrite) ----
  getTweaks: (serial: string) => call<TweaksState>("get_tweaks", { serial }),
  writeSetting: (serial: string, namespace: string, key: string, value: string) =>
    call<WriteResult>("write_setting", { serial, namespace, key, value }),
  getDisplayScaling: (serial: string) =>
    call<CurrentDisplayScaling>("get_display_scaling", { serial }),
  setDisplayScaling: (serial: string, preset: DisplayScalePreset) =>
    call<DisplayScaleResult>("set_display_scaling", { serial, preset }),
  getPrivateDns: (serial: string) =>
    call<PrivateDnsState>("get_private_dns", { serial }),
  setPrivateDns: (serial: string, mode: string, hostname?: string) =>
    call<PrivateDnsResult>("set_private_dns", { serial, mode, hostname }),
  setPerformanceTuning: (serial: string, action: PerformanceTuningAction) =>
    call<PerformanceTuningResult>("set_performance_tuning", { serial, action }),

  // ---- Snapshots (5.2) — all Pro (Snapshot) ----
  listSnapshots: () => call<SnapshotFile[]>("list_snapshots"),
  saveSnapshot: (serial: string, deviceName: string, label?: string) =>
    call<SnapshotFile>("save_snapshot", { serial, deviceName, label }),
  previewApply: (serial: string, snapshotPath: string) =>
    call<SnapshotApplyPlan>("preview_apply", { serial, snapshotPath }),
  checkSnapshotDrift: (serial: string, snapshotPath: string) =>
    call<SnapshotDriftReport>("check_snapshot_drift", { serial, snapshotPath }),
  applySnapshot: (
    serial: string,
    snapshotPath: string,
    selection?: SnapshotRestoreSelection,
  ) =>
    call<ApplyResult>(
      "apply_snapshot",
      selection ? { serial, snapshotPath, selection } : { serial, snapshotPath },
    ),
  deleteSnapshot: (snapshotPath: string) =>
    call<void>("delete_snapshot", { snapshotPath }),
  snapshotDirPath: () => call<string>("snapshot_dir_path"),

  // ---- Devices hub (7.1) ----
  reportAll: () => call<DeviceReport[]>("report_all"),
  renameDevice: (serial: string, name: string) =>
    call<ActionResult>("rename_device", { serial, name }),

  // ---- Licensing ----
  getEntitlement: () => call<Entitlement>("get_entitlement"),
  freeDisableStatus: () => call<FreeDisableStatus>("free_disable_status"),
  activateLicense: (key: string) =>
    call<Entitlement>("activate_license", { key }),
  licenseInfo: () => call<LicenseInfo | null>("license_info"),
  billingStatus: () => call<BillingStatus>("billing_status"),
  billingRefresh: (force = false) => call<BillingStatus>("billing_refresh", { force }),
  billingPurchase: () => call<PurchaseOutcome>("billing_purchase", {}),
  billingTip: (productId: string) => call<TipOutcome>("billing_tip", { productId }),

  // ---- File transfer (7.2) ----
  listRemoteDir: (serial: string, path: string) =>
    call<FileEntry[]>("list_remote_dir", { serial, path }),
  pullFile: (serial: string, remotePath: string) =>
    call<PulledFile>("pull_file", { serial, remotePath }),
  /// Save a copy (Android's file picker) or Share (the share sheet) for one screenshot or
  /// copied file. Nothing leaves the phone unless the user completes the system UI.
  exportFile: (path: string, mode: ExportMode) =>
    call<ExportOutcome>("export_file", { path, mode }),
  /// Android's file picker: the picked files are copied into the app for one upload or
  /// install and referred to by an opaque batch id. Nothing reaches the TV here.
  importPick: (purpose: ImportPurpose) => call<ImportPick>("import_pick", { purpose }),
  discardImport: (batch: string) => call<void>("discard_import", { batch }),
  uploadConflicts: (serial: string, batch: string, remoteDir: string) =>
    call<UploadConflict[]>("upload_conflicts", { serial, batch, remoteDir }),
  uploadImported: (serial: string, expectedHardwareId: string, batch: string, index: number, remoteDir: string, overwrite: boolean) =>
    call<UploadOutcome>("upload_imported", { serial, expectedHardwareId, batch, index, remoteDir, overwrite }),
  inspectImportedApks: (serial: string, batch: string) =>
    call<ApkSetInspection>("inspect_imported_apks", { serial, batch }),
  installImportedApks: (serial: string, batch: string) =>
    call<InstallApkResult>("install_imported_apks", { serial, batch }),
  companionStatus: (serial: string) =>
    call<CompanionReadiness>("companion_status", { serial }),
  launchCompanionOnTv: (serial: string) =>
    call<CompanionLaunchResult>("launch_companion_on_tv", { serial }),
  installCompanionApk: (
    serial: string,
    batch: string,
    expectedSha256?: string,
    launchAfter = true,
  ) =>
    call<CompanionInstallResult>("install_companion_apk", {
      serial,
      batch,
      ...(expectedSha256 ? { expectedSha256 } : {}),
      launchAfter,
    }),

  // ---- Backups (7.3) ----
  backupApk: (serial: string, pkg: string) =>
    call<BackupEntry>("backup_apk", { serial, package: pkg }),
  restoreApkBackup: (serial: string, backupPath: string) =>
    call<ActionResult>("restore_apk_backup", { serial, backupPath }),
  listBackups: () => call<BackupEntry[]>("list_backups"),

  // ---- Debug ----
  readDebugLog: () => call<string>("read_debug_log"),
  collectDiagnostics: (serial: string | null, publicReport = false) =>
    call<string>("collect_diagnostics", { serial, ...(publicReport ? { publicReport } : {}) }),
  /// The redacted summary Send will upload, built once (it reads the TV).
  prepareBugReport: (serial: string | null, history: ConnectionStep[]) =>
    call<BugReportSummary>("prepare_bug_report", { serial, history }),
  /// The description as Send would upload it with summary `id`. Reads no TV.
  redactBugNote: (id: number, note: string) => call<string | null>("redact_bug_note", { id, note }),
  /// Uploads summary `id` exactly as prepared, with the description.
  sendBugReport: (id: number, note: string) => call<BugReportResult>("send_bug_report", { id, note }),
  /// Checks the unreviewed-app records and writes the text Send uploads.
  prepareAppReview: (records: AppReviewRecord[], truncated: boolean) =>
    call<AppReviewPreview>("prepare_app_review", { records, truncated }),
  /// Uploads prepared text `id` exactly as previewed.
  sendAppReview: (id: number) => call<AppReviewResult>("send_app_review", { id }),
  readDeviceLogs: (serial: string, options: DeviceLogOptions) =>
    call<DeviceLogResult>("read_device_logs", { serial, options }),
  /// Expert shell (Pro). The debug log redacts `command`.
  runShell: (serial: string, command: string) =>
    call<ShellRunResult>("run_shell", { serial, command }),

  // ---- Anonymous reports ----
  telemetrySettings: () => call<TelemetrySettings>("telemetry_settings"),
  setTelemetryEnabled: (enabled: boolean) =>
    call<TelemetrySettings>("set_telemetry_enabled", { enabled }),
  dismissTelemetryNotice: () => call<TelemetrySettings>("dismiss_telemetry_notice"),
  telemetryAction: (
    action: string,
    serial: string | null,
    ok: boolean,
    errorCode: string | null,
    message: string | null,
  ) => call<void>("telemetry_action", { action, serial, ok, errorCode, message }),
  telemetryError: (errorCode: string, message: string, action: string | null, serial: string | null) =>
    call<void>("telemetry_error", { errorCode, message, action, serial }),

  /// Delete one APK backup from the app's scoped storage (path-confined to the
  /// backups dir backend-side). The TV is not touched.
  deleteBackup: (backupPath: string) =>
    call<ActionResult>("delete_backup", { backupPath }),

  /// Start the scrcpy control channel ahead of the first press so the cold
  /// start isn't charged to the user's first button. Idempotent; resolves with
  /// the transport the next press will actually use.
  remoteWarm: (serial: string) =>
    call<RemoteWarmResult>("remote_warm", { serial }),

  /// App-files catalog search under /sdcard. Directories that could not be
  /// searched come back in `unsearched`, distinct from no matches.
  findFiles: (serial: string, dirs: string[], pattern: string) =>
    call<FindResult>("find_files", { serial, dirs, pattern }),
  /// Delete a file or folder on the TV. /sdcard-confined backend-side.
  /// USB drives and SD cards mounted as portable storage, at `/storage/<uuid>`.
  listStorageVolumes: (serial: string) =>
    call<StorageVolume[]>("list_storage_volumes", { serial }),
  deletePath: (serial: string, path: string) =>
    call<ActionResult>("delete_path", { serial, path }),

  /// Hand a web link to the phone's browser. Only http(s) is accepted here as
  /// well as in the capability scope, so a catalog or report URL can never
  /// launch some other scheme handler. The one exception is a mailto: draft
  /// to the support address (Report a bug › Email).
  openUrl: (url: string) => {
    let protocol = "";
    let mailbox = "";
    try {
      ({ protocol, pathname: mailbox } = new URL(url));
    } catch {
      // Falls through to the rejection below.
    }
    const supportMail = protocol === "mailto:" && mailbox === SUPPORT_EMAIL;
    if (protocol !== "https:" && protocol !== "http:" && !supportMail) {
      return Promise.reject(new Error("Only web links can be opened."));
    }
    return call<void>("plugin:opener|open_url", { url });
  },
};
