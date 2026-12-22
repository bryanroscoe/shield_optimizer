// Per-TV cache of real launcher icons fetched from installed APKs.
//
// Identity safety: persisted and in-memory cache entries are keyed strictly by
// a verified hardware ID (`scopeId`), never by IP address, and never persisted
// or fetched under null/empty/"unknown" IDs.

import { api } from "./api";
import type { AppIcon } from "./types";

const STORAGE_KEY = "atvopt.appIcons.v1";
const MAX_ICONS_PER_TV = 12;
// The backend returns icons up to 512 KiB. Only small ones are worth saved storage.
const MAX_BASE64_CHARS = 700 * 1024;
const MAX_PERSISTED_ICON_CHARS = 128 * 1024;
// Saved TVs share this storage, so icons may only use a part of its ~5M characters.
const MAX_PERSISTED_CHARS = 1024 * 1024;
const ALLOWED_MIMES = new Set(["image/png", "image/webp", "image/jpeg"]);
const BASE64_RE = /^[A-Za-z0-9+/]+={0,2}$/;
const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;
const PACKAGE_RE = /^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$/;

const FALLBACK_PALETTE = [
  "#2a3548",
  "#3b2e47",
  "#223d3a",
  "#403326",
  "#263a46",
  "#3d2b35",
] as const;

type AllowedMime = "image/png" | "image/webp" | "image/jpeg";

interface CachedIconEntry {
  mime: AllowedMime;
  base64: string;
  background: string | null;
  usedAt: number;
}

export interface ResolvedAppIcon {
  dataUrl: string;
  background: string | null;
}

function verifiedScopeKey(scopeId: string | null | undefined): string | null {
  const trimmed = scopeId?.trim();
  if (!trimmed || trimmed.toLowerCase() === "unknown") return null;
  return trimmed;
}

function normalizeMime(raw: unknown): AllowedMime | null {
  return typeof raw === "string" && ALLOWED_MIMES.has(raw) ? (raw as AllowedMime) : null;
}

function normalizeBase64(raw: unknown): string | null {
  if (typeof raw !== "string" || raw.length === 0 || raw.length > MAX_BASE64_CHARS) {
    return null;
  }
  return BASE64_RE.test(raw) ? raw : null;
}

function normalizeBackground(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return HEX_COLOR_RE.test(trimmed) ? trimmed.toLowerCase() : null;
}

function pruneTvBucket(bucket: Record<string, CachedIconEntry>): Record<string, CachedIconEntry> {
  const entries = Object.entries(bucket);
  if (entries.length <= MAX_ICONS_PER_TV) return bucket;
  entries.sort((a, b) => b[1].usedAt - a[1].usedAt);
  const next: Record<string, CachedIconEntry> = {};
  for (const [pkg, entry] of entries.slice(0, MAX_ICONS_PER_TV)) {
    next[pkg] = entry;
  }
  return next;
}

function loadStore(): Record<string, Record<string, CachedIconEntry>> {
  if (typeof localStorage === "undefined") return {};
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const out: Record<string, Record<string, CachedIconEntry>> = {};
    for (const [scope, bucketRaw] of Object.entries(parsed as Record<string, unknown>)) {
      const scopeKey = verifiedScopeKey(scope);
      if (!scopeKey || !bucketRaw || typeof bucketRaw !== "object" || Array.isArray(bucketRaw)) {
        continue;
      }
      const bucket: Record<string, CachedIconEntry> = {};
      for (const [pkg, entryRaw] of Object.entries(bucketRaw as Record<string, unknown>)) {
        if (!PACKAGE_RE.test(pkg) || !entryRaw || typeof entryRaw !== "object") continue;
        const rec = entryRaw as Record<string, unknown>;
        const mime = normalizeMime(rec.mime);
        const base64 = normalizeBase64(rec.base64);
        if (!mime || !base64) continue;
        const background = normalizeBackground(rec.background);
        const usedAt = typeof rec.usedAt === "number" && Number.isFinite(rec.usedAt) ? rec.usedAt : 0;
        bucket[pkg] = { mime, base64, background, usedAt };
      }
      if (Object.keys(bucket).length > 0) {
        out[scopeKey] = pruneTvBucket(bucket);
      }
    }
    return out;
  } catch {
    return {};
  }
}

function newestIconsWithinBudget(
  store: Record<string, Record<string, CachedIconEntry>>,
): Record<string, Record<string, CachedIconEntry>> {
  const icons = Object.entries(store).flatMap(([scope, bucket]) =>
    Object.entries(bucket).map(([pkg, entry]) => ({ scope, pkg, entry })),
  );
  icons.sort((a, b) => b.entry.usedAt - a.entry.usedAt);
  const kept: Record<string, Record<string, CachedIconEntry>> = {};
  let used = 0;
  for (const { scope, pkg, entry } of icons) {
    if (entry.base64.length > MAX_PERSISTED_ICON_CHARS) continue;
    used += entry.base64.length;
    if (used > MAX_PERSISTED_CHARS) break;
    (kept[scope] ??= {})[pkg] = entry;
  }
  return kept;
}

function persistStore(store: Record<string, Record<string, CachedIconEntry>>): void {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(newestIconsWithinBudget(store)));
  } catch {
    // Storage quota or restricted mode; keep icons in memory for this session.
  }
}

/// Convert a validated `#rrggbb` or Android `#aarrggbb` hex color to CSS.
export function cssIconBackground(hex: string | null | undefined): string | undefined {
  if (!hex || !HEX_COLOR_RE.test(hex)) return undefined;
  if (hex.length === 7) return hex;
  const a = parseInt(hex.slice(1, 3), 16) / 255;
  const r = parseInt(hex.slice(3, 5), 16);
  const g = parseInt(hex.slice(5, 7), 16);
  const b = parseInt(hex.slice(7, 9), 16);
  return `rgba(${r}, ${g}, ${b}, ${Math.round(a * 1000) / 1000})`;
}

/// Deterministic dark tile color for apps without a fetched icon.
export function iconFallbackColor(pkg: string): string {
  let hash = 0;
  for (let i = 0; i < pkg.length; i++) {
    hash = (hash * 31 + pkg.charCodeAt(i)) | 0;
  }
  const index = Math.abs(hash) % FALLBACK_PALETTE.length;
  return FALLBACK_PALETTE[index];
}

/// Single uppercase initial for fallback badges; uses the final segment when unnamed.
export function iconInitial(pkg: string, label: string): string {
  const cleanLabel = label.trim();
  const source = cleanLabel && cleanLabel !== pkg ? cleanLabel : pkg.split(".").pop() || pkg;
  for (let i = 0; i < source.length; i++) {
    const ch = source[i];
    if (/[A-Za-z0-9]/.test(ch)) return ch.toUpperCase();
  }
  return "?";
}

class AppIconsStore {
  private cache = $state<Record<string, Record<string, CachedIconEntry>>>(loadStore());
  private queue: Array<{ scopeKey: string; serial: string; pkg: string; missKey: string }> = [];
  private inFlight = new Set<string>();
  private sessionMisses = new Set<string>();
  private draining = false;

  get(scopeId: string | null | undefined, pkg: string): ResolvedAppIcon | null {
    const scopeKey = verifiedScopeKey(scopeId);
    if (!scopeKey) return null;
    const bucket = Object.prototype.hasOwnProperty.call(this.cache, scopeKey)
      ? this.cache[scopeKey]
      : undefined;
    if (!bucket || !Object.prototype.hasOwnProperty.call(bucket, pkg)) return null;
    const entry = bucket[pkg];
    if (!entry) return null;
    return {
      dataUrl: `data:${entry.mime};base64,${entry.base64}`,
      background: entry.background,
    };
  }

  ensureIcons(
    scopeId: string | null | undefined,
    serial: string | null | undefined,
    generation: number,
    packages: readonly string[],
  ): void {
    const scopeKey = verifiedScopeKey(scopeId);
    const cleanSerial = serial?.trim();
    if (!scopeKey || !cleanSerial || packages.length === 0) return;

    let enqueued = false;
    for (const pkg of packages) {
      if (!PACKAGE_RE.test(pkg)) continue;
      if (this.get(scopeKey, pkg)) continue;
      const inflightKey = `${scopeKey}|${pkg}`;
      const missKey = `${scopeKey}|${generation}|${pkg}`;
      if (this.inFlight.has(inflightKey) || this.sessionMisses.has(missKey)) continue;
      this.inFlight.add(inflightKey);
      this.queue.push({ scopeKey, serial: cleanSerial, pkg, missKey });
      enqueued = true;
    }

    if (enqueued && !this.draining) {
      void this.drain();
    }
  }

  private storeIcon(scopeKey: string, pkg: string, result: AppIcon): boolean {
    const mime = normalizeMime(result.mime);
    const base64 = normalizeBase64(result.base64);
    if (!mime || !base64) return false;
    const background = normalizeBackground(result.background);
    const prev = Object.prototype.hasOwnProperty.call(this.cache, scopeKey)
      ? this.cache[scopeKey]
      : {};
    const nextBucket = pruneTvBucket({
      ...prev,
      [pkg]: {
        mime,
        base64,
        background,
        usedAt: Date.now(),
      },
    });
    const nextCache = {
      ...this.cache,
      [scopeKey]: nextBucket,
    };
    this.cache = nextCache;
    persistStore(nextCache);
    return true;
  }

  private async drain(): Promise<void> {
    this.draining = true;
    try {
      while (this.queue.length > 0) {
        const job = this.queue.shift();
        if (!job) continue;
        const inflightKey = `${job.scopeKey}|${job.pkg}`;
        try {
          const icon = await api.getAppIcon(job.serial, job.pkg, job.scopeKey);
          if (!icon || !this.storeIcon(job.scopeKey, job.pkg, icon)) {
            this.sessionMisses.add(job.missKey);
          }
        } catch {
          this.sessionMisses.add(job.missKey);
        } finally {
          this.inFlight.delete(inflightKey);
        }
      }
    } finally {
      this.draining = false;
    }
  }
}

export const appIcons = new AppIconsStore();
