/// Frontend half of the anonymous reports. Both apps route every backend
/// call through one wrapper; that wrapper hands each finished call to
/// `observeCall`, which tells Rust what happened. Rust decides whether to
/// send anything (the user's setting, a configured endpoint), builds the
/// payload and redacts it, so nothing here can leak more than Rust allows.
///
/// Every report is fire-and-forget: it never awaits on the user's path and
/// swallows its own failures.

import { classifyError, errorText } from "./errors";

export type TelemetryAction =
  | "connect"
  | "scan"
  | "disable"
  | "enable"
  | "uninstall"
  | "optimize"
  | "snapshot_apply"
  | "launcher"
  | "settings_write"
  | "pairing"
  | "other";

/// Backend commands that are a tracked user action.
export const ACTION_COMMANDS: Readonly<Record<string, TelemetryAction>> = {
  connect_device: "connect",
  connect_paired: "connect",
  wireless_connect: "connect",
  scan_network: "scan",
  wireless_discover: "scan",
  disable_package: "disable",
  enable_package: "enable",
  reinstall_existing: "enable",
  uninstall_package: "uninstall",
  // An Optimize run reports its own "optimize" summary; this is one step.
  apply_performance_settings: "settings_write",
  apply_snapshot: "snapshot_apply",
  set_default_launcher: "launcher",
  disable_launcher: "launcher",
  set_home_any: "launcher",
  disable_stock_launcher: "launcher",
  disable_setup_helper: "launcher",
  enable_fire_os_launcher: "launcher",
  disable_fire_os_launcher: "launcher",
  write_setting: "settings_write",
  set_display_scaling: "settings_write",
  set_private_dns: "settings_write",
  set_app_background_restriction: "settings_write",
  set_performance_tuning: "settings_write",
  pair_device: "pairing",
  wireless_pair: "pairing",
};

/// Calls whose failure is routine (polling, probing, a status read while
/// disconnected) and says nothing about whether the app works. Their errors
/// still reach the UI; they just aren't reported.
const QUIET_COMMANDS = new Set([
  "adb_status",
  "check_for_update",
  "update_channel",
  "local_address_for",
  "probe_paired_connect",
  "resource_sample",
  "network_check",
  "crash_digest",
  "read_device_logs",
  "read_debug_log",
  "wireless_status",
  "wireless_cancel_connect",
  "remote_warm",
  "capture_screen_frame",
  "find_remote",
  // A status read behind a note that stays hidden when it fails.
  "volume_route",
  "send_key",
  "send_text",
  "log_ui_event",
  // Polled every 2 seconds while platform-tools waits for Allow; a failed
  // read is simply tried again.
  "transport_state",
  // Send logs fails on its own (offline, the daily limit) and says so; a
  // report about it would only repeat that.
  "upload_diagnostics",
  // Report a bug › Send to developer, on both apps: the same.
  "send_bug_report",
  "prepare_bug_report",
  "redact_bug_note",
  // Mobile Save a copy / Share: failures name the user's files and the folder or app they
  // picked, and are shown on screen; they are not reported.
  "export_file",
  // Mobile import (Upload to TV, Install APK): the same, for the files the user picked.
  "import_pick",
  "upload_conflicts",
  "upload_imported",
  "inspect_imported_apks",
  "install_imported_apks",
  "install_verified_launcher_apk",
  // Best-effort discovery / appops status reads that can fail cleanly on older builds.
  "boot_packages",
  "recent_background_packages",
  "app_background_state",
]);

/// Codes that are expected states, not failures worth reporting.
const QUIET_CODES = new Set(["locked", "app_quitting"]);

export type Send = (command: string, args: Record<string, unknown>) => Promise<unknown>;

function isTelemetryCommand(command: string): boolean {
  return command.startsWith("telemetry_") || command.endsWith("_telemetry_enabled") ||
    command === "dismiss_telemetry_notice";
}

function fire(send: Send, command: string, args: Record<string, unknown>): void {
  try {
    void send(command, args).catch(() => {});
  } catch {
    // A missing backend (tests, the browser demo) is not the user's problem.
  }
}

export interface Outcome {
  ok: boolean;
  code?: string;
  message?: string;
}

/// Launcher switches answer in `SetLauncherResult`, whose reason is
/// `last_error` rather than `message`.
const LAUNCHER_SWITCHES = new Set(["set_default_launcher", "disable_stock_launcher"]);

/// Calls that try to hand Home to an app. Their failure with no known shape
/// means Android didn't switch Home; other launcher-screen calls (disabling
/// a launcher or the setup helper) keep `unknown`.
const HOME_SWITCHES = new Set([...LAUNCHER_SWITCHES, "set_home_any", "enable_fire_os_launcher"]);

/// Did a command that resolved actually succeed? Several report failure in
/// their result (`{ ok: false, message }`) rather than by rejecting. `null`
/// means the call didn't finish an action: a launcher switch that stopped to
/// ask before disabling the stock launcher (`stock_takeover_available`) is a
/// question to the user, and the confirmed retry reports the outcome.
export function resolvedOutcome(command: string, value: unknown): Outcome | null {
  if (value && typeof value === "object") {
    const v = value as Record<string, unknown>;
    if (command === "apply_snapshot") {
      const failed =
        (Array.isArray(v.packages_failed) ? v.packages_failed.length : 0) +
        (Array.isArray(v.settings_failed) ? v.settings_failed.length : 0);
      // Counts only: the names are the user's apps and settings.
      return failed > 0
        ? { ok: false, code: "partial_failure", message: `${failed} item(s) failed to apply` }
        : { ok: true };
    }
    if (LAUNCHER_SWITCHES.has(command) && v.ok === false) {
      if (v.stock_takeover_available === true) return null;
      const message = typeof v.last_error === "string" && v.last_error ? v.last_error : undefined;
      const code = classifyError(message ?? "");
      // Every launcher failure carries a code, even one whose wording isn't
      // a known shape: Android simply didn't hand Home over.
      return { ok: false, code: code === "unknown" ? "launcher_not_switched" : code, message };
    }
    if (v.ok === false || v.success === false) {
      const message = typeof v.message === "string" ? v.message : undefined;
      const code = classifyError(message ?? "");
      return {
        ok: false,
        code: code === "unknown" && HOME_SWITCHES.has(command) ? "launcher_not_switched" : code,
        message,
      };
    }
  }
  return { ok: true };
}

function serialOf(args: Record<string, unknown> | undefined): string | undefined {
  const s = args?.serial;
  return typeof s === "string" && s ? s : undefined;
}

/// Report one finished backend call. `error` is set when it rejected.
export function observeCall(
  send: Send,
  command: string,
  args: Record<string, unknown> | undefined,
  value: unknown,
  error?: unknown,
): void {
  if (isTelemetryCommand(command)) return;
  const action = ACTION_COMMANDS[command];
  const serial = serialOf(args);
  if (action) {
    const outcome: Outcome | null =
      error !== undefined
        ? { ok: false, code: classifyError(error), message: errorText(error) }
        : resolvedOutcome(command, value);
    if (outcome === null) return;
    if (!outcome.ok && QUIET_CODES.has(outcome.code ?? "")) return;
    fire(send, "telemetry_action", {
      action,
      serial: serial ?? null,
      ok: outcome.ok,
      errorCode: outcome.ok ? null : (outcome.code ?? "unknown"),
      message: outcome.ok ? null : (outcome.message ?? null),
    });
    return;
  }
  if (error === undefined || QUIET_COMMANDS.has(command)) return;
  const code = classifyError(error);
  if (QUIET_CODES.has(code)) return;
  fire(send, "telemetry_error", {
    errorCode: code,
    message: `${command}: ${errorText(error)}`,
    action: "other",
    serial: serial ?? null,
  });
}

/// A summary for a multi-step flow (an Optimize run), on top of the
/// per-package results the wrapper already reported.
export function recordAction(
  send: Send,
  action: TelemetryAction,
  serial: string | null,
  outcome: Outcome,
): void {
  fire(send, "telemetry_action", {
    action,
    serial,
    ok: outcome.ok,
    errorCode: outcome.ok ? null : (outcome.code ?? "unknown"),
    message: outcome.ok ? null : (outcome.message ?? null),
  });
}

/// Forward uncaught errors and unhandled rejections. Returns a disposer.
/// Rust rate-limits these, so a render loop that throws can't flood anything.
export function installGlobalErrorReporting(send: Send, target: Window = window): () => void {
  const onError = (event: ErrorEvent) => {
    const where = event.filename ? ` (${event.filename.split("/").pop()}:${event.lineno})` : "";
    fire(send, "telemetry_error", {
      errorCode: "uncaught_error",
      message: `${errorText(event.error ?? event.message)}${where}`,
      action: "other",
      serial: null,
    });
  };
  const onRejection = (event: PromiseRejectionEvent) => {
    fire(send, "telemetry_error", {
      errorCode: "unhandled_rejection",
      message: errorText(event.reason),
      action: "other",
      serial: null,
    });
  };
  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);
  return () => {
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}

export interface TelemetrySettings {
  enabled: boolean;
  available: boolean;
  notice_seen: boolean;
  /// The random install id reports carry, so a user can quote it and the
  /// developer can find their reports. `null` while reports are off or the
  /// build has no endpoint. A test build shows the id its log uploads carry.
  support_id: string | null;
  /// The commit of a test build, whose automatic reports are always off.
  /// Absent in a release build.
  test_build?: string | null;
}

/// What `upload_diagnostics` and `send_bug_report` return: the user pressed
/// "Send logs" or "Send to developer".
export interface DiagnosticsUploadResult {
  support_id: string;
  bytes: number;
  /// The report number the server gave; absent from an older server.
  report_id?: number | null;
}

/// The short form shown to users: the first eight hex digits, grouped.
/// The admin lookup accepts this prefix as well as the full id.
export function formatSupportId(id: string | null | undefined): string {
  const hex = (id ?? "").replace(/[^0-9a-fA-F]/g, "").slice(0, 8).toUpperCase();
  return hex.length === 8 ? `${hex.slice(0, 4)}-${hex.slice(4)}` : "";
}

/// What the desktop app's reports contain. Shown once on first launch, and
/// once more whenever it changes (Rust's `NOTICE_VERSION`).
export const NOTICE_TEXT =
  "ATV Optimizer sends anonymous reports: your TV's make, model and Android version, " +
  "which actions worked or failed, and error messages with addresses, names and file paths removed. " +
  "When something fails, or a scan or connection finds nothing, a report also carries connection " +
  "counts and timings and a short excerpt of the app's connection log, redacted the same way. " +
  "Reports carry a random Support ID, not tied to your computer or TV, that you can quote when asking for help. " +
  "No serial numbers, IP addresses, TV names or app lists. You can turn this off anytime.";

/// The phone app's reports: no log excerpts and no Send logs, as declared
/// in its Play Data safety form.
export const MOBILE_NOTICE_TEXT =
  "ATV Optimizer sends anonymous reports: your TV's make, model and Android version, " +
  "which actions worked or failed, and error messages with addresses, names and file paths removed. " +
  "When discovery finds nothing, or a TV reports no details, a report also carries connection counts and timings. " +
  "Reports carry a random ID, not tied to your phone or TV. " +
  "No serial numbers, IP addresses, TV names, logs or app lists. You can turn this off anytime.";

export const TOGGLE_LABEL = "Share anonymous device and error reports";
