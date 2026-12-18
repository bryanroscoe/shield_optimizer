// The weekly report's "Unreviewed preinstalled apps people sent" section:
// app reports (POST /v1/diagnostics kind "apps", from the phone's
// More › Unreviewed system apps › Send to developer) grouped by package, with
// the verdict the shipped app lists give each one today. Pure apart from
// fetchAppReports, so the grouping is unit-tested.
//
// Reports are untrusted leads. A package here is one to research, never one
// that is safe; a verdict changes only by a PR to crates/core/data/app-lists/.
// tools/registry-triage reads the same reports in more detail
// (scripts/support-lookup.sh --apps DIR).

import { parseAppReport } from "../src/apps.ts";

export const APP_LISTS = ["common", "shield", "googletv"] as const;
export type AppListName = (typeof APP_LISTS)[number];

export interface AppListEntry {
  package: string;
  risk?: string;
  reviewed_at?: string;
}

export interface CatalogVerdict {
  list: AppListName;
  risk: string;
  reviewed_at: string | null;
}

export interface AppCatalog {
  verdicts: Map<string, CatalogVerdict[]>;
  knownNames: Map<string, string>;
}

export function appCatalog(
  lists: Partial<Record<AppListName, AppListEntry[]>>,
  knownNames: Record<string, { name?: string }> = {},
): AppCatalog {
  const verdicts = new Map<string, CatalogVerdict[]>();
  for (const list of APP_LISTS) {
    for (const entry of lists[list] ?? []) {
      const found = verdicts.get(entry.package) ?? [];
      found.push({ list, risk: entry.risk ?? "unknown", reviewed_at: entry.reviewed_at ?? null });
      verdicts.set(entry.package, found);
    }
  }
  const names = new Map<string, string>();
  for (const [pkg, value] of Object.entries(knownNames)) {
    if (value?.name) names.set(pkg, value.name);
  }
  return { verdicts, knownNames: names };
}

export interface SentAppReport {
  id: number;
  received_at: string;
  install_id: string;
  text: string;
}

export interface AppReportRow {
  package: string;
  installs: number;
  reports: number;
  families: string[];
  deviceOs: string[];
  lastSent: string;
  verdict: CatalogVerdict[];
  knownName: string | null;
}

export interface AppReportSummary {
  rows: AppReportRow[];
  reports: number;
  installs: number;
  /// Stored reports that no longer parse (should be none: the Worker checks them on the way in).
  unreadable: number;
}

export function summarizeAppReports(reports: SentAppReport[], catalog: AppCatalog): AppReportSummary {
  const byPackage = new Map<
    string,
    { installs: Set<string>; reports: Set<number>; families: Set<string>; os: Set<string>; lastSent: string }
  >();
  const installs = new Set<string>();
  let unreadable = 0;
  let read = 0;
  for (const report of reports) {
    const parsed = parseAppReport(report.text);
    if (!parsed) {
      unreadable++;
      continue;
    }
    read++;
    installs.add(report.install_id);
    for (const record of parsed.records) {
      const row = byPackage.get(record.token) ?? {
        installs: new Set<string>(),
        reports: new Set<number>(),
        families: new Set<string>(),
        os: new Set<string>(),
        lastSent: "",
      };
      row.installs.add(report.install_id);
      row.reports.add(report.id);
      row.families.add(record.device_family ?? "unknown");
      if (record.device_os) row.os.add(record.device_os);
      if (report.received_at > row.lastSent) row.lastSent = report.received_at;
      byPackage.set(record.token, row);
    }
  }
  const rows: AppReportRow[] = [...byPackage].map(([pkg, r]) => ({
    package: pkg,
    installs: r.installs.size,
    reports: r.reports.size,
    families: [...r.families].sort(),
    deviceOs: [...r.os].sort(),
    lastSent: r.lastSent,
    verdict: catalog.verdicts.get(pkg) ?? [],
    knownName: catalog.knownNames.get(pkg) ?? null,
  }));
  // Still unreviewed first, then the most installs.
  rows.sort(
    (a, b) =>
      Number(a.verdict.length > 0) - Number(b.verdict.length > 0) ||
      b.installs - a.installs ||
      b.reports - a.reports ||
      a.package.localeCompare(b.package),
  );
  return { rows, reports: read, installs: installs.size, unreadable };
}

/// Values the Worker checked against fixed sets or patterns, each in a code
/// span anyway so nothing in them can render as Markdown.
function codeList(values: string[]): string {
  const safe = values.map((v) => v.replace(/[`|\\\s]/g, "")).filter(Boolean);
  return safe.length > 0 ? safe.map((v) => `\`${v}\``).join(", ") : "-";
}

function verdictText(row: AppReportRow): string {
  if (row.verdict.length > 0) {
    return row.verdict
      .map((v) => `${v.risk} (${v.list}${v.reviewed_at ? `, reviewed ${v.reviewed_at}` : ""})`)
      .join("; ");
  }
  return row.knownName ? `not reviewed; known name "${row.knownName.replace(/[|`\\]/g, "")}"` : "not reviewed";
}

export const APPS_SECTION_TITLE = "Unreviewed preinstalled apps people sent";
/// The issue is public: a package one install sent can point at that one
/// person's TV, so only packages sent from at least this many are listed.
export const APPS_MIN_INSTALLS = 2;
/// Room the section may take: the device tables above use up to 60,000 of
/// GitHub's 65,536-character issue body.
export const APPS_SECTION_BUDGET = 5_000;

export type AppsSectionInput =
  | { ok: true; summary: AppReportSummary; days: number; since: string; truncated: boolean }
  | { ok: false; days: number; error: string };

export function appsMarkdown(input: AppsSectionInput, budget = APPS_SECTION_BUDGET): string {
  let out = `## ${APPS_SECTION_TITLE} (last ${input.days} days)\n\n`;
  if (!input.ok) {
    return `${out}> Couldn't load app reports: ${input.error.replace(/\s+/g, " ").slice(0, 300)}. The device report above is unaffected.\n`;
  }
  const { summary } = input;
  const listed = summary.rows.filter((row) => row.installs >= APPS_MIN_INSTALLS);
  const withheld = summary.rows.length - listed.length;
  const withheldNote =
    withheld > 0
      ? `\n${withheld} package(s) sent from a single install are not listed here; ` +
        "see them with `support-lookup.sh --apps DIR`.\n"
      : "";
  if (summary.rows.length === 0) {
    out += `None sent since ${input.since.slice(0, 10)}.\n`;
    if (summary.unreadable > 0) out += `\n${summary.unreadable} stored report(s) couldn't be read.\n`;
    return out;
  }
  out +=
    `${summary.reports} report(s) from ${summary.installs} install(s) since ${input.since.slice(0, 10)}, ` +
    `sent from the phone's More › Unreviewed system apps. Leads, not evidence: a verdict changes only by a PR to ` +
    "`v2/crates/core/data/app-lists/`. Full detail: `support-lookup.sh --apps DIR`, then `registry-triage`.\n";
  if (input.truncated) out += "\n> Only the newest reports were read; raise the limit for the rest.\n";
  if (summary.unreadable > 0) out += `\n${summary.unreadable} stored report(s) couldn't be read.\n`;
  out += withheldNote;
  if (listed.length === 0) return out;
  const header =
    "\n| Package | Installs | Reports | Device family | Android | Catalog today | Last sent |\n" +
    "| --- | ---: | ---: | --- | --- | --- | --- |\n";
  out += header;
  let shown = 0;
  for (const row of listed) {
    const line =
      `| \`${row.package}\` | ${row.installs} | ${row.reports} | ${codeList(row.families)} | ` +
      `${codeList(row.deviceOs)} | ${verdictText(row)} | ${row.lastSent.slice(0, 10)} |\n`;
    if (out.length + line.length + 120 > budget) break;
    out += line;
    shown++;
  }
  const hidden = listed.length - shown;
  if (hidden > 0) out += `\n${hidden} more not shown (size limit).\n`;
  return out;
}

interface UploadList {
  uploads: Array<{ id: number; received_at: string; install_id: string; kind: string }>;
  truncated: boolean;
}

/// The app reports received since `since` (newest `limit`), each with its text.
export async function fetchAppReports(
  base: string,
  token: string,
  params: { since: string; limit: number },
  fetchImpl: typeof fetch = fetch,
): Promise<{ reports: SentAppReport[]; truncated: boolean }> {
  const headers = { authorization: `Bearer ${token}` };
  const url = new URL("/v1/admin/uploads", base);
  url.searchParams.set("kind", "apps");
  url.searchParams.set("since", params.since);
  url.searchParams.set("limit", String(params.limit));
  const res = await fetchImpl(url, { headers });
  if (!res.ok) throw new Error(`GET ${url.pathname}: ${res.status} ${(await res.text()).slice(0, 200)}`);
  const list = (await res.json()) as UploadList;
  const reports: SentAppReport[] = [];
  for (const upload of list.uploads) {
    if (upload.kind !== "apps") continue;
    const one = new URL(`/v1/admin/uploads/${upload.id}`, base);
    const r = await fetchImpl(one, { headers });
    if (!r.ok) throw new Error(`GET ${one.pathname}: ${r.status}`);
    reports.push({ id: upload.id, received_at: upload.received_at, install_id: upload.install_id, text: await r.text() });
  }
  return { reports, truncated: list.truncated };
}
