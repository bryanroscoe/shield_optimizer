// Health's Suggestion for one memory row — the mobile port of desktop's
// `memorySuggestion` (routes/devices/[serial]/+page.svelte).
//
// A row is an app only once the TV confirms its package candidate is
// installed; then it gets the same `recommendation()` the App List and
// Optimize use. Any other name is a process: it is classified catalog-free
// (`process_safety_info`) and never offered as something to remove. When the
// installed list could not be read nothing is confirmed, and a name with
// package shape says so instead of being called "Not an app".

import type { AppEntry, AppUsage, MemoryEntry } from "./types";
import { isStaleUsage } from "../../../shared/usage";
import { installSource, recommendation, type PackageState, type Recommendation } from "./recommendation";
import { CHECKING_LABEL, safetyLabel, type SafetyStatus } from "./safety";

/// Installed packages and their state, or why we don't have them.
export type InstalledState =
  | { status: "loading" }
  | { status: "failed" }
  | {
      status: "ready";
      packages: Map<string, PackageState>;
      /// The third-party ones. Null or absent when none read as third-party,
      /// which leaves every install source unknown.
      userInstalled?: ReadonlySet<string> | null;
    };

export type CatalogState =
  | { status: "loading" }
  | { status: "failed" }
  | { status: "ready"; entries: Map<string, AppEntry> };

export type MemorySuggestion =
  | { kind: "checking" }
  | { kind: "unconfirmed" }
  | { kind: "recommendation"; pkg: string; rec: Recommendation }
  | { kind: "verdict"; pkg: string; status: SafetyStatus | undefined }
  | { kind: "process"; status: SafetyStatus | undefined };

/// The row's package, only once the device has confirmed it is installed.
export function confirmedPackage(m: MemoryEntry, installed: InstalledState): string | null {
  if (installed.status !== "ready" || m.package === null) return null;
  return installed.packages.has(m.package) ? m.package : null;
}

/// What to ask about this row: the package verdict for a confirmed app, the
/// catalog-free process verdict for anything else. Null while it can't be
/// decided yet.
export function safetyQuery(
  m: MemoryEntry,
  installed: InstalledState,
): { kind: "package" | "process"; name: string } | null {
  if (installed.status === "loading") return null;
  const pkg = confirmedPackage(m, installed);
  return pkg ? { kind: "package", name: pkg } : { kind: "process", name: m.process };
}

/// `usage` is null until the TV's usage history has been read, and empty when
/// it couldn't be.
export function memorySuggestion(
  m: MemoryEntry,
  installed: InstalledState,
  catalog: CatalogState,
  safety: SafetyStatus | undefined,
  usage: Record<string, AppUsage> | null,
): MemorySuggestion {
  if (installed.status === "loading") return { kind: "checking" };
  const pkg = confirmedPackage(m, installed);
  if (pkg === null) {
    if (installed.status === "failed" && m.package !== null) return { kind: "unconfirmed" };
    return { kind: "process", status: safety };
  }
  // A verdict that flips to a recommendation a second later is a column that
  // cannot be trusted at a glance, so wait for the catalog.
  if (catalog.status === "loading") return { kind: "checking" };
  const entry = catalog.status === "ready" ? catalog.entries.get(pkg) : undefined;
  if (entry && installed.status === "ready") {
    const state = installed.packages.get(pkg) ?? null;
    const source = installSource(pkg, installed.userInstalled ?? null);
    const rec = recommendation(entry, state, safety, source, { inUse: !isStaleUsage(usage?.[pkg]) });
    if (rec.kind === "review" && usage === null) return { kind: "checking" };
    return { kind: "recommendation", pkg, rec };
  }
  return { kind: "verdict", pkg, status: safety };
}

/// Label plus a style hint. `act` reads as the accent, `review` /
/// `unavailable` as amber ("look at this first"), and anything that needs
/// nothing recedes — the same scheme as desktop's Suggestion column.
function compactRecLabel(label: string): string {
  switch (label) {
    case "Review: disable if unused":
      return "Review before disabling";
    case "Review: uninstall if unused":
      return "Review before uninstalling";
    case "No change needed":
      return "Keep";
    case "Already disabled":
      return "Disabled";
    default:
      return label;
  }
}

export function suggestionDisplay(s: MemorySuggestion): {
  label: string;
  tone: "act" | "warn" | "muted" | "safe" | "caution" | "high-risk" | "blocked" | "unknown";
} {
  switch (s.kind) {
    case "checking":
      return { label: CHECKING_LABEL, tone: "muted" };
    case "unconfirmed":
      return { label: "Unconfirmed", tone: "warn" };
    case "process":
      return { label: "Process only", tone: "muted" };
    case "recommendation": {
      const label = compactRecLabel(s.rec.label);
      if (s.rec.kind === "act") return { label, tone: "act" };
      if (s.rec.kind === "review" || s.rec.kind === "unavailable") {
        return { label, tone: "warn" };
      }
      return { label, tone: "muted" };
    }
    case "verdict": {
      const label = safetyLabel(s.status);
      if (s.status?.status !== "ready") {
        return { label, tone: s.status?.status === "checking" ? "muted" : "warn" };
      }
      const kind = s.status.verdict.kind;
      return {
        label,
        tone:
          kind === "never_disable"
            ? "blocked"
            : kind === "high_risk"
              ? "high-risk"
              : kind,
      };
    }
  }
}
