// The text of an app report (POST /v1/diagnostics, schema 2, kind "apps"):
// preinstalled TV packages the app catalog doesn't cover, sent by the phone
// app only when the user presses Send. The client writes it with
// engine/app_review.rs; this checks it field by field again and rebuilds it,
// so a stored report can hold nothing but these fields. It is the
// collector's export shape, so tools/registry-triage reads a saved one as is.

export const APPS_MAX_RECORDS = 200;

const PACKAGE = /^[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+$/;
const VERSION = /^[0-9A-Za-z][0-9A-Za-z.+_-]{0,31}$/;
// An Android release number (`11`, `8.0.0`), as engine::app_review accepts it.
// The weekly public issue prints it, so nothing else gets through.
const DEVICE_OS = /^\d{1,2}(?:\.\d{1,2}){0,2}$/;
const REASONS = new Set(["uncatalogued_package", "unknown_safety_classification", "safety_lookup_unavailable"]);
const FAMILIES = new Set(["shield", "google_tv", "android_tv", "unknown"]);
const RECORD_KEYS = ["kind", "token", "reason", "app_version", "registry_version", "device_family", "device_os"];
const REPORT_KEYS = ["schema_version", "truncated", "records"];

export interface AppRecord {
  kind: "installed_package";
  token: string;
  reason: string;
  app_version: string;
  registry_version: string | null;
  device_family: string | null;
  device_os: string | null;
}

export interface AppReport {
  schema_version: 1;
  truncated: boolean;
  records: AppRecord[];
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function onlyKeys(v: Record<string, unknown>, keys: readonly string[]): boolean {
  return Object.keys(v).every((k) => keys.includes(k)) && keys.every((k) => k in v);
}

function nullable(v: unknown, test: (s: string) => boolean): v is string | null {
  return v === null || (typeof v === "string" && test(v));
}

function appRecord(v: unknown): AppRecord | null {
  if (!isRecord(v) || !onlyKeys(v, RECORD_KEYS)) return null;
  const { kind, token, reason, app_version, registry_version, device_family, device_os } = v;
  if (kind !== "installed_package") return null;
  if (typeof token !== "string" || token.length > 255 || !PACKAGE.test(token)) return null;
  if (typeof reason !== "string" || !REASONS.has(reason)) return null;
  if (typeof app_version !== "string" || !VERSION.test(app_version)) return null;
  if (!nullable(registry_version, (s) => VERSION.test(s))) return null;
  if (!nullable(device_family, (s) => FAMILIES.has(s))) return null;
  if (!nullable(device_os, (s) => DEVICE_OS.test(s))) return null;
  return { kind, token, reason, app_version, registry_version, device_family, device_os };
}

// The report rebuilt from its checked fields, or null when any part of it is
// outside the shape. Nothing is repaired: one bad record refuses the report.
export function parseAppReport(text: string): AppReport | null {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isRecord(raw) || !onlyKeys(raw, REPORT_KEYS)) return null;
  if (raw.schema_version !== 1 || typeof raw.truncated !== "boolean" || !Array.isArray(raw.records)) return null;
  if (raw.records.length === 0 || raw.records.length > APPS_MAX_RECORDS) return null;
  const records: AppRecord[] = [];
  for (const r of raw.records) {
    const record = appRecord(r);
    if (!record) return null;
    records.push(record);
  }
  return { schema_version: 1, truncated: raw.truncated, records };
}
