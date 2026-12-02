import { env } from "cloudflare:workers";
import { describe, expect, it } from "vitest";
import { APPS_MAX_RECORDS, parseAppReport } from "../src/apps";
import { validateUpload } from "../src/uploads";
import { ADMIN, call, post } from "./helpers";

const auth = { authorization: `Bearer ${ADMIN}` };

function record(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    kind: "installed_package",
    token: "com.android.hotwordenrollment.okgoogle",
    reason: "uncatalogued_package",
    app_version: "0.1.8",
    registry_version: null,
    device_family: "google_tv",
    device_os: "12",
    ...overrides,
  };
}

function report(records: unknown[] = [record()], extra: Record<string, unknown> = {}): string {
  return JSON.stringify({ schema_version: 1, truncated: false, records, ...extra }, null, 2);
}

function upload(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    schema: 2,
    kind: "apps",
    install_id: crypto.randomUUID(),
    app: "mobile",
    app_version: "0.1.8",
    os: "android 15",
    ts: "2026-12-02T12:00:00.000Z",
    reports_enabled: false,
    text: report(),
    ...overrides,
  };
}

function reason(raw: unknown): string | null {
  const r = validateUpload(raw);
  return r.ok ? null : r.reason;
}

describe("app reports (POST /v1/diagnostics, kind apps)", () => {
  it("takes only the phone's checked list of package ids", () => {
    expect(reason(upload())).toBeNull();
    expect(reason(upload({ app: "desktop" }))).toBe("unsupported_app");
    expect(reason(upload({ schema: 1 }))).toBe("unsupported_app");
    expect(reason(upload({ note: "my TV is at 192.168.1.5" }))).toBe("bad_note");
    expect(reason(upload({ note: null }))).toBeNull();
    expect(reason(upload({ text: "" }))).toBe("bad_apps_report");
    expect(reason(upload({ text: undefined }))).toBe("bad_apps_report");
    expect(reason(upload({ text: "not json" }))).toBe("bad_apps_report");
    expect(reason(upload({ text: report([]) }))).toBe("bad_apps_report");
    const many = Array.from({ length: APPS_MAX_RECORDS + 1 }, (_, i) => record({ token: `com.vendor.p${i}` }));
    expect(reason(upload({ text: report(many) }))).toBe("bad_apps_report");
    expect(reason(upload({ text: report(many.slice(0, APPS_MAX_RECORDS)) }))).toBeNull();
  });

  it("refuses a report with anything outside its fields, instead of repairing it", () => {
    const bad: Array<Record<string, unknown>> = [
      { token: "192.168.1.5:5555" },
      { token: "10.0.0.1" },
      { token: "com.example/../etc" },
      { token: "single" },
      { token: `com.${"a".repeat(260)}` },
      { kind: "unresolved_process" },
      { reason: "process_not_resolved" },
      { reason: "user_report_other" },
      { app_version: "1.0 beta" },
      { registry_version: "" },
      { device_family: "fire_tv" },
      { device_os: "11; serial=0323220012345" },
      { device_os: "11 [click](https://evil.example)" },
      { device_os: "VanillaIceCream" },
      { device_os: "Android 11" },
      { device_os: "123" },
      { device_os: "1.2.3.4" },
      { serial: "0323220012345" },
      { first_seen: "2026-12-01T00:00:00Z" },
      { name: "Living Room TV" },
    ];
    for (const overrides of bad) {
      expect(parseAppReport(report([record(), record(overrides)])), JSON.stringify(overrides)).toBeNull();
    }
    for (const os of ["9", "11", "14", "8.0.0", "7.1.2"]) {
      expect(parseAppReport(report([record({ device_os: os })])), os).not.toBeNull();
    }
    const missing = record();
    delete missing.device_os;
    expect(parseAppReport(report([missing]))).toBeNull();
    expect(parseAppReport(report([record()], { install_id: crypto.randomUUID() }))).toBeNull();
    expect(parseAppReport(report([record()], { schema_version: 2 }))).toBeNull();
    expect(parseAppReport(report([record()], { truncated: "no" }))).toBeNull();
  });

  it("stores the rebuilt report and lists it for review", async () => {
    const before = new Date(Date.now() - 1000).toISOString();
    const install_id = crypto.randomUUID();
    const res = await post("/v1/diagnostics", upload({ install_id, text: report([record(), record({ token: "com.vendor.tvservice", device_family: null, device_os: null })]) }));
    expect(res.status).toBe(201);
    const { id } = (await res.json()) as { id: number };
    const row = await env.DB.prepare("SELECT kind, app, note, body FROM diag_uploads WHERE id = ?1").bind(id).first<Record<string, unknown>>();
    expect(row).toMatchObject({ kind: "apps", app: "mobile", note: null });
    const stored = JSON.parse(String(row?.body));
    expect(stored).toEqual({
      schema_version: 1,
      truncated: false,
      records: [record(), record({ token: "com.vendor.tvservice", device_family: null, device_os: null })],
    });

    const list = (await (await call(`/v1/admin/uploads?kind=apps&since=${encodeURIComponent(before)}`, { headers: auth })).json()) as {
      kind: string;
      uploads: Array<{ id: number; kind: string; note_preview: string | null }>;
    };
    expect(list.kind).toBe("apps");
    expect(list.uploads.map((u) => u.id)).toContain(id);
    expect(list.uploads.every((u) => u.kind === "apps" && u.note_preview === null)).toBe(true);

    const text = await call(`/v1/admin/uploads/${id}`, { headers: auth });
    expect(text.status).toBe(200);
    expect(text.headers.get("x-upload-kind")).toBe("apps");
    // What registry-triage reads: the export shape, nothing in front of it.
    expect(JSON.parse(await text.text())).toEqual(stored);
  });
});
