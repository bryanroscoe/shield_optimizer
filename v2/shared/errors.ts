/// One error vocabulary for both apps: a short code, a plain-language
/// sentence, and the raw text kept for Copy details.
///
/// The code is what a user sees next to the message and what the anonymous
/// error report carries (`error_code`), so a support conversation and the
/// report talk about the same thing. Commands keep returning
/// `Result<T, String>`; codes are derived here from the text, never parsed
/// out of a changed error type.

import { errorTierHint, type SupportInfo } from "./support";

export type ErrorCode =
  | "adb_missing"
  | "app_quitting"
  | "connection_lost"
  | "not_connected"
  | "device_unauthorized"
  | "device_offline"
  | "mdns_unavailable"
  | "wrong_pin"
  | "pairing_required"
  | "pairing_expired"
  | "connection_refused"
  | "timeout"
  | "unreachable"
  | "protected_package"
  | "permission_denied"
  | "launcher_not_switched"
  | "package_not_found"
  | "storage_full"
  | "pm_failure"
  | "unsupported"
  | "locked"
  | "partial_failure"
  | "upload_unavailable"
  | "upload_limited"
  | "upload_failed"
  | "unknown";

/// First match wins, so the specific shapes come before the broad ones.
const RULES: ReadonlyArray<readonly [RegExp, ErrorCode]> = [
  [/^LOCKED:/, "locked"],
  // Send logs: before the network shapes, since its reason can say "timed out".
  [/^Log upload isn't available/i, "upload_unavailable"],
  [/^Log upload limit reached/i, "upload_limited"],
  [/^Log upload failed/i, "upload_failed"],
  [/could not locate an adb binary|adb binary at .* is not a regular file/i, "adb_missing"],
  [/the app is quitting/i, "app_quitting"],
  // Before the network shapes: a bind failure can say "address in use".
  [/mdns\b.*(failed to bind|address already in use|address in use|EADDRINUSE)|mdns daemon unavailable/i, "mdns_unavailable"],
  // Before connection/offline rules: launcher failures that say "Not connected
  // to a device" or "device offline" inside the Home-moved explanation must
  // stay `launcher_not_switched` (#481).
  [/^Home moved away from\b/i, "launcher_not_switched"],
  // Explicit Remote v2 error prefixes must win before broad words like
  // "offline" inside the trailing description (e.g. "REMOTE2_UNREACHABLE: offline").
  [/\bREMOTE2_NOT_PAIRED\b/i, "pairing_required"],
  [/\bREMOTE2_(?:BAD_CODE|CODE_REJECTED)\b/i, "wrong_pin"],
  [/\bREMOTE2_TIMEOUT\b/i, "timeout"],
  [/\bREMOTE2_UNREACHABLE\b/i, "unreachable"],
  [/\bREMOTE2_UNSUPPORTED_TV\b/i, "unsupported"],
  // adb's own "error: closed": the server or TV dropped the call mid-way.
  [/Connection to the TV was lost|\berror: closed\b|closed the connection before/i, "connection_lost"],
  [/in state 'unauthorized'|\bunauthori[sz]ed\b|still authori[sz]ing/i, "device_unauthorized"],
  [/in state 'offline'|device offline|\boffline\b/i, "device_offline"],
  [/Not connected to a device|no devices\/emulators found|device .* not found/i, "not_connected"],
  [
    /wrong password|incorrect (pin|code|password)|bad (pin|code)|code (didn't|didn’t|did not) match/i,
    "wrong_pin",
  ],
  [/hasn['’]t paired with this app['’]s wireless debugging identity/i, "pairing_required"],
  [
    /pairing (was )?(cancel|aborted|expired)|unable to start pairing client|connection was dropped/i,
    "pairing_expired",
  ],
  [/connection refused/i, "connection_refused"],
  [/timed out|timeout|(couldn't confirm|didn't finish) .+ within \d+ seconds|scan took too long/i, "timeout"],
  [
    /no route to host|network is unreachable|host is (down|unreachable)|protocol fault|couldn't read status|could not connect|cannot connect|failed to connect|unable to connect|no such host|nodename nor servname|name or service not known/i,
    "unreachable",
  ],
  // Anchored phrases only: a device dump that happens to say "protected"
  // (dumpsys display does) is not a refusal.
  [
    /^Refusing to|last enabled home|keeps? a home screen|\bprotected (package|system path)\b|\(protected: /i,
    "protected_package",
  ],
  // The TV's firmware, not this app, refused (vendor pm builds say so).
  [/is a core application|This command is illegal/i, "permission_denied"],
  [/Permission Denial|SecurityException|permission denied|not allowed/i, "permission_denied"],
  [/Unknown package|not installed for|package .* not found|NameNotFoundException/i, "package_not_found"],
  [/No space left|INSUFFICIENT_STORAGE/i, "storage_full"],
  [/ADB operation unsupported/i, "unsupported"],
  [/Failure \[|^Failure\b|\bFailure:|Failure calling service/, "pm_failure"],
];

const PLAIN: Record<ErrorCode, string> = {
  adb_missing: "ADB isn't installed. Install it from the Devices screen, then try again.",
  app_quitting: "The app is closing, so it didn't start this.",
  connection_lost: "The connection to the TV dropped. Reconnect and try again.",
  not_connected: "The TV isn't connected. Connect it again and retry.",
  device_unauthorized:
    "The TV hasn't allowed this computer or phone yet. Accept the \"Allow debugging\" prompt on the TV.",
  device_offline: "The TV is listed but not responding. Check it's awake and on the same network.",
  mdns_unavailable:
    "Couldn't search the network for TVs because another app is using the search port. Enter the TV's IP address instead.",
  wrong_pin: "The pairing code didn't match. Open the pairing screen on the TV again for a fresh code.",
  pairing_required:
    "This TV hasn't paired with this app yet. Pair it with a pairing code on the TV's Wireless debugging screen, then connect.",
  pairing_expired: "The pairing screen on the TV closed or expired. Open it again and use the new code.",
  connection_refused:
    "The TV refused the connection. Check the IP and port, and that debugging is still on.",
  timeout: "The TV took too long to respond. Check it's awake and on the same network, then retry.",
  unreachable: "Couldn't reach the TV. Check its IP address and that both are on the same network.",
  protected_package: "The app refused this to keep the TV usable.",
  permission_denied: "The TV refused this change. Some system apps can't be changed over ADB.",
  launcher_not_switched: "Android didn't switch Home to that app. Press Home on the TV, then refresh.",
  package_not_found: "That app isn't on this TV.",
  storage_full: "The TV is out of storage space.",
  pm_failure: "The TV's package manager reported a failure.",
  unsupported: "This connection type can't do that.",
  locked: "This needs ATV Optimizer Pro.",
  partial_failure: "Some changes didn't apply.",
  upload_unavailable: "This build can't send logs. Use Copy details on the bug report instead.",
  upload_limited: "The log upload limit for today has been reached. Try again tomorrow, or copy the bug report instead.",
  upload_failed: "The logs couldn't be sent. Try again later. Local logs are still available.",
  unknown: "Something went wrong.",
};

export function errorText(raw: unknown): string {
  if (raw instanceof Error) return raw.message;
  if (typeof raw === "string") return raw;
  try {
    return JSON.stringify(raw) ?? String(raw);
  } catch {
    return String(raw);
  }
}

function firstMatch(text: string): ErrorCode | null {
  for (const [pattern, code] of RULES) {
    if (pattern.test(text)) return code;
  }
  return null;
}

/// The first line decides when it can: it is the error itself, and what
/// follows may be a device dump that mentions anything ("offline",
/// "timeout"). Otherwise the next few lines count (adb can print its daemon
/// start-up notes before the error), never the body of a long dump.
const LEAD_LINES = 5;

export function classifyError(raw: unknown): ErrorCode {
  const lines = errorText(raw).trimStart().split("\n");
  return firstMatch(lines[0] ?? "") ?? firstMatch(lines.slice(0, LEAD_LINES).join("\n")) ?? "unknown";
}

export interface PresentedError {
  code: ErrorCode;
  /// What happened, in plain language.
  message: string;
  /// The TV's support tier, when it could explain the failure.
  tierHint: string | null;
  /// The backend's own words, for Copy details.
  raw: string;
}

/// Text written for a log, not a person: OS error numbers, exit statuses,
/// exceptions, or a `module: detail` chain. Shown behind Details instead.
const DIAGNOSTIC_TEXT =
  /\(os error \d+\)|\berrno\b|\bexit (status|code):? -?\d+|Exception\b|panicked at|^[a-z][\w-]*(::[\w-]+)*: |\bJoinError\b/;

export function presentError(raw: unknown, support?: SupportInfo | null): PresentedError {
  const text = errorText(raw).trim();
  const code = classifyError(text);
  // Connection problems aren't about the model, so the tier says nothing.
  const deviceSide = ![
    "adb_missing",
    "app_quitting",
    "locked",
    "not_connected",
    "pairing_required",
    "upload_unavailable",
    "upload_limited",
    "upload_failed",
  ].includes(code);
  // The backend's own errors are mostly written for people ("not an IP
  // address…"). When none of the known shapes match, show that sentence
  // rather than hiding it behind a generic one -- unless it is a raw
  // diagnostic, which stays in Details and Copy details.
  const message =
    code === "unknown" && text && !DIAGNOSTIC_TEXT.test(text)
      ? text.length > 300
        ? `${text.slice(0, 297)}…`
        : text
      : PLAIN[code];
  return {
    code,
    message,
    tierHint: deviceSide ? errorTierHint(support) : null,
    raw: text,
  };
}

/// What Copy details puts on the clipboard. Local only: nothing here is
/// uploaded, and the user decides where to paste it.
export function errorDetails(
  e: PresentedError,
  context: { action?: string; app?: string; version?: string; device?: string; tier?: string } = {},
): string {
  const lines = [
    `Error: ${e.code}`,
    `Message: ${e.message}`,
    context.action ? `Action: ${context.action}` : null,
    context.device ? `TV: ${context.device}` : null,
    context.tier ? `Support: ${context.tier}` : null,
    context.app ? `App: ${context.app}${context.version ? ` ${context.version}` : ""}` : null,
    e.tierHint ? `Note: ${e.tierHint}` : null,
    `Details: ${e.raw || "(none)"}`,
  ];
  return lines.filter((l): l is string => l !== null).join("\n");
}
