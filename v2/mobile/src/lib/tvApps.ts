// The last app list read from each TV over ADB, kept on the phone so Remote can
// name the TV's apps while only the Wi-Fi remote is connected.
//
// Identity safety: a list is filed under the TV's verified hardware id, never
// its address, its name or an `r2:` remote id. No id means nothing is kept.

import {
  isValidPackageId,
  PINS_FULL_MESSAGE,
  type LaunchableRow,
  type PinResult,
} from "../../../shared/remote-shortcuts";
import { api } from "./api";
import { normalizeHardwareId } from "./identity";

const STORAGE_KEY = "atvopt.tvApps.v1";
const MAX_TVS = 8;
const MAX_APPS_PER_TV = 400;
const MAX_PACKAGE_CHARS = 200;
const MAX_NAME_CHARS = 100;
// Saved TVs, pins and icons share this storage's ~5M characters.
const MAX_STORED_CHARS = 256 * 1024;

export interface TvAppList {
  /// When the list was read over ADB, in epoch milliseconds.
  readAt: number;
  apps: LaunchableRow[];
}

interface StoredList extends TvAppList {
  id: string;
}

function idKey(hardwareId: string | null | undefined): string | null {
  const id = normalizeHardwareId(hardwareId);
  return id && !id.startsWith("r2:") ? id : null;
}

function cleanApps(raw: unknown): LaunchableRow[] {
  if (!Array.isArray(raw)) return [];
  const seen = new Set<string>();
  const apps: LaunchableRow[] = [];
  for (const item of raw) {
    if (apps.length >= MAX_APPS_PER_TV) break;
    const pkg: unknown = item?.package;
    if (typeof pkg !== "string" || pkg.length > MAX_PACKAGE_CHARS) continue;
    if (!isValidPackageId(pkg) || seen.has(pkg)) continue;
    seen.add(pkg);
    const name: unknown = item.name;
    apps.push({
      package: pkg,
      name: typeof name === "string" && name.trim() ? name.trim().slice(0, MAX_NAME_CHARS) : null,
    });
  }
  return apps;
}

function readAll(storage: Storage): StoredList[] {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "[]");
    if (!Array.isArray(parsed)) return [];
    const lists = new Map<string, StoredList>();
    for (const item of parsed) {
      const id = typeof item?.id === "string" ? idKey(item.id) : null;
      const readAt: unknown = item?.readAt;
      if (!id || typeof readAt !== "number" || !(readAt > 0) || Number.isNaN(new Date(readAt).getTime())) continue;
      const apps = cleanApps(item.apps);
      if (apps.length && !lists.has(id)) lists.set(id, { id, readAt, apps });
    }
    return [...lists.values()].slice(0, MAX_TVS);
  } catch {
    return [];
  }
}

/// The apps this TV listed the last time they were read over ADB, or null.
export function savedTvApps(
  storage: Storage | null,
  hardwareId: string | null | undefined,
): TvAppList | null {
  const id = idKey(hardwareId);
  if (!storage || !id) return null;
  const list = readAll(storage).find((item) => item.id === id);
  return list ? { readAt: list.readAt, apps: list.apps } : null;
}

/// Keeps the list for this TV, newest TV first. An empty list isn't kept.
export function saveTvApps(
  storage: Storage | null,
  hardwareId: string | null | undefined,
  apps: readonly LaunchableRow[],
  readAt: number = Date.now(),
): void {
  const id = idKey(hardwareId);
  const clean = cleanApps(apps);
  if (!storage || !id || clean.length === 0) return;
  const lists = [{ id, readAt, apps: clean }, ...readAll(storage).filter((item) => item.id !== id)].slice(0, MAX_TVS);
  let json = JSON.stringify(lists);
  while (json.length > MAX_STORED_CHARS && lists.length > 1) {
    lists.pop();
    json = JSON.stringify(lists);
  }
  if (json.length > MAX_STORED_CHARS) return;
  try {
    storage.setItem(STORAGE_KEY, json);
  } catch {
    // Storage is full or blocked: the list lasts for this screen only.
  }
}

/// Saves a list read over `serial`. Another TV can take over an address while
/// the list is read, so the TV has to report the same hardware id afterwards.
export async function keepTvApps(
  storage: Storage | null,
  serial: string,
  hardwareId: string | null | undefined,
  apps: readonly LaunchableRow[],
): Promise<void> {
  const id = idKey(hardwareId);
  if (!storage || !id) return;
  try {
    const answered = await api.deviceMacAddress(serial, null);
    if (idKey(answered?.hardware_id) === id) saveTvApps(storage, id, apps);
  } catch {
    // Not confirmed, so not kept.
  }
}

/// "Dec 20", with the year when it isn't this one.
export function readDate(readAt: number, now: Date = new Date()): string {
  const date = new Date(readAt);
  return date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}

/// What pinning or unpinning `pkg` did, in words.
export function pinMessage(result: PinResult, pkg: string, label: string): string {
  if (result.full) return PINS_FULL_MESSAGE;
  if (!result.pins.includes(pkg)) return `Unpinned ${label}.`;
  return result.saved ? `Pinned ${label} to Remote.` : `Pinned ${label} until you leave Remote.`;
}
