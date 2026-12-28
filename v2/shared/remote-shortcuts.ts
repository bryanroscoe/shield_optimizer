// The Remote's Open app picker: installed apps by name, and up to
// `MAX_PINS` pinned shortcuts per TV. Both apps use this module so a TV's pins mean the same
// thing on either.

export const MAX_PINS = 8;

/// What a refused pin says.
export const PINS_FULL_MESSAGE = `Remote holds ${MAX_PINS} pinned apps. Unpin one first.`;

/// Curated list of common Android TV / Google TV / Shield apps for Remote-only
/// mode where the phone cannot list installed packages via ADB. Static
/// suggestions only — never claims an app is installed on the connected TV.
export const COMMON_TV_APPS: readonly LaunchableRow[] = [
  { package: "com.google.android.youtube.tv", name: "YouTube" },
  { package: "com.netflix.ninja", name: "Netflix" },
  { package: "com.amazon.amazonvideo.livingroom", name: "Amazon Prime Video" },
  { package: "com.disney.disneyplus", name: "Disney+" },
  { package: "com.plexapp.android", name: "Plex" },
  { package: "com.teamsmart.videomanager.tv", name: "SmartTube" },
  { package: "org.jellyfin.androidtv", name: "Jellyfin" },
  { package: "org.xbmc.kodi", name: "Kodi" },
  { package: "com.spotify.tv.android", name: "Spotify" },
  { package: "com.hulu.livingroomplus", name: "Hulu" },
  { package: "com.wbd.stream", name: "HBO Max" },
  { package: "com.apple.atve.androidtv.appletv", name: "Apple TV" },
  { package: "com.peacocktv.peacockandroid", name: "Peacock" },
  { package: "com.cbs.ott", name: "Paramount+" },
  { package: "tv.twitch.android.app", name: "Twitch" },
  { package: "com.crunchyroll.crunchyroid", name: "Crunchyroll" },
  { package: "com.stremio.one", name: "Stremio" },
  { package: "org.videolan.vlc", name: "VLC" },
  { package: "com.tubitv", name: "Tubi" },
  { package: "tv.pluto.android", name: "Pluto TV" },
  { package: "com.spocky.projengmenu", name: "Projectivy Launcher" },
];

/// Friendly name from `COMMON_TV_APPS`, or `null` when unknown.
export function commonAppName(pkg: string): string | null {
  const clean = pkg.trim();
  const match = COMMON_TV_APPS.find((app) => app.package === clean);
  return match?.name ?? null;
}

/// Validates an Android package identifier suitable for launching or pinning.
export function isValidPackageId(pkg: string): boolean {
  return PACKAGE.test(pkg.trim());
}

/// The parts of a `list_launchable_apps` row this needs.
export interface LaunchableRow {
  package: string;
  name: string | null;
}

/// What a row is called on screen: its name, or its package id when no list
/// knows it. Never a logo or other artwork.
export function appLabel(app: LaunchableRow): string {
  return app.name?.trim() || app.package;
}

/// Case-insensitive match on the name and the package id.
export function filterApps<T extends LaunchableRow>(apps: readonly T[], query: string): T[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...apps];
  return apps.filter((a) => appLabel(a).toLowerCase().includes(q) || a.package.toLowerCase().includes(q));
}

const STORAGE_KEY = "atvopt.remotePins";

/// The key a TV's pins are filed under: its verified hardware id, never its
/// address, because whatever answers there later may be another TV. A TV
/// with no readable id has no key; its pins last only while the screen is open.
function idKey(hardwareId: string | null | undefined): string | null {
  const id = hardwareId?.trim();
  return id && id.toLowerCase() !== "unknown" ? id : null;
}

const PACKAGE = /^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$/;

function readAll(storage: Storage): Record<string, string[]> {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(STORAGE_KEY) ?? "{}");
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const out: Record<string, string[]> = {};
    for (const [id, pins] of Object.entries(parsed as Record<string, unknown>)) {
      if (!Array.isArray(pins)) continue;
      const clean = [...new Set(pins.filter((p): p is string => typeof p === "string" && PACKAGE.test(p)))];
      if (clean.length) out[id] = clean.slice(0, MAX_PINS);
    }
    return out;
  } catch {
    return {};
  }
}

export function pinnedApps(storage: Storage, hardwareId: string | null | undefined): string[] {
  const key = idKey(hardwareId);
  return key ? (readAll(storage)[key] ?? []) : [];
}

export type PinResult = {
  /// The pins after the change, in the order they were pinned.
  pins: string[];
  /// False when the TV has no id or storage refused the write: the change
  /// holds for the open screen only.
  saved: boolean;
  /// Set when the pin was refused because the TV already has `MAX_PINS`.
  full?: true;
};

/// Pins or unpins `pkg` for this TV, starting from `current` (what the screen
/// shows). Pinning past `MAX_PINS` is refused: `pins` comes back unchanged.
export function togglePin(
  storage: Storage,
  hardwareId: string | null | undefined,
  current: readonly string[],
  pkg: string,
): PinResult {
  if (!PACKAGE.test(pkg)) return { pins: [...current], saved: false };
  const pinned = current.includes(pkg);
  if (!pinned && current.length >= MAX_PINS) return { pins: [...current], saved: false, full: true };
  const pins = pinned ? current.filter((p) => p !== pkg) : [...current, pkg];
  const key = idKey(hardwareId);
  if (!key) return { pins, saved: false };
  const all = readAll(storage);
  if (pins.length) all[key] = pins;
  else delete all[key];
  try {
    storage.setItem(STORAGE_KEY, JSON.stringify(all));
    return { pins, saved: true };
  } catch {
    return { pins, saved: false };
  }
}

/// Merge pins saved under a Remote v2 fingerprint (`r2:<fp>`) into a newly
/// verified ADB hardware ID (`toId`), keeping `toId`'s existing order first,
/// deduplicating, and capping at `MAX_PINS`. Removes `fromId` after migrating.
export function migratePins(
  storage: Storage,
  fromId: string | null | undefined,
  toId: string | null | undefined,
): string[] {
  const fromKey = idKey(fromId);
  const toKey = idKey(toId);
  if (!toKey) return [];
  const all = readAll(storage);
  const existing = all[toKey] ?? [];
  if (!fromKey || fromKey === toKey) return existing;
  const source = all[fromKey];
  if (!source?.length) return existing;
  const merged = [...new Set([...existing, ...source])].slice(0, MAX_PINS);
  all[toKey] = merged;
  delete all[fromKey];
  try {
    storage.setItem(STORAGE_KEY, JSON.stringify(all));
  } catch {
    // Storage unavailable; return merged view without throwing.
  }
  return merged;
}
