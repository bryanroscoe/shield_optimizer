// Rows for the snapshot "Preview restore" sheet — the mobile port of
// desktop's plan table (routes/snapshots/+page.svelte): Item, Now, What
// happens. "Now" is what the TV reported when the plan was computed; a
// setting already at the snapshot's value is listed as "Already set" rather
// than counted as work.

import type {
  ApplyResult,
  DriftItem,
  DriftItemKind,
  SnapshotApplyPlan,
  SnapshotDriftReport,
  SnapshotFile,
  SnapshotRestoreSelection,
} from "./types";

export type PreviewRowKind = "disable" | "launcher" | "setting" | "reset";

export interface PreviewRow {
  item: string;
  now: string;
  /// What happens — the action for acting rows, the reason for the rest.
  result: string;
  kind: PreviewRowKind;
}

export interface RestoreSelectionDraft {
  packages: Set<string>;
  launcher: boolean;
  writes: Set<string>;
  deletes: Set<string>;
}

export function initialRestoreSelection(plan: SnapshotApplyPlan): RestoreSelectionDraft {
  return {
    packages: new Set(plan.packages_to_disable),
    launcher: plan.launcher_to_set !== null,
    writes: new Set(Object.keys(plan.settings_to_write)),
    deletes: new Set(plan.settings_to_delete),
  };
}

export function countTotalActions(plan: SnapshotApplyPlan): number {
  return (
    plan.packages_to_disable.length +
    (plan.launcher_to_set ? 1 : 0) +
    Object.keys(plan.settings_to_write).length +
    plan.settings_to_delete.length
  );
}

export function countSelectedActions(
  plan: SnapshotApplyPlan,
  draft: RestoreSelectionDraft,
): number {
  let n = 0;
  for (const pkg of plan.packages_to_disable) {
    if (draft.packages.has(pkg)) n++;
  }
  if (plan.launcher_to_set && draft.launcher) n++;
  for (const k of Object.keys(plan.settings_to_write)) {
    if (draft.writes.has(k)) n++;
  }
  for (const k of plan.settings_to_delete) {
    if (draft.deletes.has(k)) n++;
  }
  return n;
}

export function isRowSelected(row: PreviewRow, draft: RestoreSelectionDraft): boolean {
  if (row.kind === "disable") return draft.packages.has(row.item);
  if (row.kind === "launcher") return draft.launcher;
  if (row.kind === "setting") return draft.writes.has(row.item);
  return draft.deletes.has(row.item);
}

export function toggleRowSelection(
  row: PreviewRow,
  draft: RestoreSelectionDraft,
): RestoreSelectionDraft {
  if (row.kind === "disable") {
    const packages = new Set(draft.packages);
    if (packages.has(row.item)) packages.delete(row.item);
    else packages.add(row.item);
    return { ...draft, packages };
  }
  if (row.kind === "launcher") {
    return { ...draft, launcher: !draft.launcher };
  }
  if (row.kind === "setting") {
    const writes = new Set(draft.writes);
    if (writes.has(row.item)) writes.delete(row.item);
    else writes.add(row.item);
    return { ...draft, writes };
  }
  const deletes = new Set(draft.deletes);
  if (deletes.has(row.item)) deletes.delete(row.item);
  else deletes.add(row.item);
  return { ...draft, deletes };
}

export function toRestoreSelection(
  plan: SnapshotApplyPlan,
  draft: RestoreSelectionDraft,
): SnapshotRestoreSelection {
  return {
    packages_to_disable: plan.packages_to_disable.filter((pkg) => draft.packages.has(pkg)),
    apply_launcher: Boolean(plan.launcher_to_set && draft.launcher),
    settings_to_write: Object.keys(plan.settings_to_write).filter((k) => draft.writes.has(k)),
    settings_to_delete: plan.settings_to_delete.filter((k) => draft.deletes.has(k)),
  };
}

export function driftContextLine(report: SnapshotDriftReport): string {
  const parts: string[] = [];
  if (report.device_name.trim()) parts.push(report.device_name.trim());
  if (report.android_version.trim()) parts.push(`Android ${report.android_version.trim()}`);
  if (report.update_context?.trim()) parts.push(report.update_context.trim());
  return parts.join(" · ");
}

export function driftKindTag(kind: DriftItemKind): string {
  if (kind === "app") return "APP";
  if (kind === "setting") return "SETTING";
  return "HOME";
}

export function driftItemSummary(item: DriftItem): string {
  if (item.kind === "app") {
    return `${item.label} ${item.change} · ${item.expected} → ${item.actual}`;
  }
  return `${item.label} · ${item.expected} → ${item.actual}`;
}

export interface PreviewRows {
  acting: PreviewRow[];
  unchanged: PreviewRow[];
}

/// What a restore leaves alone so the TV keeps a Home screen. Older cores send
/// neither field, so both are read as optional.
type HomeSafety = {
  /// The snapshot's launcher when it is installed but disabled here.
  launcher_disabled?: string | null;
  /// Listed as disabled in the snapshot but kept on; `reason` is display-ready.
  packages_kept?: { package: string; reason: string }[];
};

function homeSafety(plan: SnapshotApplyPlan): Required<HomeSafety> {
  const extra = plan as SnapshotApplyPlan & HomeSafety;
  return { launcher_disabled: extra.launcher_disabled ?? null, packages_kept: extra.packages_kept ?? [] };
}

/// Why the restore won't change the Home app, shown beside Restore rather than
/// only inside the collapsed list. Null when Home will be set or already matches.
export function launcherSkipNote(plan: SnapshotApplyPlan): string | null {
  if (plan.launcher_to_set) return null;
  if (plan.launcher_skipped_fire_os) {
    return `Fire OS keeps Amazon's launcher as Home, so ${plan.launcher_skipped_fire_os} won't be set here. Turn it on in Launcher after restoring.`;
  }
  if (plan.launcher_not_installed) return `${plan.launcher_not_installed} isn't installed on this TV.`;
  const disabled = homeSafety(plan).launcher_disabled;
  if (disabled) {
    return `${disabled} is disabled on this TV, and restoring a snapshot never re-enables anything. Enable it first, then restore again.`;
  }
  return null;
}

/// Packages the snapshot lists as disabled that the restore keeps on, with
/// the core's reason, so they can be named beside Restore.
export function keptPackages(plan: SnapshotApplyPlan): { package: string; reason: string }[] {
  return homeSafety(plan).packages_kept;
}

export function previewRows(plan: SnapshotApplyPlan, snapshotLauncher: string | null): PreviewRows {
  const now = plan.current_values ?? {};
  const currentLauncher = plan.current_launcher ?? "—";
  const acting: PreviewRow[] = [];
  const unchanged: PreviewRow[] = [];

  for (const pkg of plan.packages_to_disable) {
    acting.push({
      item: pkg,
      now: "enabled",
      result: "Disable",
      kind: "disable",
    });
  }
  for (const pkg of plan.packages_absent_skipped ?? []) {
    unchanged.push({ item: pkg, now: "—", result: "Skipped: recorded absent, and this TV's hardware ID isn't verified against the snapshot", kind: "disable" });
  }
  if (plan.launcher_to_set) {
    acting.push({
      item: "Home app",
      now: currentLauncher,
      result: `Set Home → ${plan.launcher_to_set}`,
      kind: "launcher",
    });
  }
  for (const [key, value] of Object.entries(plan.settings_to_write)) {
    acting.push({ item: key, now: now[key] ?? "unset", result: `Set → ${value}`, kind: "setting" });
  }
  for (const key of plan.settings_to_delete) {
    acting.push({
      item: key,
      now: now[key] ?? "—",
      result: "Reset → device default",
      kind: "reset",
    });
  }

  if (plan.launcher_skipped_fire_os) {
    unchanged.push({
      item: "Home app",
      now: currentLauncher,
      result: `${plan.launcher_skipped_fire_os} skipped on Fire OS; set up in Launcher`,
      kind: "launcher",
    });
  } else if (plan.launcher_not_installed) {
    unchanged.push({
      item: "Home app",
      now: currentLauncher,
      result: `${plan.launcher_not_installed} isn't installed; skipped`,
      kind: "launcher",
    });
  } else if (!plan.launcher_to_set && homeSafety(plan).launcher_disabled) {
    unchanged.push({
      item: "Home app",
      now: currentLauncher,
      result: `${homeSafety(plan).launcher_disabled} is disabled; skipped`,
      kind: "launcher",
    });
  } else if (!plan.launcher_to_set && snapshotLauncher !== null) {
    unchanged.push({ item: "Home app", now: currentLauncher, result: "Already Home", kind: "launcher" });
  }
  for (const kept of homeSafety(plan).packages_kept) {
    unchanged.push({ item: kept.package, now: "enabled", result: `Kept on: ${kept.reason}`, kind: "disable" });
  }
  for (const held of plan.packages_protected ?? []) {
    unchanged.push({ item: held.package, now: "enabled", result: `Protected, left on: ${held.reason}`, kind: "disable" });
  }
  for (const key of plan.settings_already_set) {
    unchanged.push({ item: key, now: now[key] ?? "unset", result: "Already set", kind: "setting" });
  }
  for (const pkg of plan.packages_already_disabled) {
    unchanged.push({ item: pkg, now: "disabled", result: "Already disabled", kind: "disable" });
  }
  for (const pkg of plan.packages_not_installed) {
    unchanged.push({ item: pkg, now: "not installed", result: "Not on device", kind: "disable" });
  }
  return { acting, unchanged };
}

/// Desktop's one-line plan summary.
export function previewSummary(
  plan: SnapshotApplyPlan,
  draft?: RestoreSelectionDraft,
): string {
  const pkgs = draft
    ? plan.packages_to_disable.filter((p) => draft.packages.has(p)).length
    : plan.packages_to_disable.length;
  const settings = draft
    ? Object.keys(plan.settings_to_write).filter((k) => draft.writes.has(k)).length
    : Object.keys(plan.settings_to_write).length;
  const deletes = draft
    ? plan.settings_to_delete.filter((k) => draft.deletes.has(k)).length
    : plan.settings_to_delete.length;
  const launcher = draft ? Boolean(plan.launcher_to_set && draft.launcher) : Boolean(plan.launcher_to_set);
  const parts = [
    `${pkgs} to disable`,
    `${plan.packages_already_disabled.length} already disabled`,
    `${plan.packages_not_installed.length} not installed`,
    `${settings} setting${settings === 1 ? "" : "s"} to change`,
    `${deletes} to reset`,
  ];
  const absent = plan.packages_absent_skipped?.length ?? 0;
  if (absent > 0) parts.push(`${absent} recorded absent (skipped)`);
  const kept = homeSafety(plan).packages_kept.length;
  if (kept > 0) parts.push(`${kept} kept on for Home`);
  const held = plan.packages_protected?.length ?? 0;
  if (held > 0) parts.push(`${held} protected`);
  if (launcher) parts.push("Home app");
  if (draft) {
    const skipped = countTotalActions(plan) - countSelectedActions(plan, draft);
    if (skipped > 0) parts.push(`${skipped} skipped`);
  }
  return parts.join(" · ");
}

/// The name a snapshot goes by everywhere on screen: its label, else the TV
/// it was taken from.
export function snapshotName(snap: Pick<SnapshotFile, "label" | "device_name">): string {
  return snap.label?.trim() || snap.device_name;
}

export interface RestoreOutcomeRow {
  item: string;
  /// The backend's own reason, shown as given.
  reason: string;
}

/// Everything a finished restore skipped, kept or failed, each with its reason.
/// Package entries come as `pkg (reason)` and settings as `key: reason`; an
/// entry in neither shape is shown whole rather than guessed at.
export function restoreOutcome(
  res: ApplyResult,
  plan: Pick<SnapshotApplyPlan, "launcher_to_set"> | null = null,
): RestoreOutcomeRow[] {
  const rows: RestoreOutcomeRow[] = [];
  for (const entry of res.packages_failed) {
    const m = /^(\S+) \(([\s\S]+)\)$/.exec(entry.trim());
    const reason = m?.[2].replace(/^protected: /, "Protected, left on: ");
    rows.push(m && reason ? { item: m[1], reason } : { item: entry, reason: "Couldn't disable it." });
  }
  const message = res.launcher_message?.trim() ?? "";
  if (!res.launcher_set && message) {
    rows.push({ item: "Home app", reason: message });
  } else if (!res.launcher_set && plan?.launcher_to_set) {
    rows.push({ item: "Home app", reason: `${plan.launcher_to_set} wasn't set as Home.` });
  }
  for (const entry of res.settings_failed) {
    const cut = entry.indexOf(": ");
    rows.push(
      cut > 0
        ? { item: entry.slice(0, cut), reason: entry.slice(cut + 2) }
        : { item: entry, reason: "Couldn't change it." },
    );
  }
  return rows;
}
