// Pure row logic for the Optimize screen. The defaults come from
// recommendation.ts — the same function the App List and Health call — so
// mobile's Recommended tab and desktop's Optimize wizard pre-select the same
// apps for the same TV.

import type { AppCategory, AppUsage, OptimizeMode, OptimizePlanItem, Safety } from "./types";
import { daysSinceUsed, isStaleUsage } from "../../../shared/usage";
import { catalogItem, type AppItem } from "./appsList";
import { SAFETY_TIERS, isBlocked, type SafetyKind, type SafetyStatus, type SafetyTier } from "./safety";
import {
  isReinstallable,
  recommendation,
  uninstallOutcome,
  type PackageState,
  type RecommendationContext,
  type RemovalMethod,
} from "./recommendation";

export type RowAction = RemovalMethod | "enable";

/// Enable plans come only from installed, disabled apps. Skip reasons retain
/// the state the planner observed; other actionable plans start enabled.
export function planRowState(item: OptimizePlanItem): PackageState {
  if (item.action.kind === "enable") return "disabled";
  if (item.action.kind === "skip") {
    if (item.action.reason === "not_installed") return "missing";
    if (item.action.reason === "already_disabled") return "disabled";
  }
  return "enabled";
}

/// The action an actionable row runs, or null for a skip row. The engine
/// already downgrades an uninstall the store can't give back; this repeats it
/// so no plan can make an unrecoverable uninstall the action.
export function naturalAction(item: OptimizePlanItem): RowAction | null {
  if (item.action.kind === "skip") return null;
  if (item.action.kind === "uninstall" && !isReinstallable(item.entry)) return "disable";
  return item.action.kind;
}

/// Lookup state for one row from the screen's verdict map and load flags.
export function rowSafety(
  verdict: Safety | undefined,
  loading: boolean,
  failed: boolean,
): SafetyStatus {
  if (verdict) return { status: "ready", verdict };
  if (loading) return { status: "checking" };
  return { status: "unavailable", reason: failed ? "lookup failed" : "no verdict" };
}

/// Whether a row belongs on the Recommended tab and starts selected.
/// Optimize: exactly the rows desktop pre-selects (`recommendation().kind ===
/// "act"`). Restore: the catalog's `default_restore` enables.
export function isPlanRecommended(
  item: OptimizePlanItem,
  mode: OptimizeMode,
  safety: SafetyStatus | undefined,
): boolean {
  const action = naturalAction(item);
  if (mode === "restore") return action === "enable" && item.entry.default_restore;
  if (action !== "disable" && action !== "uninstall") return false;
  return (
    recommendation(item.entry, planRowState(item), safety, item.install_source ?? "unknown").kind === "act"
  );
}

/// A "remove if unused" row whose safety is resolved and not protected —
/// desktop's `isReviewRow`, which earns the amber "Review: … if unused" pill.
/// An app the TV used in the last 30 days doesn't.
export function isReviewRow(
  item: OptimizePlanItem,
  safety: SafetyStatus | undefined,
  usage?: AppUsage,
): boolean {
  const action = naturalAction(item);
  return (
    !!item.entry.review &&
    isStaleUsage(usage) &&
    planRowState(item) === "enabled" &&
    (action === "disable" || action === "uninstall") &&
    safety?.status === "ready" &&
    !isBlocked(safety.verdict)
  );
}

/// The row's own description, or nothing when the safety reason shown above
/// it already carries that sentence. Core builds a reviewed app's reason from
/// the same catalog text (all of it for Safe, its tail for Caution), so
/// printing both would show the sentence twice.
export function rowPurpose(description: string | null | undefined, shownReason: string): string {
  const purpose = (description ?? "").trim();
  if (!purpose) return "";
  return shownReason.includes(purpose) ? "" : purpose;
}

/// Case-insensitive match on the app's name or package id. An empty query
/// matches everything.
export function matchesPlanQuery(item: OptimizePlanItem, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return (
    item.entry.name.toLowerCase().includes(q) || item.entry.package.toLowerCase().includes(q)
  );
}

/// The row as AppDetailSheet reads it. The plan's state is what the TV said
/// when the plan was built; the catalog does not say whether it is a system
/// app, so that stays unknown.
export function planItemApp(item: OptimizePlanItem): AppItem {
  return catalogItem(item.entry, planRowState(item));
}

/// One change the user is about to confirm, with the verdict they saw (null
/// only for an enable).
export interface ConfirmItem {
  item: OptimizePlanItem;
  verdict: Safety | null;
}

function sentence(text: string): string {
  return /[.!?…]$/.test(text) ? text : `${text}.`;
}

const CONFIRM_TIER_ORDER: SafetyKind[] = ["never_disable", "high_risk", "unknown", "caution", "safe"];

export type OptionalCategoryKey = "streaming" | "bloat" | "utilities" | "tv_features";

export type OptimizeRiskFilter = "all" | "safe" | "caution_high";

export interface OptionalCategoryGroup {
  key: OptionalCategoryKey;
  title: string;
  subtitle: string;
  defaultCollapsed: boolean;
  items: OptimizePlanItem[];
}

const OPTIONAL_GROUPS: readonly Omit<OptionalCategoryGroup, "items">[] = [
  {
    key: "streaming",
    title: "Streaming & partner apps",
    subtitle: "Safe to disable if nobody here uses them",
    defaultCollapsed: false,
  },
  {
    key: "bloat",
    title: "OEM & preinstalled extras",
    subtitle: "Preinstalled extras, promos and retired services",
    defaultCollapsed: false,
  },
  {
    key: "utilities",
    title: "Media players & tools",
    subtitle: "Players, browsers, file managers and network tools",
    defaultCollapsed: false,
  },
  {
    key: "tv_features",
    title: "TV features · Caution & High risk",
    subtitle: "Affects live channels, voice search, casting, Home or system updates",
    defaultCollapsed: true,
  },
];

export function optionalCategoryKey(
  item: OptimizePlanItem,
  verdict: Safety | undefined,
): OptionalCategoryKey {
  if (verdict?.kind === "caution" || verdict?.kind === "high_risk") return "tv_features";
  const cat: AppCategory | undefined = item.entry.category;
  if (cat === "tv_features") return "tv_features";
  if (cat === "streaming") return "streaming";
  if (cat === "utilities") return "utilities";
  return "bloat";
}

/// Group Optional catalog rows by functional category, keeping CleanYourTV
/// rows separate and putting TV feature trade-offs (`Caution` before
/// `High risk`) into their own collapsible group at the bottom.
export function groupOptionalCatalogItems(
  items: readonly OptimizePlanItem[],
  verdictOfPkg: (pkg: string) => Safety | undefined,
): OptionalCategoryGroup[] {
  const buckets: Record<OptionalCategoryKey, OptimizePlanItem[]> = {
    streaming: [],
    bloat: [],
    utilities: [],
    tv_features: [],
  };
  for (const item of items) {
    if (item.entry.listed_by) continue;
    buckets[optionalCategoryKey(item, verdictOfPkg(item.entry.package))].push(item);
  }
  const tvRank = (item: OptimizePlanItem): number => {
    const kind = verdictOfPkg(item.entry.package)?.kind;
    return kind === "caution" ? 0 : kind === "high_risk" ? 1 : 2;
  };
  buckets.tv_features.sort((a, b) => tvRank(a) - tvRank(b));
  return OPTIONAL_GROUPS.map((meta) => ({
    ...meta,
    items: buckets[meta.key],
  })).filter((g) => g.items.length > 0);
}

/// Apply search query, risk filter and lazy usage filter to an Optimize item.
/// Never applies `noRecentUse` when `usageReady` is false, so an unreadable or
/// pending usagestats dump never hides rows or claims everything is unused.
export function matchesOptionalFilters(
  item: OptimizePlanItem,
  opts: {
    query: string;
    riskFilter: OptimizeRiskFilter;
    noRecentUse: boolean;
    usageReady: boolean;
    verdict: Safety | undefined;
    usage: AppUsage | undefined;
  },
): boolean {
  if (!matchesPlanQuery(item, opts.query)) return false;
  if (opts.riskFilter === "safe" && opts.verdict?.kind !== "safe") return false;
  if (
    opts.riskFilter === "caution_high" &&
    opts.verdict?.kind !== "caution" &&
    opts.verdict?.kind !== "high_risk"
  ) {
    return false;
  }
  if (opts.noRecentUse && opts.usageReady) {
    if (daysSinceUsed(opts.usage) !== null) return false;
  }
  return true;
}

/// One removal in the Apply confirmation: its verb and name, and the safety
/// reason it expands to.
export interface ConfirmChange {
  label: string;
  reason: string;
}

/// One safety tier's removals in the Apply confirmation.
export interface ConfirmSection {
  kind: SafetyKind;
  label: string;
  cls: SafetyTier["cls"];
  icon: string;
  changes: ConfirmChange[];
}

/// The Apply confirmation as a list: every removal named once with its verb,
/// under its tier, most serious first, each carrying its own safety reason
/// for the dialog to fold behind it. The row unfurled that reason when it was
/// selected. What uninstall means and the animation pass are said once.
export function applyConfirmation(
  items: ConfirmItem[],
  mode: OptimizeMode,
  options: RecommendationContext & { adjustAnimations?: boolean; freeDisable?: boolean } = {},
): { sections: ConfirmSection[]; message: string } {
  const adjustAnimations = options.adjustAnimations ?? true;
  const freeDisable = options.freeDisable ?? false;
  const tiers = new Map<SafetyKind, ConfirmChange[]>();
  const enables: string[] = [];
  // How an uninstalled app comes back depends on the app. When every
  // uninstall shares one case it is said once; otherwise each uninstall
  // carries its own, so every app is still named once.
  const lower = (text: string) => `${text.charAt(0).toLowerCase()}${text.slice(1)}`;
  const outcomes = new Set(
    items
      .filter(({ item }) => naturalAction(item) === "uninstall")
      .map(({ item }) => uninstallOutcome(item.entry.package, item.entry, options).short),
  );
  const perApp = outcomes.size > 1;
  for (const { item, verdict } of items) {
    const action = naturalAction(item);
    if (!action) continue;
    if (action === "enable") {
      enables.push(item.entry.name);
      continue;
    }
    const kind = verdict?.kind ?? "unknown";
    const reason = verdict?.reason.trim() ?? "";
    const changes = tiers.get(kind) ?? [];
    tiers.set(kind, changes);
    changes.push({
      label:
        action === "uninstall"
          ? `Uninstall ${item.entry.name}${perApp ? ` (${lower(uninstallOutcome(item.entry.package, item.entry, options).short)})` : ""}`
          : `Disable ${item.entry.name}`,
      reason: reason ? sentence(reason) : "",
    });
  }
  const sections = CONFIRM_TIER_ORDER.filter((kind) => tiers.has(kind)).map((kind) => {
    const tier = SAFETY_TIERS[kind];
    return { kind, label: tier.label, cls: tier.cls, icon: tier.icon, changes: tiers.get(kind)! };
  });
  const message = [
    enables.length > 0 ? `Re-enable ${enables.join(", ")}.` : "",
    outcomes.size > 0
      ? `Uninstall removes an app for this TV's user, and Restore can't bring it back.${
          perApp ? "" : ` ${[...outcomes][0]}.`
        }`
      : "",
    freeDisable ? "Uses your 1 free disable. Re-enabling is always free." : "",
    !adjustAnimations
      ? "Animation scales aren't changed without Pro."
      : mode === "optimize"
        ? options.fireOs
          ? "Animation scales stay at 1× on Fire OS (0.5× can break the Fire TV side menu)."
          : "Afterward, animation scales are set to 0.5×."
        : "Afterward, animation scales are reset to 1×.",
  ]
    .filter(Boolean)
    .join(" ");
  return { sections, message };
}
