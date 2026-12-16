// Pure Fire OS helpers shared by desktop and mobile.
//
// Keeps Fire OS version formatting, allowlisted Settings shortcut metadata,
// and Fire OS safety copy in one place so desktop and Android never drift.

export type FireOsSetting =
  | "my_fire_tv"
  | "developer_options"
  | "applications"
  | "display_and_sounds"
  | "controllers_and_bluetooth"
  | "network"
  | "privacy"
  | "accessibility"
  | "data_monitoring";

export interface FireOsSettingShortcut {
  id: FireOsSetting;
  label: string;
  hint: string;
}

/// Allowlisted Fire TV Settings screens opened via `open_fire_os_setting`.
/// Amazon routes several standard Android Settings intents to dummy handlers,
/// so these target Fire OS's real Settings activities directly.
export const FIRE_OS_SETTINGS: readonly FireOsSettingShortcut[] = [
  {
    id: "my_fire_tv",
    label: "My Fire TV",
    hint: "About, device info, restart, and reset",
  },
  {
    id: "developer_options",
    label: "Developer Options",
    hint: "ADB debugging and unknown-source install toggles",
  },
  {
    id: "applications",
    label: "Applications",
    hint: "Manage installed apps and clear data or cache",
  },
  {
    id: "privacy",
    label: "Privacy Settings",
    hint: "Device usage data, app usage, ad tracking, and featured autoplay (account-synced)",
  },
  {
    id: "display_and_sounds",
    label: "Display & Sounds",
    hint: "Resolution, HDR, audio, and HDMI-CEC",
  },
  {
    id: "controllers_and_bluetooth",
    label: "Controllers & Bluetooth",
    hint: "Fire TV remotes, gamepads, and Bluetooth audio",
  },
  {
    id: "network",
    label: "Network",
    hint: "Wi-Fi networks and connection status",
  },
  {
    id: "accessibility",
    label: "Accessibility",
    hint: "VoiceView, captions, and accessibility controls",
  },
  {
    id: "data_monitoring",
    label: "Data Monitoring",
    hint: "Video quality and data usage alerts",
  },
];

export type FireOsAppCopyState = "full" | "stub" | "missing" | "unknown";

export interface FireOsUninstallableApp {
  package: string;
  name: string | null;
  state: FireOsAppCopyState;
  size_kb: number | null;
}

export interface FireOsUninstallableReport {
  supported: boolean;
  apps: FireOsUninstallableApp[];
  note: string | null;
}

/// Documented hardware finding on Fire OS 8 sticks (AFTKM / AFTKRT):
/// lowering animation scales to 0.5x can break the Fire TV side menu.
export const FIRE_OS_ANIMATION_WARNING =
  "Skipped 0.5× animations on Fire OS: lowering animation scales can break the Fire TV side menu on Fire OS 8. Leave animations at 1×.";

/// Extract `"Fire OS X.Y..."` from `ro.build.version.name` when the TV
/// explicitly reported Fire OS; returns null otherwise (never inferred from
/// Android API level).
export function parseFireOsVersion(buildVersionName: string | null | undefined): string | null {
  const raw = buildVersionName?.trim();
  if (!raw) return null;
  const match = raw.match(/fire\s*os[\s:-]+(\d+(?:\.\d+)*)/i);
  if (!match) return null;
  const major = Number.parseInt(match[1].split(".")[0] ?? "0", 10);
  if (!Number.isFinite(major) || major <= 0) return null;
  return `Fire OS ${match[1]}`;
}

/// User-facing OS label for a device's harvested properties.
export function formatDeviceOsLabel(
  props: { android_release?: string | null; build_version_name?: string | null } | null | undefined,
): string {
  const fireOs = parseFireOsVersion(props?.build_version_name);
  const android = props?.android_release?.trim() || "";
  if (fireOs && android) return `${fireOs} (Android ${android})`;
  if (fireOs) return fireOs;
  if (android) return `Android ${android}`;
  return "";
}

/// Positive Fire OS signal from harvested device properties alone (`AFT*`
/// model prefix or an explicit `Fire OS` `ro.build.version.name`).
/// Fire TV Edition sets with non-AFT model strings are also identified via
/// `fireOsLauncherStatus.fire_os === "fire_os"`.
export function isFireOsProps(
  props: { model?: string | null; build_version_name?: string | null } | null | undefined,
): boolean {
  if (!props) return false;
  const model = props.model?.trim() ?? "";
  if (/^aft/i.test(model)) return true;
  return parseFireOsVersion(props.build_version_name) !== null;
}

/// Format KiB from `du -sk` into a readable MB/GB label for the Fire OS
/// uninstallable system-apps list.
export function formatFireOsSizeKb(kb: number | null | undefined): string {
  if (kb == null || !Number.isFinite(kb) || kb < 0) return "Size unknown";
  if (kb === 0) return "0 MB";
  const mb = kb / 1024;
  if (mb < 1) return "< 1 MB";
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)} GB`;
  return `${Math.round(mb)} MB`;
}
