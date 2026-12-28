// Typed wrappers around Tauri's `invoke()`. Single point of contact with the
// Rust backend — every command goes through here.

import { invoke as tauriInvoke, Channel } from "@tauri-apps/api/core";
import { parseSafety } from "../../shared/safety";
import type { VolumeRoute } from "../../shared/volume-route";
import {
  observeCall,
  type DiagnosticsUploadResult,
  type Send,
  type TelemetryAction,
  type TelemetrySettings,
} from "../../shared/telemetry";
import type {
  ActionResult,
  AdbEngine,
  AdbEngineStatus,
  AdbStatus,
  AppEntry,
  ApplyResult,
  BackupApkResult,
  CloneAppResult,
  ConnectResult,
  CrashDigest,
  DeviceMacAddress,
  DisabledSystemUpdate,
  WakeResult,
  ForgetResult,
  RepromptResult,
  ApprovalResult,
  PairedConnectProbe,
  PairResult,
  PairedConnectResult,
  CurrentDisplayScaling,
  CurrentLauncher,
  Device,
  DeviceReport,
  DeviceStatus,
  DeviceLogOptions,
  DeviceLogResult,
  DeviceType,
  DiscoveredApk,
  DisplayScalePreset,
  DisplayScaleResult,
  FileEntry,
  StorageVolume,
  FileTransferResult,
  FindResult,
  HealthReport,
  InstallApkResult,
  InstallResult,
  CompanionInstallResult,
  CompanionLaunchResult,
  CompanionReadiness,
  LocalNetworkAccess,
  LauncherStatus,
  MediaCapabilities,
  NetworkCheckReport,
  OptimizeMode,
  OptimizePlan,
  OtherPackage,
  PerformanceProfile,
  PerformanceResult,
  PerformanceTuningAction,
  PerformanceTuningResult,
  PrivateDnsResult,
  PrivateDnsState,
  RebootMode,
  RebootResult,
  ReclaimUpdatesResult,
  RecoveryResult,
  ResourceSample,
  RestartResult,
  TrimCachesResult,
  TrimMemoryResult,
  StopAdbOnQuit,
  Safety,
  ScanNetworks,
  ScanResult,
  ScreenshotResult,
  ScreenFrame,
  SendTextResult,
  LaunchableApp,
  SetHomeAnyResult,
  SetLauncherResult,
  SettingNamespace,
  ShellRunResult,
  SnapshotApplyPlan,
  SnapshotDriftReport,
  SnapshotFile,
  SnapshotRestoreSelection,
  TweaksState,
  UpdateChannel,
  UpdateInfo,
  WriteResult,
} from "./types";

/// Every backend call goes through here so each finished call can be
/// reported (fire-and-forget) for the anonymous reports. Reporting never
/// changes what the caller gets back or throws.
async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  let value: T;
  try {
    value = await tauriInvoke<T>(command, args);
  } catch (error) {
    observeCall(send, command, args, undefined, error ?? "unknown error");
    throw error;
  }
  observeCall(send, command, args, value);
  return value;
}

/// Raw sender for telemetry reports themselves, so they are never observed.
export const send: Send = (command, args) => tauriInvoke(command, args);

export const api = {
  telemetrySettings: () => invoke<TelemetrySettings>("telemetry_settings"),
  setTelemetryEnabled: (enabled: boolean) =>
    invoke<TelemetrySettings>("set_telemetry_enabled", { enabled }),
  dismissTelemetryNotice: () => invoke<TelemetrySettings>("dismiss_telemetry_notice"),
  uploadDiagnostics: () => invoke<DiagnosticsUploadResult>("upload_diagnostics"),
  sendBugReport: (note: string) => invoke<DiagnosticsUploadResult>("send_bug_report", { note }),
  telemetryAction: (
    action: TelemetryAction,
    serial: string | null,
    ok: boolean,
    errorCode: string | null = null,
    message: string | null = null,
  ) => invoke<void>("telemetry_action", { action, serial, ok, errorCode, message }),
  telemetryError: (
    errorCode: string,
    message: string,
    action: TelemetryAction | null = null,
    serial: string | null = null,
  ) => invoke<void>("telemetry_error", { errorCode, message, action, serial }),

  readDeviceLogs: (serial: string, options: DeviceLogOptions) =>
    invoke<DeviceLogResult>("read_device_logs", { serial, options }),
  adbStatus: () => invoke<AdbStatus>("adb_status"),
  checkForUpdate: () => invoke<UpdateInfo>("check_for_update"),
  /// "flatpak" or "package" when Flatpak or a system package manager delivers
  /// updates and the in-app updater must not run.
  updateChannel: () => invoke<UpdateChannel>("update_channel"),
  installAdb: () => invoke<InstallResult>("install_adb"),
  restartAdb: () => invoke<RestartResult>("restart_adb"),
  adbEngine: () => invoke<AdbEngineStatus>("adb_engine"),
  setAdbEngine: (engine: AdbEngine) => invoke<AdbEngineStatus>("set_adb_engine", { engine }),
  /// `target`: an IP[:port] the app itself should try to reach as well.
  localNetworkAccess: (target: string | null = null) =>
    invoke<LocalNetworkAccess>("local_network_access", { target }),
  openLocalNetworkSettings: () => invoke<void>("open_local_network_settings"),
  stopAdbOnQuit: () => invoke<StopAdbOnQuit>("get_stop_adb_on_quit"),
  setStopAdbOnQuit: (enabled: boolean, generation: number) =>
    invoke<StopAdbOnQuit>("set_stop_adb_on_quit", { enabled, generation }),
  /// `network`: a subnet from `listScanNetworks`, or null for every network.
  scanNetwork: (network: string | null = null) => invoke<ScanResult>("scan_network", { network }),
  listScanNetworks: () => invoke<ScanNetworks>("list_scan_networks"),
  reportAll: () => invoke<DeviceReport[]>("report_all"),

  listDevices: () => invoke<Device[]>("list_devices"),
  deviceProfile: (serial: string) =>
    invoke<Device>("device_profile", { serial }),

  connectDevice: (address: string) =>
    invoke<ConnectResult>("connect_device", { address }),
  /// A saved TV's wake-and-retry dial: each attempt goes unreported, and
  /// `reportConnect` reports the one outcome the user saw.
  connectDeviceQuietly: (address: string) =>
    tauriInvoke<ConnectResult>("connect_device", { address }),
  reportConnect: (address: string, outcome: { value: unknown } | { error: unknown }) =>
    "error" in outcome
      ? observeCall(send, "connect_device", { address }, undefined, outcome.error ?? "unknown error")
      : observeCall(send, "connect_device", { address }, outcome.value),
  /// Never fails on the device side: an unreadable MAC comes back null.
  deviceMacAddress: (serial: string, host: string | null) =>
    invoke<DeviceMacAddress>("device_mac_address", { serial, host }),
  /// Best-effort Wake-on-LAN. Only Connect on a saved row calls this.
  wakeDevice: (mac: string, host: string | null) =>
    invoke<WakeResult>("wake_device", { mac, host }),
  disconnectDevice: (serial: string) =>
    invoke<ConnectResult>("disconnect_device", { serial }),
  pairDevice: (pairAddress: string, pin: string) =>
    invoke<PairResult>("pair_device", { pairAddress, pin }),
  forgetDevice: (serial: string) =>
    invoke<ForgetResult>("forget_device", { serial }),
  repromptDevice: (serial: string) =>
    invoke<RepromptResult>("reprompt_device", { serial }),
  requestDeviceApproval: (serial: string) =>
    invoke<ApprovalResult>("request_device_approval", { serial }),
  cancelDeviceApproval: (serial: string) =>
    invoke<void>("cancel_device_approval", { serial }),
  /// One transport's state from `adb devices` alone: cheap enough to poll.
  transportState: (serial: string) =>
    invoke<DeviceStatus | null>("transport_state", { serial }),
  probePairedConnect: (pairAddress: string, instance: string | null) =>
    invoke<PairedConnectProbe>("probe_paired_connect", { pairAddress, instance }),
  connectPaired: (address: string, instance: string) =>
    invoke<PairedConnectResult>("connect_paired", { address, instance }),
  localAddressFor: (host: string) =>
    invoke<string | null>("local_address_for", { host }),
  renameDevice: (serial: string, name: string) =>
    invoke<ActionResult>("rename_device", { serial, name }),

  healthReport: (serial: string) =>
    invoke<HealthReport>("health_report", { serial }),
  appListForDevice: (deviceType: DeviceType) =>
    invoke<AppEntry[]>("app_list_for_device", { deviceType }),

  listLaunchers: (serial: string) =>
    invoke<LauncherStatus[]>("list_launchers", { serial }),
  currentLauncher: (serial: string) =>
    invoke<CurrentLauncher>("current_launcher", { serial }),
  channelProviderDisabled: (serial: string) =>
    invoke<boolean>("channel_provider_disabled", { serial }),
  setDefaultLauncher: (
    serial: string,
    pkg: string,
    allowStockDisable = false,
    onProgress?: Channel<string>,
  ) =>
    invoke<SetLauncherResult>("set_default_launcher", {
      serial,
      package: pkg,
      allowStockDisable,
      // The command always expects a progress channel; callers that don't care
      // (e.g. the enable-then-restore path) get a throwaway one.
      onProgress: onProgress ?? new Channel<string>(),
    }),
  disableLauncher: (serial: string, pkg: string) =>
    invoke<ActionResult>("disable_launcher", { serial, package: pkg }),
  disableSetupHelper: (serial: string, pkg: string) =>
    invoke<ActionResult>("disable_setup_helper", { serial, package: pkg }),
  setHomeAny: (serial: string, pkg: string, activity: string | null = null) =>
    invoke<SetHomeAnyResult>("set_home_any", { serial, package: pkg, activity }),
  disableStockLauncher: (serial: string, target: string) =>
    invoke<SetLauncherResult>("disable_stock_launcher", { serial, target }),
  fireOsLauncherStatus: (serial: string) =>
    invoke<import("$lib/types").FireOsLauncherStatus>("fire_os_launcher_status", { serial }),
  enableFireOsLauncher: (serial: string, pkg: string) =>
    invoke<import("$lib/types").FireOsLauncherActionResult>("enable_fire_os_launcher", {
      serial,
      package: pkg,
    }),
  disableFireOsLauncher: (serial: string, pkg: string) =>
    invoke<import("$lib/types").FireOsLauncherActionResult>("disable_fire_os_launcher", {
      serial,
      package: pkg,
    }),
  openAppDetails: (serial: string, pkg: string) =>
    invoke<ActionResult>("open_app_details", { serial, package: pkg }),
  openFireOsSetting: (serial: string, setting: import("$lib/types").FireOsSetting) =>
    invoke<ActionResult>("open_fire_os_setting", { serial, setting }),
  listFireOsUninstallableApps: (serial: string) =>
    invoke<import("$lib/types").FireOsUninstallableReport>("list_fire_os_uninstallable_apps", {
      serial,
    }),

  takeScreenshot: (serial: string) =>
    invoke<ScreenshotResult>("take_screenshot", { serial }),
  captureScreenFrame: (serial: string) =>
    invoke<ScreenFrame>("capture_screen_frame", { serial }),
  forceStop: (serial: string, pkg: string) =>
    invoke<ActionResult>("force_stop", { serial, package: pkg }),

  disablePackage: (serial: string, pkg: string) =>
    invoke<ActionResult>("disable_package", { serial, package: pkg }),
  enablePackage: (serial: string, pkg: string) =>
    invoke<ActionResult>("enable_package", { serial, package: pkg }),
  uninstallPackage: (serial: string, pkg: string) =>
    invoke<ActionResult>("uninstall_package", { serial, package: pkg }),
  reinstallExisting: (serial: string, pkg: string) =>
    invoke<ActionResult>("reinstall_existing", { serial, package: pkg }),
  openPlayStore: (serial: string, pkg: string) =>
    invoke<ActionResult>("open_play_store", { serial, package: pkg }),
  packageStates: (serial: string, packages: string[]) =>
    invoke<Record<string, "enabled" | "disabled" | "missing">>(
      "package_states",
      { serial, packages },
    ),
  appPermissionState: (serial: string, pkg: string, permission: string) =>
    invoke<"granted" | "revoked" | "missing">("app_permission_state", {
      serial,
      package: pkg,
      permission,
    }),
  setAppPermission: (serial: string, pkg: string, permission: string, grant: boolean) =>
    invoke<ActionResult>("set_app_permission", {
      serial,
      package: pkg,
      permission,
      grant,
    }),
  listOtherPackages: (serial: string, deviceType: DeviceType) =>
    invoke<OtherPackage[]>("list_other_packages", { serial, deviceType }),
  /// What this TV's user installed (`pm list packages -3`). Decides whether a
  /// review row suggests Uninstall; a failure leaves every source unknown.
  userInstalledPackages: (serial: string) =>
    invoke<string[]>("user_installed_packages", { serial }),
  /// Every installed package, catalogued ones included. Used to confirm that a
  /// process name from a memory report really is an installed package before
  /// the catalog's verdict is applied to it.
  listInstalledPackages: (serial: string) =>
    invoke<OtherPackage[]>("list_installed_packages", { serial }),
  /// First attempt in Health before falling back to an observable retry, so
  /// a transient glitch that immediately recovers does not emit an error report.
  listInstalledPackagesQuietly: (serial: string) =>
    tauriInvoke<OtherPackage[]>("list_installed_packages", { serial }),
  appMemoryMap: (serial: string) =>
    invoke<Record<string, number>>("app_memory_map", { serial }),
  appUsageMap: (serial: string) =>
    invoke<Record<string, import("$lib/types").AppUsage>>("app_usage_map", { serial }),
  /// Installed storage per package from one `dumpsys diskstats`.
  appStorageMap: (serial: string) =>
    invoke<Record<string, import("$lib/types").AppStorage>>("app_storage_map", { serial }),
  /// One package's APK size (`pm path` + `stat`), for a package diskstats has
  /// no row for. Data and cache come back null.
  appApkSize: (serial: string, pkg: string) =>
    invoke<import("$lib/types").AppStorage>("app_apk_size", { serial, package: pkg }),
  appBackgroundState: (serial: string, pkg: string) =>
    invoke<import("$lib/types").BackgroundRestrictionState>("app_background_state", {
      serial,
      package: pkg,
    }),
  setAppBackgroundRestriction: (
    serial: string,
    pkg: string,
    mode: import("$lib/types").BackgroundRestrictionMode,
  ) =>
    invoke<import("$lib/types").BackgroundRestrictionResult>("set_app_background_restriction", {
      serial,
      package: pkg,
      mode,
    }),
  bootPackages: (serial: string) => invoke<string[]>("boot_packages", { serial }),
  recentBackgroundPackages: (serial: string) =>
    invoke<import("$lib/types").RecentBackgroundApp[]>("recent_background_packages", { serial }),
  safetyInfo: async (pkg: string): Promise<Safety> =>
    parseSafety(await invoke<unknown>("safety_info", { package: pkg })),
  /// Classify a *process* name from a memory report. Catalog-free on purpose —
  /// see the Rust doc on `process_safety_info`.
  processSafetyInfo: async (process: string): Promise<Safety> =>
    parseSafety(await invoke<unknown>("process_safety_info", { process })),
  trimCaches: (serial: string) => invoke<TrimCachesResult>("trim_caches", { serial }),
  trimMemory: (serial: string) => invoke<TrimMemoryResult>("trim_memory", { serial }),
  networkCheck: (serial: string) => invoke<NetworkCheckReport>("network_check", { serial }),
  crashDigest: (serial: string) => invoke<CrashDigest>("crash_digest", { serial }),
  clearAppData: (serial: string, pkg: string) =>
    invoke<ActionResult>("clear_app_data", { serial, package: pkg }),
  listDisabledSystemUpdates: (serial: string) =>
    invoke<DisabledSystemUpdate[]>("list_disabled_system_updates", { serial }),
  reclaimDisabledSystemUpdates: (serial: string, packages: string[] | null = null) =>
    invoke<ReclaimUpdatesResult>("reclaim_disabled_system_updates", { serial, packages }),
  remoteOpen: (serial: string) => invoke<{ generation: string }>("remote_open", { serial }),
  remoteClose: (serial: string, generation: string) => invoke<void>("remote_close", { serial, generation }),
  sendText: (serial: string, text: string, forceShell = false, generation?: string) =>
    invoke<SendTextResult>("send_text", { serial, text, forceShell, generation }),
  sendKey: (serial: string, key: string, forceShell = false, generation?: string) =>
    invoke<SendTextResult>("send_key", { serial, key, forceShell, generation }),
  openSettings: (serial: string, generation?: string) =>
    invoke<SendTextResult>("open_settings", { serial, generation }),
  volumeRoute: (serial: string) => invoke<VolumeRoute>("volume_route", { serial }),
  openVolumeSetup: (serial: string, generation?: string) =>
    invoke<SendTextResult>("open_volume_setup", { serial, generation }),
  listLaunchableApps: (serial: string) => invoke<LaunchableApp[]>("list_launchable_apps", { serial }),
  launchApp: (serial: string, pkg: string, generation?: string) =>
    invoke<SendTextResult>("launch_app", { serial, package: pkg, generation }),
  findRemote: (serial: string) => invoke<ActionResult>("find_remote", { serial }),

  installApk: (serial: string, apkPath: string, reinstall = true) =>
    invoke<InstallApkResult>("install_apk", { serial, apkPath, reinstall }),
  installVerifiedLauncherApk: (serial: string, pkg: string, apkPath: string) =>
    invoke<InstallApkResult>("install_verified_launcher_apk", {
      serial,
      package: pkg,
      apkPath,
    }),
  backupApk: (serial: string, pkg: string, destDir: string) =>
    invoke<BackupApkResult>("backup_apk", { serial, package: pkg, destDir }),
  cloneApp: (sourceSerial: string, targetSerial: string, pkg: string) =>
    invoke<CloneAppResult>("clone_app", { sourceSerial, targetSerial, package: pkg }),

  listDir: (serial: string, path: string, allowSystem = false) =>
    invoke<FileEntry[]>("list_dir", { serial, path, allowSystem }),
  pullFile: (serial: string, remotePath: string, localDir: string, allowSystem = false) =>
    invoke<FileTransferResult>("pull_file", { serial, remotePath, localDir, allowSystem }),
  pushFile: (serial: string, localPath: string, remoteDir: string, allowSystem = false) =>
    invoke<FileTransferResult>("push_file", { serial, localPath, remoteDir, allowSystem }),
  /// USB drives and SD cards mounted as portable storage, at `/storage/<uuid>`.
  listStorageVolumes: (serial: string) =>
    invoke<StorageVolume[]>("list_storage_volumes", { serial }),
  deletePath: (serial: string, path: string, allowSystem = false) =>
    invoke<FileTransferResult>("delete_path", { serial, path, allowSystem }),
  findFiles: (serial: string, dirs: string[], pattern: string) =>
    invoke<FindResult>("find_files", { serial, dirs, pattern }),
  copyFileToDevice: (sourceSerial: string, remotePath: string, targetSerial: string, targetDir: string) =>
    invoke<FileTransferResult>("copy_file_to_device", { sourceSerial, remotePath, targetSerial, targetDir }),
  inspectApk: (serial: string, path: string) =>
    invoke<import("$lib/types").ApkInspection>("inspect_apk", { serial, path }),
  listApksInFolder: (folder: string) =>
    invoke<DiscoveredApk[]>("list_apks_in_folder", { folder }),
  companionStatus: (serial: string) =>
    invoke<CompanionReadiness>("companion_status", { serial }),
  launchCompanionOnTv: (serial: string) =>
    invoke<CompanionLaunchResult>("launch_companion_on_tv", { serial }),
  installCompanionApk: (
    serial: string,
    apkPath: string,
    expectedSha256?: string,
    launchAfter = true,
  ) =>
    invoke<CompanionInstallResult>("install_companion_apk", {
      serial,
      apkPath,
      ...(expectedSha256 ? { expectedSha256 } : {}),
      launchAfter,
    }),

  listSnapshots: () => invoke<SnapshotFile[]>("list_snapshots"),
  saveSnapshot: (serial: string, deviceName: string, label: string | null = null) =>
    invoke<SnapshotFile>("save_snapshot", { serial, deviceName, label }),
  previewApply: (serial: string, snapshotPath: string) =>
    invoke<SnapshotApplyPlan>("preview_apply", { serial, snapshotPath }),
  checkSnapshotDrift: (serial: string, snapshotPath: string) =>
    invoke<SnapshotDriftReport>("check_snapshot_drift", { serial, snapshotPath }),
  applySnapshot: (
    serial: string,
    snapshotPath: string,
    selection?: SnapshotRestoreSelection,
  ) =>
    invoke<ApplyResult>(
      "apply_snapshot",
      selection ? { serial, snapshotPath, selection } : { serial, snapshotPath },
    ),
  deleteSnapshot: (snapshotPath: string) =>
    invoke<void>("delete_snapshot", { snapshotPath }),
  snapshotDirPath: () => invoke<string>("snapshot_dir_path"),
  /// Writes a "Report this app" file where the user chose in the save dialog.
  saveAppReport: (path: string, contents: string) =>
    invoke<void>("save_app_report", { path, contents }),

  panicRecovery: (serial: string) =>
    invoke<RecoveryResult>("panic_recovery", { serial }),
  rebootDevice: (serial: string, mode: RebootMode) =>
    invoke<RebootResult>("reboot_device", { serial, mode }),

  mediaReport: (serial: string) =>
    invoke<MediaCapabilities>("media_report", { serial }),
  resourceSample: (serial: string) => invoke<ResourceSample>("resource_sample", { serial }),
  runShell: (serial: string, command: string) =>
    invoke<ShellRunResult>("run_shell", { serial, command }),

  getTweaks: (serial: string) => invoke<TweaksState>("get_tweaks", { serial }),
  writeSetting: (
    serial: string,
    namespace: SettingNamespace,
    key: string,
    value: string,
  ) => invoke<WriteResult>("write_setting", { serial, namespace, key, value }),
  setDisplayScaling: (serial: string, preset: DisplayScalePreset) =>
    invoke<DisplayScaleResult>("set_display_scaling", { serial, preset }),
  getDisplayScaling: (serial: string) =>
    invoke<CurrentDisplayScaling>("get_display_scaling", { serial }),
  getPrivateDns: (serial: string) =>
    invoke<PrivateDnsState>("get_private_dns", { serial }),
  setPrivateDns: (serial: string, mode: string, hostname: string | null = null) =>
    invoke<PrivateDnsResult>("set_private_dns", { serial, mode, hostname }),
  setPerformanceTuning: (serial: string, action: PerformanceTuningAction) =>
    invoke<PerformanceTuningResult>("set_performance_tuning", { serial, action }),

  /// The bug-report bundle. Returns text; nothing is sent anywhere.
  collectDiagnostics: (serial: string | null = null) =>
    invoke<string>("collect_diagnostics", { serial }),
  getDebugLogging: () => invoke<boolean>("get_debug_logging"),
  setDebugLogging: (enabled: boolean) =>
    invoke<boolean>("set_debug_logging", { enabled }),
  logDirPath: () => invoke<string>("log_dir_path"),
  openLogDir: () => invoke<void>("open_log_dir"),
  /// A UI breadcrumb for the local session recording; a no-op unless debug
  /// logging is on.
  logUiEvent: (event: string, label: string, path: string | null = null) =>
    invoke<void>("log_ui_event", { event, label, path }),

  prepareOptimize: (serial: string, deviceType: DeviceType, mode: OptimizeMode) =>
    invoke<OptimizePlan>("prepare_optimize", { serial, deviceType, mode }),
  applyPerformanceSettings: (serial: string, profile: PerformanceProfile) =>
    invoke<PerformanceResult>("apply_performance_settings", { serial, profile }),
};
