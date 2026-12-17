// Shared by the global Snapshots page and a device's Snapshot tab, so both
// describe a restore's skipped Home app and kept packages the same way. The
// mobile counterpart is `mobile/src/lib/snapshotPreview.ts`.

import type {
  ApplyResult,
  DriftItem,
  DriftItemKind,
  KeptPackage,
  SnapshotApplyPlan,
  SnapshotDriftReport,
  SnapshotRestoreSelection,
} from "$lib/types";

export interface RestoreSelectionDraft {
  packages: Set<string>;
  launcher: boolean;
  writes: Set<string>;
  deletes: Set<string>;
}

/// Default editable-preview state: every actionable row starts selected.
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

/// Why the restore leaves the snapshot's Home app alone, or null when it sets
/// Home or Home already matches.
export function launcherSkipReason(plan: SnapshotApplyPlan): string | null {
  if (plan.launcher_to_set) return null;
  if (plan.launcher_skipped_fire_os) {
    return `${plan.launcher_skipped_fire_os} skipped on Fire OS — configure Fire OS launchers in Launcher`;
  }
  if (plan.launcher_not_installed) return `${plan.launcher_not_installed} isn't installed; skipped`;
  if (plan.launcher_disabled) return `${plan.launcher_disabled} is disabled; re-enable it first, then restore`;
  return null;
}

/// True only when the snapshot names a Home app and it already holds Home
/// here. A skipped launcher is never "no change".
export function homeAlreadyMatches(plan: SnapshotApplyPlan, snapshotLauncher: string | null): boolean {
  return snapshotLauncher !== null && !plan.launcher_to_set && launcherSkipReason(plan) === null;
}

/// A restore reports packages it kept on for Home inside `packages_failed` as
/// `pkg (kept: reason)`, and protected ones as `pkg (protected: reason)`;
/// neither is a failure, so they are listed apart.
export function splitRestoreFailures(res: ApplyResult): {
  kept: KeptPackage[];
  protected: KeptPackage[];
  failed: string[];
} {
  const kept: KeptPackage[] = [];
  const held: KeptPackage[] = [];
  const failed: string[] = [];
  for (const entry of res.packages_failed) {
    const k = /^(\S+) \(kept: ([^)]+)\)$/.exec(entry.trim());
    const p = /^(\S+) \(protected: ([\s\S]+)\)$/.exec(entry.trim());
    if (k) kept.push({ package: k[1], reason: k[2] });
    else if (p) held.push({ package: p[1], reason: p[2] });
    else failed.push(entry);
  }
  return { kept, protected: held, failed };
}

/// A failure entry is `pkg (why)`; split it so the list can show the name
/// first. Anything else is shown as it came.
export function failureOutcome(entry: string): { package: string; reason: string | null } {
  const m = /^(\S+) \((.+)\)$/s.exec(entry.trim());
  return m ? { package: m[1], reason: m[2] } : { package: entry.trim(), reason: null };
}
