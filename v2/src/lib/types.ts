// TypeScript counterparts of the Rust types in crates/core/src/engine/types.rs
// and src-tauri/src/commands/*.rs. Keep in sync.

import type { SupportInfo } from "../../shared/support";
import type { TemperatureReading } from "../../shared/health";
import type { LocalNetworkStatus } from "./adb-errors";
import type { PerformanceTuningState } from "../../shared/tuning";

export type ConnectionType = "network" | "usb";
export type DeviceStatus = "device" | "unauthorized" | "offline";
export type DeviceType = "shield" | "google_tv" | "unknown";
/// What the device said about being a TV. Distinct from DeviceType, whose
/// "unknown" only means "no catalog match" — see engine/detection.rs.
export type TvEvidence = "tv" | "not_tv" | "unknown";
export type ActionMethod = "disable" | "uninstall";
export type RiskTier = "safe" | "medium" | "high" | "advanced";
export type AppCategory = "bloat" | "streaming" | "utilities" | "tv_features" | "other";

export interface DeviceProperties {
  friendly_name: string | null;
  brand: string;
  model: string;
  device_codename: string;
  manufacturer: string;
  android_release: string;
  sdk_level: string;
  build_id: string;
  board_platform: string;
  characteristics?: string;
  serial_number?: string;
  /// `pm has-feature android.software.leanback`. null when the device gave no
  /// readable answer — which is not the same as "no".
  leanback?: boolean | null;
  /// `getprop ro.product.name`. Empty when unreadable.
  product?: string;
  /// `getprop ro.build.version.name` (e.g. `"Fire OS 8.1.8.5 (RS8185.3891N)"`).
  build_version_name?: string;
}

export interface Device {
  id: number;
  serial: string;
  name: string;
  model: string;
  device_type: DeviceType;
  tv_evidence: TvEvidence;
  status: DeviceStatus;
  connection: ConnectionType;
  properties: DeviceProperties | null;
  /// How well the app is known to work on this TV. Informational only; read
  /// it through `parseSupport`, which treats a missing value as unknown.
  support?: SupportInfo;
}

/// `device_mac_address`: the MAC of the interface a device is reached on,
/// with the hardware id read in the same call. Either is null when unknown.
export interface DeviceMacAddress {
  hardware_id: string | null;
  mac: string | null;
}

/// `wake_device`: how many Wake-on-LAN packets went out. Zero for an
/// unusable MAC or a failed send; never a sign the TV woke.
export interface WakeResult {
  sent: number;
}

export interface AppEntry {
  package: string;
  name: string;
  method: ActionMethod;
  risk: RiskTier;
  category?: AppCategory;
  optimize_description: string;
  restore_description: string;
  default_optimize: boolean;
  default_restore: boolean;
  /// Whether this package has a real Google Play listing at this exact id
  /// (audited). Controls whether the "Play Store" button shows.
  play_store: boolean;
  /// Discontinued service — safe to uninstall despite no Play Store listing.
  defunct?: boolean;
  /// Suggest Uninstall over the default Disable; the person chooses.
  uninstall_recommended?: boolean;
  /// "Remove if unused" tier — surfaced as a candidate with a usage signal.
  review?: boolean;
  /// When a person last reviewed this classification, `YYYY-MM-DD`.
  reviewed_at?: string;
  /// Short evidence notes or URLs behind the classification.
  sources?: string[];
  /// Device families the entry applies to; absent means the list decides.
  device_scope?: string[];
  /// Set only on a row built from the chosen CleanYourTV list, never on a
  /// catalog entry: which list and line suggested it.
  listed_by?: import("../../shared/cleanyourtv-lists").ListedBy;
}

/// When an app was last opened (from dumpsys usagestats).
export interface AppUsage {
  /// "YYYY-MM-DD HH:MM:SS" of last use, or null if never opened.
  last_used: string | null;
  launch_count: number;
}

/// Installed storage for one package, in bytes. Disk, never memory. A field
/// the device did not report is null, which renders as unavailable — never 0.
/// `data_bytes` includes the cache, so the two are never added together.
export interface AppStorage {
  app_bytes: number | null;
  data_bytes: number | null;
  cache_bytes: number | null;
}

export interface FireOsLauncherConfig {
  accessibility_service: string;
  apk_signer_sha256: string[];
  release_url: string;
}

export interface LauncherEntry {
  name: string;
  package: string;
  /// The launcher's official source page, available even when installed.
  /// Null for stock launchers and HOME handlers outside the catalog.
  source_url: string | null;
  /// Further official pages for the same launcher (Projectivy's GitHub
  /// releases beside its Play listing). Absent when there are none.
  other_sources?: string[];
  /// Setup helpers (Setup Wraith) a takeover turns off together with this
  /// stock launcher. Present only on a stock entry that has one.
  disable_with?: string[];
  /// Fire OS sideload + accessibility-service configuration, when this
  /// launcher supports switching on Fire TV without disabling Amazon's stock
  /// launcher.
  fire_os?: FireOsLauncherConfig | null;
}

export type FireOsEvidence = "fire_os" | "not_fire_os" | "unknown";

export interface FireOsLauncherStatus {
  fire_os: FireOsEvidence;
  active_launcher: string | null;
  registered_launchers: string[];
  restore_pending_launchers: string[];
  accessibility_enabled: boolean | null;
  enabled_services: string[];
  settings_readable: boolean;
  services_readable: boolean;
  enabled_readable: boolean;
}

export type {
  FireOsAppCopyState,
  FireOsSetting,
  FireOsUninstallableApp,
  FireOsUninstallableReport,
} from "../../shared/fire-os";

export interface FireOsLauncherActionResult {
  ok: boolean;
  message: string;
  active_launcher: string | null;
  accessibility_enabled: boolean | null;
  enabled_services: string[];
  diagnostics: string[];
}

export interface LauncherStatus {
  entry: LauncherEntry;
  installed: boolean;
  enabled: boolean;
  /// Preinstalled launcher — shown so users can switch back to stock.
  stock: boolean;
  /// HOME-capable app outside both catalogs (e.g. Setup Wraith, a sideloaded
  /// HOME app).
  other: boolean;
  /// Google TV's Setup Wraith: declares HOME but is the setup wizard. Never
  /// offered as the default.
  setup_helper: boolean;
}

export interface CurrentLauncher {
  package: string | null;
  activity: string | null;
  /// Set when Android's resolver named another app than the HOME role holder.
  note?: string | null;
}

export interface ConnectResult {
  ok: boolean;
  message: string;
  /// connect_device: the address dialled, after typos like a trailing dot
  /// were tidied. The TV's row is listed under this, not the typed address.
  target?: string | null;
}

export interface RepromptResult {
  ok: boolean;
  /// What adb holds afterwards: "unauthorized" (the TV is asking again),
  /// "device" (approved meanwhile) or "none".
  status: "device" | "unauthorized" | "offline" | "none";
  message: string;
}

/// Built-in engine: what Request approval started. "waiting" means the TV was
/// asked and may be showing its prompt; "device" means it already allowed
/// this computer; "not_allowed" means it ended the request without allowing.
export interface ApprovalResult {
  ok: boolean;
  status: "waiting" | "device" | "not_allowed" | "canceled";
  message: string;
}

export interface ForgetResult {
  ok: boolean;
  /// Every adb transport key dropped for this device, the requested one first.
  disconnected: string[];
  /// Still advertising Wireless debugging, so adb will re-attach it by itself.
  still_advertised: boolean;
  message: string;
}

export interface PairResult {
  ok: boolean;
  message: string;
  /// mDNS instance of the paired device's pairing service; null when adb
  /// never saw it, and then nothing advertised can be tied to this device.
  instance: string | null;
}

export interface PairedConnectResult {
  ok: boolean;
  /// It answered but its ro.serialno isn't the paired device's; it was
  /// disconnected again.
  not_the_paired_device: boolean;
  message: string;
}

/// One read of `adb mdns services` for a just-paired device's connect port.
export type PairedConnectProbe =
  | { state: "waiting" }
  | { state: "unidentified" }
  | { state: "attached"; serial: string }
  | { state: "endpoint"; address: string }
  | { state: "ambiguous"; addresses: string[] }
  | { state: "not_the_paired_device"; message: string };

export interface DisplayMode {
  resolution: string | null;
  refresh_hz: number | null;
  hdr_types: string[];
}

export type {
  SurroundMode, VerdictLevel, VideoFormat, DisplayModeEntry,
  AudioPassthrough, Verdict, MediaCapabilities,
} from "../../shared/media";

/// CPU + network rates over one device-side sampling window.
export interface ResourceSample {
  cpu_percent: number | null;
  interfaces: { name: string; rx_bytes_per_s: number | null; tx_bytes_per_s: number | null }[];
  interval_ms: number | null;
}

export type { DeviceLogOptions, DeviceLogResult } from "../../shared/device-logs";

export type { ShellRunResult } from "../../shared/shell";

export interface MemoryEntry {
  /// The full process name the device reported (`com.foo:remote`,
  /// `/system/bin/surfaceflinger`, `foo@2.1-service`).
  process: string;
  pid: number | null;
  /// The package this process name would belong to, or null when it has no
  /// package shape. Unverified until matched against the installed list.
  package: string | null;
  mb: number;
}

export interface RamInfo {
  total_mb: number | null;
  used_mb: number | null;
  free_mb: number | null;
  swap_mb: number | null;
}

export interface StorageInfo {
  total: string | null;
  used: string | null;
  available: string | null;
  used_percent: number | null;
}

export interface HealthReport {
  display: DisplayMode;
  ram: RamInfo;
  storage: StorageInfo;
  temperature_c: number | null;
  /// Sensor and limits for the same reading as `temperature_c`, when reported.
  temperature_reading?: TemperatureReading | null;
  /// Android's device-wide thermal status (0-6), when reported.
  thermal_status?: number | null;
  audio_device: string | null;
  top_memory: MemoryEntry[];
}

export interface DeviceReport {
  serial: string;
  name: string;
  report: HealthReport | null;
  error: string | null;
}

/// What the macOS Local Network probe saw. "blocked" is claimed only on
/// evidence; "not_applicable" off macOS. See `local_network.rs`.
export interface LocalNetworkAccess {
  status: LocalNetworkStatus;
}

export interface RestartResult {
  ok: boolean;
  server_ready: boolean;
  message: string;
}

/// "Stop ADB when quitting" as the quit path will read it. `generation` goes
/// up with every applied change; a change sent from an older one may be
/// refused, and the reply is always the setting as it now stands.
export interface StopAdbOnQuit {
  enabled: boolean;
  generation: number;
}

export interface SnapshotFile {
  path: string;
  filename: string;
  saved_at: string;
  label: string | null;
  device_name: string;
  device_serial: string;
  /// Verified hardware identity (`ro.serialno`) recorded when saved, or null.
  hardware_id?: string | null;
  device_type: DeviceType;
  disabled_count: number;
  settings_count: number;
  launcher: string | null;
}

/// How a snapshot save the Optimize tab asked for ended. `busy` and `failed`
/// carry a message saying why nothing was saved; `cancelled` has nothing to say.
export interface SnapshotSaveOutcome {
  kind: "saved" | "failed" | "cancelled" | "busy";
  message: string;
}

export interface ActionResult {
  ok: boolean;
  message: string;
  /// Not ok, yet part of the change landed (stock off, its setup helper on).
  partial?: boolean;
}

export interface OtherPackage {
  package: string;
  system: boolean;
  enabled: boolean;
  /// Friendly name for recognized sideloads (Artemis, Overseerr, …); null otherwise.
  name?: string | null;
  /// One line on what the app is, from known-names.json. Display only: the
  /// verdict for these packages stays Unknown.
  description?: string | null;
}

/// `set_home_any` — the Advanced picker. It never disables anything.
export interface SetHomeAnyResult {
  ok: boolean;
  current_launcher: string | null;
  /// null when the device can't answer (query-activities is Android 9+).
  declares_home: boolean | null;
  /// Stock still holds Home; only the separate "Disable stock launcher" step hands it over.
  stock_holds_home: boolean;
  message: string;
  diagnostics: string[];
}

export interface SetLauncherResult {
  ok: boolean;
  strategy: string | null;
  current_launcher: string | null;
  last_error: string | null;
  /// Polite strategies failed, but disabling the active stock launcher would
  /// work — the UI confirms with the user and retries with allowStockDisable.
  stock_takeover_available: boolean;
  /// Every command the attempt issued and what the device replied, in order.
  /// Offered as copyable detail on failure — launcher behavior varies enough
  /// between builds that a report is only actionable with the per-stage record.
  diagnostics: string[];
}

export interface InstallApkResult {
  ok: boolean;
  path: string;
  message: string;
  hint: string | null;
}

export interface DiscoveredApk {
  path: string;
  name: string;
  size_bytes: number;
  package: string | null;
}

/// What an APK claims about itself, read before anything is installed.
/// `abi_compatible: null` means we could not establish it — never render that
/// as a mismatch.
export interface ApkInspection {
  path: string;
  name: string;
  size_bytes: number;
  package: string | null;
  abis: string[];
  device_abis: string[];
  abi_compatible: boolean | null;
  /** null when the TV could not be asked — never read that as "no". */
  already_installed: boolean | null;
}

export interface BackupApkResult {
  ok: boolean;
  files: string[];
  /// More than one APK — a split APK that must be installed together.
  split: boolean;
  message: string;
}

export interface CloneAppResult {
  ok: boolean;
  message: string;
  hint: string | null;
}

export type NativeServiceKind = "legacy_adb" | "tls_pairing" | "tls_connect";

export interface NativeAdvertisement {
  service_kind: NativeServiceKind;
  instance: string;
  address: string;
  port: number;
  interface_name: string | null;
  interface_index: number | null;
  scope_id: number | null;
  connect_address: string | null;
  observed_age_ms: number;
  cached: boolean;
  warning: string | null;
}

export interface NativeDiscoveryReport {
  advertisements: NativeAdvertisement[];
  warnings: string[];
  observation_max_age_ms: number;
}

/// A local IPv4 /24 Scan LAN can sweep (`list_scan_networks`).
export interface ScanNetwork {
  interface: string;
  /// First three octets, e.g. "192.168.15".
  subnet: string;
  gateway: boolean;
  /// "All networks" sweeps it; otherwise only when chosen.
  automatic: boolean;
}

export interface ScanNetworks {
  networks: ScanNetwork[];
  /// ATV_OPTIMIZER_SUBNET chose the network for this launch.
  overridden: boolean;
  /// Why "All networks" sweeps nothing.
  skipped: "not_local_lan" | "not_detected" | null;
}

export interface ScanResult {
  pending?: string[];
  details?: string[];
  subnet: string | null;
  found: string[];
  connected: string[];
  unauthorized: string[];
  failed: string[];
  /// Pairing `host:port` for devices advertising only an Android 11+ pairing
  /// service. They need the 6-digit code from the TV before they can connect.
  needs_pairing: string[];
  message: string;
  native_discovery?: NativeDiscoveryReport;
}

export interface FindResult {
  hits: string[];
  /// Directories whose search could not be run because the ADB call failed —
  /// distinct from a directory that simply holds no matches.
  unsearched: string[];
}

export interface ScreenshotResult {
  path: string;
  base64: string;
}

/// One frame of the Remote tab's screen view (PNG, base64). Never saved.
export interface ScreenFrame {
  base64: string;
}

/// An app the Remote's Open app picker can launch (core `engine::launch`).
export interface LaunchableApp {
  package: string;
  /// From the catalog or known-names list; null when neither knows the app.
  name: string | null;
  /// Has a TV (Leanback) launch activity.
  tv: boolean;
}

export interface SendTextResult {
  ok: boolean;
  message: string;
  /// "channel" = scrcpy control socket (instant), "shell" = legacy `input`
  /// fallback (~700 ms/press), "none" = nothing was sent.
  transport: "channel" | "shell" | "none";
}

export interface FileEntry {
  name: string;
  is_dir: boolean;
  is_symlink: boolean;
  size_bytes: number;
  modified: string;
}

export interface FileTransferResult {
  ok: boolean;
  message: string;
  local_path: string | null;
}

export interface ScanConnectionProgress {
  pending: string[];
  failed: { address: string; message: string }[];
  /// Request approval is waiting for the person to choose Allow on these TVs.
  awaiting_authorization?: string[];
  /// TVs that answered but haven't allowed this computer. Nothing was shown on them.
  not_allowed?: string[];
  /// Request approval is still open for these, asked or not. Each leaves only
  /// once its outcome is recorded (listed, refused or failed).
  requesting?: string[];
  ready?: string[];
}

export type AdbEngine = "builtin" | "platform_tools";

/// The ADB engine setting. `active` differs from `selected` only after the
/// built-in engine could not start, which `fallback_reason` explains. Both
/// are null only when ATV_OPTIMIZER_TRANSPORT holds an invalid value.
export interface AdbEngineStatus {
  selected: AdbEngine | null;
  source: "env" | "saved" | "default";
  active: AdbEngine | null;
  fallback_reason: string | null;
  builtin_available: boolean;
}

export interface AdbStatus {
  failure?: "missing_binary" | "probe_failed" | null;
  connections?: ScanConnectionProgress;
  backend?: "direct" | "subprocess";
  available: boolean;
  path: string | null;
  last_probe: string | null;
}

export type UpdateChannel = "self" | "flatpak" | "package";

export interface UpdateInfo {
  current: string;
  latest: string | null;
  update_available: boolean;
  url: string;
  /// The running version's notes from the GitHub API, null when that call
  /// fails. The UI does not read it: the after-update pop-up shows the notes
  /// bundled from CHANGELOG.md.
  current_notes: string | null;
}

export interface InstallResult {
  ok: boolean;
  path: string | null;
  message: string;
}

export interface CompanionReadiness {
  package_id: string;
  installed: boolean;
  enabled: boolean;
  version_name: string | null;
  version_code: number | null;
  fire_os: FireOsEvidence;
  self_adb_supported: boolean;
  can_launch: boolean;
  summary: string;
}

export interface CompanionLaunchResult {
  ok: boolean;
  message: string;
}

export interface CompanionInstallResult {
  ok: boolean;
  installed: boolean;
  launched: boolean;
  package_id: string;
  sha256: string | null;
  message: string;
  hint: string | null;
  launch_message: string | null;
}

export interface PrivateDnsState {
  mode: string | null;
  hostname: string | null;
}

export interface PrivateDnsResult {
  ok: boolean;
  message: string;
  reverted: boolean;
}

export interface SnapshotApplyPlan {
  packages_to_disable: string[];
  /// Legacy compatibility field; current plans leave this empty.
  packages_absent_in_snapshot?: string[];
  /// Recorded absent apps left unchanged: saved-TV hardware identity is unverified.
  packages_absent_skipped?: string[];
  packages_already_disabled: string[];
  packages_not_installed: string[];
  launcher_to_set: string | null;
  settings_to_write: Record<string, string>;
  settings_to_delete: string[];
  settings_already_set: string[];
  /// Settings the file names that snapshots never restore; skipped, never written.
  settings_refused?: string[];
  /// Device values for every setting the snapshot mentions; a missing key is unset.
  current_values: Record<string, string>;
  /// Home app when the plan was computed; null means the device couldn't say.
  current_launcher: string | null;
  /// The snapshot's launcher when it isn't installed here, so it's skipped.
  launcher_not_installed: string | null;
  /// The snapshot's launcher when it is installed but disabled here. A restore
  /// never re-enables anything, so it's skipped.
  launcher_disabled: string | null;
  launcher_skipped_fire_os?: string | null;
  /// Listed as disabled in the snapshot but kept on so the TV keeps a Home
  /// screen; `reason` is display-ready ("only Home app").
  packages_kept: KeptPackage[];
  /// Listed as disabled in the snapshot but refused by the safety rules (the
  /// protected list, or the keyboard or WebView the TV reports in use);
  /// `reason` is the package's own. Older cores omit it.
  packages_protected?: KeptPackage[];
  cross_device_warning: string | null;
}

export interface KeptPackage {
  package: string;
  reason: string;
}

export type DriftItemKind = "app" | "setting" | "launcher";

export interface DriftItem {
  kind: DriftItemKind;
  key: string;
  label: string;
  change: string;
  expected: string;
  actual: string;
}

export interface SnapshotDriftReport {
  snapshot_name: string;
  device_name: string;
  android_version: string;
  update_context?: string | null;
  items: DriftItem[];
}

export interface SnapshotRestoreSelection {
  packages_to_disable: string[];
  apply_launcher: boolean;
  settings_to_write: string[];
  settings_to_delete: string[];
}

export interface ApplyResult {
  /// Recorded absent apps left unchanged by the applied plan.
  packages_absent_skipped?: string[];
  packages_disabled: string[];
  packages_failed: string[];
  launcher_set: boolean;
  launcher_message: string | null;
  settings_written: string[];
  settings_deleted: string[];
  settings_failed: string[];
  summary: string;
}

export type { Safety } from "../../shared/safety";
export type { SupportInfo, SupportTier } from "../../shared/support";
export type { TemperatureReading } from "../../shared/health";
export type { TelemetrySettings } from "../../shared/telemetry";

export interface RecoveryFailure {
  package: string;
  error: string;
}

export interface RecoveryResult {
  restored: string[];
  failed: RecoveryFailure[];
  message: string;
}

export type RebootMode = "normal" | "recovery" | "bootloader";

export interface RebootResult {
  ok: boolean;
  message: string;
}

export type {
  CachedProcessCap,
  TuningToggleState,
  WakeupBackend,
  PerformanceTuningAction,
  PerformanceTuningState,
  PerformanceTuningResult,
} from "../../shared/tuning";

export interface TweaksState {
  hdmi_control_enabled: string | null;
  hdmi_control_auto_wakeup_enabled: string | null;
  hdmi_control_auto_device_off_enabled: string | null;
  hdmi_system_audio_control_enabled: string | null;
  match_content_frame_rate: string | null;
  long_press_timeout: string | null;
  window_animation_scale: string | null;
  transition_animation_scale: string | null;
  animator_duration_scale: string | null;
  /// global.background_process_limit. Android ignores it (#99); read only so
  /// a leftover value can be removed.
  background_process_limit: string | null;
  /// The cached background process limit Android is applying
  /// (CUR_MAX_CACHED_PROCESSES), or null when the device did not report it.
  cached_process_limit: number | null;
  /// Encoded audio passthrough: "0" Auto, "1" Never, "2" Always, "3" Manual.
  encoded_surround_output: string | null;
  /// Comma-separated AudioFormat encodings; applies only in Manual mode.
  encoded_surround_output_enabled_formats: string | null;
  /// secure.screensaver_components — the active Daydream's ComponentName, or
  /// null when no screensaver is configured.
  screensaver_components: string | null;
  /// secure.screensaver_enabled — whether Daydream runs at all. A cleared
  /// component with this still on can fall back to a framework/vendor
  /// default, so "None" has to turn this off too.
  screensaver_enabled: string | null;
  performance?: PerformanceTuningState;
}

export type SettingNamespace = "global" | "secure" | "system";

export interface WriteResult {
  ok: boolean;
  message: string;
}

export type DisplayScalePreset = "uhd_4k" | "fhd_1080p" | "hd_720p" | "reset";

export interface DisplayScaleResult {
  ok: boolean;
  message: string;
}

export interface CurrentDisplayScaling {
  size: string;
  density: string;
}

export type OptimizeMode = "optimize" | "restore";

export type SkipReason = "not_installed" | "already_disabled" | "already_enabled" | "user_choice";

export type OptimizeAction =
  | { kind: "disable" }
  | { kind: "uninstall" }
  | { kind: "enable" }
  | { kind: "skip"; reason: SkipReason };

/// How an app got onto this TV, for user 0. Mirrors the engine's
/// `InstallSource`; `unknown` claims nothing.
export type InstallSource = "user" | "preinstalled" | "unknown";

export interface OptimizePlanItem {
  entry: AppEntry;
  action: OptimizeAction;
  memory_mb?: number | null;
  /// Absent from plans built before install sources were read.
  install_source?: InstallSource;
}

export interface OptimizePlan {
  mode: OptimizeMode;
  items: OptimizePlanItem[];
}

export type PerformanceProfile = "optimized" | "default";

export interface PerformanceResult {
  ok: boolean;
  message: string;
}

export function deviceTypeLabel(t: DeviceType): string {
  switch (t) {
    case "shield":
      return "Nvidia Shield";
    case "google_tv":
      return "Google TV";
    case "unknown":
      return "Unknown";
  }
}

/// A USB drive or SD card mounted as portable storage (crates/core commands::files::StorageVolume).
export interface StorageVolume {
  /// `/storage/<uuid>`.
  path: string;
  uuid: string;
  read_only: boolean;
  /// The filesystem from the TV's /proc/mounts (`vfat` is FAT32), or null when unknown.
  fs_type: string | null;
}

export type {
  AppCrashSummary,
  ConnectionKind,
  CrashDigest,
  DisabledSystemUpdate,
  DnsProbe,
  NetworkCheckReport,
  NetworkCulprit,
  NetworkVerdict,
  PingStats,
  ReclaimPackageOutcome,
  ReclaimUpdatesResult,
  TrimCachesResult,
  TrimMemoryResult,
  VerdictSeverity,
  WifiInfo,
} from "../../shared/diagnostics";

export type BackgroundRestrictionMode = "keep_asleep" | "strict" | "reset";

export type AppOpMode =
  | "allow"
  | "ignore"
  | "deny"
  | "default"
  | "foreground"
  | "unsupported"
  | "unknown";

export type BackgroundRestrictionLevel =
  | "default"
  | "keep_asleep"
  | "strict"
  | "custom"
  | "unsupported"
  | "unknown";

export interface BackgroundOpStatus {
  op: string;
  mode: AppOpMode;
}

export interface BackgroundRestrictionState {
  package: string;
  supported: boolean;
  level: BackgroundRestrictionLevel;
  ops: BackgroundOpStatus[];
  note: string | null;
}

export interface BackgroundRestrictionResult {
  ok: boolean;
  partial?: boolean;
  message: string;
  state: BackgroundRestrictionState | null;
  unsupported_ops: string[];
}

export interface RecentBackgroundApp {
  package: string;
  process_count: number;
  background_percent: number | null;
  cached_percent: number | null;
  summary: string;
}
