import { exports } from "cloudflare:workers";
import { describe, expect, it } from "vitest";
import {
  appCatalog,
  appsMarkdown,
  fetchAppReports,
  summarizeAppReports,
  type SentAppReport,
} from "../scripts/apps-report-lib.ts";
import { ADMIN, post } from "./helpers";

function record(token: string, overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    kind: "installed_package",
    token,
    reason: "uncatalogued_package",
    app_version: "0.1.8",
    registry_version: null,
    device_family: "google_tv",
    device_os: "12",
    ...overrides,
  };
}

function text(records: unknown[]): string {
  return JSON.stringify({ schema_version: 1, truncated: false, records });
}

const catalog = appCatalog(
  { common: [{ package: "com.google.android.feedback", risk: "safe", reviewed_at: "2026-09-19" }] },
  { "com.android.hotwordenrollment.okgoogle": { name: "Hotword Enrollment" } },
);

describe("summarizeAppReports", () => {
  it("groups by package, counts installs once, and puts unreviewed packages first", () => {
    const reports: SentAppReport[] = [
      { id: 1, received_at: "2026-11-28T10:00:00Z", install_id: "a", text: text([record("com.google.android.feedback"), record("com.vendor.tvservice", { device_family: null, device_os: null })]) },
      { id: 2, received_at: "2026-11-30T10:00:00Z", install_id: "a", text: text([record("com.vendor.tvservice", { device_family: "shield", device_os: "11" })]) },
      { id: 3, received_at: "2026-12-01T10:00:00Z", install_id: "b", text: text([record("com.vendor.tvservice"), record("com.android.hotwordenrollment.okgoogle")]) },
      { id: 4, received_at: "2026-12-01T11:00:00Z", install_id: "c", text: "not json" },
    ];
    const summary = summarizeAppReports(reports, catalog);
    expect(summary).toMatchObject({ reports: 3, installs: 2, unreadable: 1 });
    expect(summary.rows.map((r) => r.package)).toEqual([
      "com.vendor.tvservice",
      "com.android.hotwordenrollment.okgoogle",
      "com.google.android.feedback",
    ]);
    expect(summary.rows[0]).toMatchObject({
      installs: 2,
      reports: 3,
      families: ["google_tv", "shield", "unknown"],
      deviceOs: ["11", "12"],
      lastSent: "2026-12-01T10:00:00Z",
      verdict: [],
      knownName: null,
    });
    expect(summary.rows[2]?.verdict).toEqual([{ list: "common", risk: "safe", reviewed_at: "2026-09-19" }]);

    const md = appsMarkdown({ ok: true, summary, days: 30, since: "2026-11-02", truncated: false });
    expect(md).toContain("## Unreviewed preinstalled apps people sent (last 30 days)");
    expect(md).toContain("3 report(s) from 2 install(s) since 2026-11-02");
    expect(md).toContain(
      "| `com.vendor.tvservice` | 2 | 3 | `google_tv`, `shield`, `unknown` | `11`, `12` | not reviewed | 2026-12-01 |",
    );
    // Sent from one install each: counted, never listed in the public issue.
    expect(md).not.toContain("com.android.hotwordenrollment.okgoogle");
    expect(md).not.toContain("com.google.android.feedback");
    expect(md).toContain("2 package(s) sent from a single install are not listed here");
    expect(md).toContain("1 stored report(s) couldn't be read.");
    expect(md).not.toMatch(/\b[ab]\b \|/);
  });

  it("says when nothing was sent, and when the reports couldn't be loaded", () => {
    const none = summarizeAppReports([], catalog);
    expect(appsMarkdown({ ok: true, summary: none, days: 30, since: "2026-11-02T00:00:00Z", truncated: false })).toContain(
      "None sent since 2026-11-02.",
    );
    expect(appsMarkdown({ ok: false, days: 30, error: "GET /v1/admin/uploads: 500 boom" })).toContain(
      "> Couldn't load app reports: GET /v1/admin/uploads: 500 boom. The device report above is unaffected.",
    );
  });

  it("shows verdicts and known names for packages from two or more installs", () => {
    const both = [record("com.google.android.feedback"), record("com.android.hotwordenrollment.okgoogle", { device_os: null })];
    const summary = summarizeAppReports(
      [
        { id: 1, received_at: "2026-12-01T00:00:00Z", install_id: "a", text: text(both) },
        { id: 2, received_at: "2026-12-01T01:00:00Z", install_id: "b", text: text(both) },
      ],
      catalog,
    );
    const md = appsMarkdown({ ok: true, summary, days: 30, since: "2026-11-02", truncated: false });
    expect(md).toContain('not reviewed; known name "Hotword Enrollment"');
    expect(md).toContain("safe (common, reviewed 2026-09-19)");
    expect(md).toContain("| `com.android.hotwordenrollment.okgoogle` | 2 | 2 | `google_tv` | - |");
    expect(md).not.toContain("single install");
  });

  it("lists no table when every package came from one install", () => {
    const summary = summarizeAppReports(
      [{ id: 1, received_at: "2026-12-01T00:00:00Z", install_id: "a", text: text([record("com.vendor.only")]) }],
      catalog,
    );
    const md = appsMarkdown({ ok: true, summary, days: 30, since: "2026-11-02", truncated: false });
    expect(md).toContain("1 report(s) from 1 install(s)");
    expect(md).toContain("1 package(s) sent from a single install are not listed here");
    expect(md).not.toContain("| Package |");
    expect(md).not.toContain("com.vendor.only");
  });

  it("stays inside its size budget", () => {
    const records = Array.from({ length: 200 }, (_, i) => record(`com.vendor.package${i}`));
    const summary = summarizeAppReports(
      ["a", "b"].map((install_id, id) => ({ id, received_at: "2026-12-01T00:00:00Z", install_id, text: text(records) })),
      catalog,
    );
    const md = appsMarkdown({ ok: true, summary, days: 30, since: "2026-11-02", truncated: true }, 3_000);
    expect(md.length).toBeLessThanOrEqual(3_000);
    expect(md).toMatch(/\d+ more not shown \(size limit\)\./);
    expect(md).toContain("Only the newest reports were read");
  });
});

describe("fetchAppReports against the Worker", () => {
  it("reads the app reports sent since a date, with their text", async () => {
    const install_id = crypto.randomUUID();
    const res = await post("/v1/diagnostics", {
      schema: 2,
      kind: "apps",
      install_id,
      app: "mobile",
      app_version: "0.1.8",
      os: "android 15",
      ts: "2026-12-02T12:00:00.000Z",
      reports_enabled: false,
      text: text([record("com.weekly.reportcheck")]),
    });
    expect(res.status).toBe(201);
    const viaWorker = ((input: RequestInfo | URL, init?: RequestInit) => exports.default.fetch(new Request(input, init))) as typeof fetch;
    const since = new Date(Date.now() - 86_400_000).toISOString().slice(0, 10);
    const { reports, truncated } = await fetchAppReports("https://telemetry.test", ADMIN, { since, limit: 200 }, viaWorker);
    expect(truncated).toBe(false);
    const mine = reports.filter((r) => r.install_id === install_id);
    expect(mine).toHaveLength(1);
    const summary = summarizeAppReports(mine, catalog);
    expect(summary.rows.map((r) => r.package)).toEqual(["com.weekly.reportcheck"]);

    await expect(fetchAppReports("https://telemetry.test", "wrong-token", { since, limit: 200 }, viaWorker)).rejects.toThrow(
      /GET \/v1\/admin\/uploads: 401/,
    );
  });
});
