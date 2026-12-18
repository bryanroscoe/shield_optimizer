// What the app already knows about a recorded preinstalled package: its
// friendly name and one line from known-names.json (the same file the
// backend names rows from), and whether CleanYourTV's unreviewed lists
// mention it. Display only: neither changes the verdict, which stays
// Unknown until the package is reviewed into the catalog.

import { loadCleanYourTvCatalog } from "../../../shared/cleanyourtv-source";
import type { ProfileCatalog } from "../../../shared/profile-catalog";

export interface UnreviewedAppInfo {
  name: string | null;
  description: string | null;
  /// CleanYourTV lists that disable it, and that mention it at all.
  cleanYourTv: { disables: number; lists: number } | null;
}

type KnownNames = Record<string, string | { name?: unknown; description?: unknown }>;

let knownNames: Promise<KnownNames> | null = null;

function loadKnownNames(): Promise<KnownNames> {
  knownNames ??= import("../../../crates/core/data/app-lists/known-names.json")
    .then((module) => module.default as KnownNames)
    .catch((error) => {
      knownNames = null;
      throw error;
    });
  return knownNames;
}

function text(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

export function cleanYourTvMentions(
  catalog: ProfileCatalog,
  packages: ReadonlySet<string>,
): Map<string, { disables: number; lists: number }> {
  const out = new Map<string, { disables: number; lists: number }>();
  for (const profile of catalog.profiles) {
    const seen = new Map<string, boolean>();
    for (const entry of profile.entries) {
      if (!packages.has(entry.package)) continue;
      seen.set(entry.package, (seen.get(entry.package) ?? false) || entry.upstream_form === "active_disable");
    }
    for (const [pkg, disables] of seen) {
      const counts = out.get(pkg) ?? { disables: 0, lists: 0 };
      counts.lists += 1;
      if (disables) counts.disables += 1;
      out.set(pkg, counts);
    }
  }
  return out;
}

/// Either source failing leaves its half empty rather than failing both.
export async function unreviewedAppInfo(packages: string[]): Promise<Record<string, UnreviewedAppInfo>> {
  const wanted = new Set(packages);
  const [names, catalog] = await Promise.allSettled([loadKnownNames(), loadCleanYourTvCatalog()]);
  const mentions =
    catalog.status === "fulfilled" ? cleanYourTvMentions(catalog.value, wanted) : null;
  const known = names.status === "fulfilled" ? names.value : {};
  return Object.fromEntries(
    [...wanted].map((pkg) => {
      const entry = Object.prototype.hasOwnProperty.call(known, pkg) ? known[pkg] : undefined;
      return [
        pkg,
        {
          name: typeof entry === "string" ? text(entry) : text(entry?.name),
          description: typeof entry === "string" ? null : text(entry?.description),
          cleanYourTv: mentions ? (mentions.get(pkg) ?? { disables: 0, lists: 0 }) : null,
        },
      ];
    }),
  );
}
