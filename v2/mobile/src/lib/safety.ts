// The ONE safety vocabulary for the mobile UI. Core's `safety_info` returns
// five kinds (crates/core/src/engine/safety.rs: NeverDisable / HighRisk /
// Caution / Safe / Unknown); this maps each to the label, blurb and CSS class
// every screen renders. Screens must not invent tiers and must not classify
// packages themselves. Labels and descriptions match desktop's
// v2/src/lib/safety.ts word for word, so one TV reads the same on both apps.
//
// `Safe` only ever comes from the reviewed app list, never as a fallback —
// that is what separates "we looked at this and rated it" from "we have no
// idea what this is".

import type { Safety } from "./types";

export type { Safety };
export type SafetyKind = Safety["kind"];

/// Resolution state of an async `safety_info` lookup — same shape as desktop.
export type SafetyStatus =
  | { status: "checking" }
  | { status: "ready"; verdict: Safety }
  | { status: "unavailable"; reason: string };

export interface SafetyTier {
  kind: SafetyKind;
  label: string;
  /// One-line explanation of the tier itself — never a claim about a package.
  description: string;
  /// Suffix for the `.tier-*` / `.risk-*` class rules in each consumer.
  cls: "unknown" | "caution" | "high-risk" | "blocked" | "safe";
  icon: string;
}

export const SAFETY_TIERS: Record<SafetyKind, SafetyTier> = {
  safe: {
    kind: "safe",
    label: "Safe to remove",
    description:
      "Low risk. Reviewed for Android TV — disabling stops only this app itself. Only given to catalog apps, never as a fallback.",
    cls: "safe",
    icon: "check_circle",
  },
  unknown: {
    kind: "unknown",
    label: "Unknown",
    description:
      "Not in the reviewed catalog. No protection or high-risk rule matched, which doesn't prove removing it is safe. Check its purpose before acting.",
    cls: "unknown",
    icon: "help",
  },
  caution: {
    kind: "caution",
    label: "Caution",
    description:
      "Medium risk — feature trade-off. Recoverable, but disabling affects an optional TV feature such as a screensaver, remote companion, game saves, Live Channels or an active custom launcher.",
    cls: "caution",
    icon: "warning",
  },
  high_risk: {
    kind: "high_risk",
    label: "High risk",
    description:
      "Major feature trade-off. Recoverable, but disabling breaks a core TV capability (voice search/mic, Chromecast, Watch Next, Play Store, Home screen, system updates or unverified networking).",
    cls: "high-risk",
    icon: "error",
  },
  never_disable: {
    kind: "never_disable",
    label: "Protected",
    description:
      "Disabling would break the TV or cut this app's connection to it. Every disable and uninstall path refuses these.",
    cls: "blocked",
    icon: "shield",
  },
};

/// The legend, ordered low -> medium -> high -> unknown -> protected.
export const SAFETY_TIER_LIST: SafetyTier[] = [
  SAFETY_TIERS.safe,
  SAFETY_TIERS.caution,
  SAFETY_TIERS.high_risk,
  SAFETY_TIERS.unknown,
  SAFETY_TIERS.never_disable,
];

/// Tier for a resolved `safety_info` result. Null in, null out — an unresolved
/// classification must render as "checking" or an error, never as Unknown.
export function tierOf(safety: Safety | null | undefined): SafetyTier | null {
  return safety ? SAFETY_TIERS[safety.kind] : null;
}

/// The verdict inside a lookup state, or null while it is unresolved.
export function verdictOf(status: SafetyStatus | undefined): Safety | null {
  return status?.status === "ready" ? status.verdict : null;
}

export const CHECKING_LABEL = "Checking…";
export const UNAVAILABLE_LABEL = "Safety unavailable";

/// Label for a resolved verdict.
export function verdictLabel(safety: Safety): string {
  return SAFETY_TIERS[safety.kind].label;
}

/// Short label for a lookup state — never falls back to Unknown while the
/// lookup is unresolved or failed.
export function safetyLabel(status: SafetyStatus | undefined): string {
  if (!status || status.status === "unavailable") return UNAVAILABLE_LABEL;
  if (status.status === "checking") return CHECKING_LABEL;
  return verdictLabel(status.verdict);
}

/// The core-supplied reason, or why there isn't one yet.
export function safetyReason(status: SafetyStatus | undefined): string {
  if (!status) return "Safety lookup has not completed.";
  if (status.status === "checking") return "Safety lookup is in progress.";
  if (status.status === "unavailable") return `Safety lookup failed: ${status.reason}`;
  return status.verdict.reason;
}

/// The core-supplied reason for every canonical verdict.
export function reasonOf(safety: Safety | null | undefined): string {
  return safety?.reason ?? "";
}

/// Host layer refuses these outright — the UI must hard-block, not confirm.
export function isBlocked(safety: Safety | null | undefined): boolean {
  return safety?.kind === "never_disable";
}

/// Whether a package's resolved safety verdict qualifies for a Free user's
/// one-time trial disable. Mirrors core's `eligible_for_free_disable`: only
/// reviewed `safe` verdicts qualify (never protected, caution, unknown, or
/// launchers). The backend enforces the authoritative check.
export function canUseFreeDisable(safety: Safety | null | undefined): boolean {
  return safety?.kind === "safe";
}

/// Needs a loud confirm carrying `reasonOf(safety)` before any removal action.
export function needsConfirm(safety: Safety | null | undefined): boolean {
  return safety?.kind === "high_risk" || safety?.kind === "caution" || safety?.kind === "unknown";
}

/// The Safety/Reason lines shared by every removal confirm prompt.
export function confirmVerdictLine(safety: Safety): string {
  return `Safety: ${verdictLabel(safety)}\nReason: ${safety.reason}`;
}
