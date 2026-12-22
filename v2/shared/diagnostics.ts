// Shared diagnostics, crash/ANR digest, RAM trim, and disabled-update reclaim
// types and formatting helpers for desktop and mobile frontends.
// Keeps strictly to ES2020 / Chromium 88 APIs for Android WebView compatibility.

export type ConnectionKind = "ethernet" | "wifi" | "vpn" | "other" | "unknown";

export interface WifiInfo {
  rssi_dbm: number;
  link_speed_mbps: number | null;
  frequency_mhz: number | null;
  band: string | null;
}

export interface PingStats {
  target: string | null;
  transmitted: number;
  received: number;
  loss_percent: number;
  min_ms: number | null;
  avg_ms: number | null;
  max_ms: number | null;
  mdev_ms: number | null;
}

export interface DnsProbe {
  host: string;
  resolved: boolean;
  resolved_ip: string | null;
  error: string | null;
}

export type VerdictSeverity = "ok" | "warn" | "problem" | "unknown";

export type NetworkCulprit =
  | "no_route"
  | "private_dns"
  | "dns_failure"
  | "weak_wifi"
  | "local_network"
  | "internet_path"
  | "healthy"
  | "inconclusive";

export interface NetworkVerdict {
  culprit: NetworkCulprit;
  severity: VerdictSeverity;
  headline: string;
  detail: string;
}

export interface NetworkCheckReport {
  connection: ConnectionKind;
  interface: string | null;
  gateway_ip: string | null;
  wifi: WifiInfo | null;
  gateway_ping: PingStats | null;
  internet_ping: PingStats | null;
  dns: DnsProbe;
  private_dns_mode: string | null;
  private_dns_specifier: string | null;
  verdict: NetworkVerdict;
}

export interface AppCrashSummary {
  package: string;
  system: boolean;
  protected: boolean;
  can_clear_data: boolean;
  crashes: number;
  anrs: number;
  total: number;
  last_seen: string | null;
}

export interface CrashDigest {
  uptime_seconds: number | null;
  uptime_days: number | null;
  uptime_long: boolean;
  oldest_dropbox_date: string | null;
  dropbox_available: boolean;
  total_crashes: number;
  total_anrs: number;
  apps: AppCrashSummary[];
}

export interface TrimCachesResult {
  ok: boolean;
  message: string;
  fstrim_ok: boolean;
  before_available_mb: number | null;
  after_available_mb: number | null;
  freed_mb: number | null;
}

export interface TrimMemoryResult {
  ok: boolean;
  trimmed_count: number;
  trimmed_processes: string[];
  before_available_mb: number | null;
  after_available_mb: number | null;
  delta_mb: number | null;
  message: string;
}

export interface DisabledSystemUpdate {
  package: string;
  name: string | null;
  apk_path: string;
  app_bytes: number | null;
}

export interface ReclaimPackageOutcome {
  package: string;
  ok: boolean;
  data_app_removed: boolean;
  remained_disabled: boolean;
  message: string;
}

export interface ReclaimUpdatesResult {
  ok: boolean;
  reclaimed_count: number;
  failed_count: number;
  before_available_mb: number | null;
  after_available_mb: number | null;
  reclaimed_mb: number | null;
  packages: ReclaimPackageOutcome[];
  message: string;
}

export function formatUptime(seconds: number | null | undefined): string {
  if (typeof seconds !== "number" || !Number.isFinite(seconds) || seconds < 0) {
    return "Unknown";
  }
  const days = Math.floor(seconds / 86_400);
  if (days >= 2) return `${days} days`;
  if (days === 1) return "1 day";
  const hours = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  if (hours > 0) return `${hours}h ${mins}m`;
  return `${mins}m`;
}

export function connectionLabel(kind: ConnectionKind, iface?: string | null): string {
  let label = "Unknown";
  if (kind === "ethernet") label = "Ethernet";
  else if (kind === "wifi") label = "Wi-Fi";
  else if (kind === "vpn") label = "VPN";
  else if (kind === "other") label = "Other";
  return iface ? `${label} (${iface})` : label;
}

export function formatPingSummary(ping: PingStats | null | undefined): string {
  if (!ping) return "Not measured";
  const loss = `${Math.round(ping.loss_percent)}% lost`;
  if (typeof ping.avg_ms === "number" && Number.isFinite(ping.avg_ms)) {
    const avg = Math.round(ping.avg_ms * 10) / 10;
    return `${loss} · ${avg} ms average`;
  }
  return loss;
}

export function formatBytesMb(bytes: number | null | undefined): string {
  if (typeof bytes !== "number" || !Number.isFinite(bytes) || bytes < 0) {
    return "Size unknown";
  }
  const mb = Math.round((bytes / (1024 * 1024)) * 10) / 10;
  return `${mb} MB`;
}
