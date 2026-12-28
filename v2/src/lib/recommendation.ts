// What we suggest doing with one catalog app, in one place.
//
// The App List, the Optimize wizard's defaults and Health's Suggestion column
// all read this, so one app gets the same label and the same method on every
// screen.
//
// Pure: catalog entry, on-device state and safety verdict in, suggestion out.

import type { AppEntry, InstallSource } from "$lib/types";
import { isBlocked, type SafetyStatus } from "$lib/safety";
import sideloadCatalog from "$lib/sideload-catalog.json";

export type PackageState = "enabled" | "disabled" | "missing";
export type RemovalMethod = "disable" | "uninstall";
export type { InstallSource };

export type Recommendation =
  | { kind: "done"; label: string }
  | { kind: "act"; label: string; action: RemovalMethod }
  | { kind: "review"; label: string; action: RemovalMethod }
  | { kind: "restore"; label: string }
  | { kind: "unavailable"; label: string }
  | { kind: "keep"; label: string };

export const NO_CHANGE_LABEL = "No change needed";

export interface SideloadSource {
  name: string;
  url: string;
}

const SIDELOAD_SOURCES: Record<string, SideloadSource> = Object.fromEntries(
  (sideloadCatalog as { name: string; package: string; url: string }[]).map((s) => [
    s.package,
    { name: s.name, url: s.url },
  ]),
);

/// Where a sideloaded app comes from, when we know. Null means we don't — which
/// is not the same as "it's on the Play Store".
export function sideloadSource(pkg: string): SideloadSource | null {
  return SIDELOAD_SOURCES[pkg] ?? null;
}

export interface RecommendationContext {
  /// Confirmed Fire OS TV (ships without Google Play), so `play_store: true`
  /// does not establish reinstallability.
  fireOs?: boolean;
  /// The TV recorded foreground use in the last 30 days (`!isStaleUsage`), so
  /// "if unused" is already answered and a review app gets no suggestion.
  /// False or unset when it recorded none, or the usage history was not read.
  inUse?: boolean;
}

/// Can the user get this back from the store after uninstalling it? Mirrors
/// the engine's `AppEntry::reinstallable_for` (crates/core/src/engine/types.rs).
export function isReinstallable(
  a: Pick<AppEntry, "play_store" | "defunct">,
  ctx?: RecommendationContext,
): boolean {
  if (ctx?.fireOs) return !!a.defunct;
  return a.play_store || !!a.defunct;
}

/// The method it is safe to *recommend* — mirrors the engine's `safe_method_for`:
/// an uninstall you cannot undo from the store is downgraded to the
/// reversible disable.
export function effectiveMethod(a: AppEntry, ctx?: RecommendationContext): RemovalMethod {
  return a.method === "uninstall" && !isReinstallable(a, ctx) ? "disable" : a.method;
}

/// Whether Uninstall may be *offered* at all. Store apps, defunct services,
/// and sideloads whose source we can name — the confirm prompt names it. A
/// preinstalled app with no store listing gets Disable only.
export function canOfferUninstall(a: AppEntry, ctx?: RecommendationContext): boolean {
  return isReinstallable(a, ctx) || sideloadSource(a.package) !== null;
}

/// Whether App List offers Uninstall beside Disable for a catalog store app
/// (#325). Only an ordinary store app: a high-risk or advanced system piece
/// (Google TV Home, Setup Wraith, the voice service) or one the TV ships with
/// and Reinstall restores keeps Disable as its only removal on that row.
export function canOfferStoreUninstall(a: AppEntry, ctx?: RecommendationContext): boolean {
  if (ctx?.fireOs) return false;
  return a.play_store && !a.defunct && !a.default_restore && (a.risk === "safe" || a.risk === "medium");
}

/// The install source from `pm list packages -3`. A failed or empty read is
/// unknown, never "preinstalled".
export function installSource(pkg: string, userInstalled: ReadonlySet<string> | null): InstallSource {
  if (!userInstalled || userInstalled.size === 0) return "unknown";
  return userInstalled.has(pkg) ? "user" : "preinstalled";
}

/// Android's third-party package list does not verify Play Store origin.
/// Review rows always suggest the reversible Disable; explicit Uninstall
/// availability is still controlled by canOfferUninstall.
export function suggestedMethod(_a: AppEntry, _source: InstallSource): RemovalMethod {
  return "disable";
}

export function reviewLabel(method: RemovalMethod): string {
  return method === "uninstall" ? "Review: uninstall if unused" : "Review: disable if unused";
}

/// What we'd suggest for this row given its current on-device state.
/// `act` = recommended by default. `review` = worth removing if you don't use
/// it, never a default, and not suggested for an app in use (`ctx.inUse`).
/// `restore` = gone, and worth bringing back.
/// `done` / `keep` = nothing to do. `unavailable` = we can't say yet.
/// Install source alone never establishes store provenance.
export function recommendation(
  a: AppEntry,
  state: PackageState | null,
  safety: SafetyStatus | undefined,
  source: InstallSource = "unknown",
  ctx?: RecommendationContext,
): Recommendation {
  if (state === null) return { kind: "unavailable", label: "State unavailable" };
  if (state === "missing") {
    if (a.default_restore) return { kind: "restore", label: "Reinstall" };
    if (a.default_optimize && (a.method === "uninstall" || a.uninstall_recommended)) {
      return { kind: "done", label: "Already uninstalled" };
    }
    return { kind: "keep", label: NO_CHANGE_LABEL };
  }
  const method = effectiveMethod(a, ctx);
  if (safety?.status !== "ready") return { kind: "unavailable", label: "Safety unavailable" };
  if (isBlocked(safety.verdict)) return { kind: "done", label: "Protected" };
  const review = suggestedMethod(a, source);
  if (safety.verdict.kind === "unknown") {
    return state === "enabled" && !ctx?.inUse
      ? { kind: "review", label: reviewLabel(review), action: review }
      : { kind: "keep", label: NO_CHANGE_LABEL };
  }
  if (a.default_optimize) {
    if (method === "disable") {
      return state === "disabled"
        ? { kind: "done", label: "Already disabled" }
        : { kind: "act", label: "Disable", action: "disable" };
    }
    return { kind: "act", label: "Uninstall", action: "uninstall" };
  }
  if (a.review && state === "enabled" && !ctx?.inUse) {
    return { kind: "review", label: reviewLabel(review), action: review };
  }
  return { kind: "keep", label: NO_CHANGE_LABEL };
}

export interface UninstallOutcome {
  /// One line for the row, shown while Uninstall is the chosen action.
  short: string;
  /// The paragraph the confirm prompt carries.
  detail: string;
}

/// What getting an app back takes after Uninstall. Every uninstall is
/// `pm uninstall --user 0`: it removes the app for this TV's user. A copy that
/// came with the TV keeps its APK, but the App List offers Reinstall only for
/// apps the catalog recommends restoring, so only those say so.
export function uninstallOutcome(
  pkg: string,
  entry: AppEntry | null,
  ctx?: RecommendationContext,
): UninstallOutcome {
  const reinstall = entry?.default_restore
    ? " If it came with the TV, Reinstall in the App List can bring it back while its APK is still on the TV."
    : "";
  if (entry?.play_store && !ctx?.fireOs) {
    return {
      short: "Get it back from the Play Store",
      detail: `Uninstall removes it for this TV's user. Get it back from the Play Store.${reinstall}`,
    };
  }
  const source = sideloadSource(pkg);
  if (source) {
    return {
      short: `Not on the Play Store: reinstall from ${source.name}`,
      detail: `Not on the Play Store. To get it back you would reinstall ${source.name} from ${source.url}. Back up its APK first if you might want this exact version.${reinstall}`,
    };
  }
  if (entry?.defunct) {
    return {
      short: "Discontinued: no way to download it again",
      detail: `This service is discontinued and has no store listing, so once it is uninstalled there is nowhere to download it again.${reinstall}`,
    };
  }
  if (ctx?.fireOs) {
    return {
      short: "Fire TV has no Play Store: back up its APK first",
      detail: `Fire TV has no Play Store. Getting this app back requires the Amazon Appstore (if listed there) or a backed-up APK. Prefer Disable unless you are sure.${reinstall}`,
    };
  }
  return {
    short: "May not be on the Play Store: back up its APK first",
    detail: `ATV Optimizer can't confirm this is on the Play Store. If it isn't, getting it back needs its APK, so back it up first.${reinstall}`,
  };
}

/// The paragraph an uninstall confirm carries: how, or whether, the app can
/// come back.
export function uninstallNote(
  pkg: string,
  entry: AppEntry | null,
  ctx?: RecommendationContext,
): string {
  return uninstallOutcome(pkg, entry, ctx).detail;
}
