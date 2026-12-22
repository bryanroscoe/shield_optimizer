// Bundled "What's new" release notes and first-open-after-update arrival rule.
//
// Reads the plain-text Play Store release notes from `store-listing/whats-new/*.txt`
// at build time via `import.meta.glob`, so the sheet works offline and stays in
// sync with every shipped Android release without maintaining a second copy.

export interface WhatsNewSection {
  heading: string | null;
  items: string[];
}

export interface WhatsNewRelease {
  version: string;
  sections: WhatsNewSection[];
}

export type WhatsNewArrivalDecision =
  | { show: true; record: null }
  | { show: false; record: string | null };

export const WHATS_NEW_SEEN_KEY = "atv.whatsNewSeen.v1";

interface ParsedSemver {
  major: number;
  minor: number;
  patch: number;
  prerelease: string[];
}

function parseSemver(raw: string): ParsedSemver | null {
  const cleaned = raw.trim().replace(/^v/i, "").split("+", 1)[0];
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(cleaned);
  if (!match) return null;
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    prerelease: match[4] ? match[4].split(".") : [],
  };
}

/// Compare two semver strings numerically. Returns > 0 if `a > b`, < 0 if `a < b`, 0 if equal.
export function compareSemver(a: string, b: string): number {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return a.localeCompare(b, undefined, { numeric: true });
  if (pa.major !== pb.major) return pa.major - pb.major;
  if (pa.minor !== pb.minor) return pa.minor - pb.minor;
  if (pa.patch !== pb.patch) return pa.patch - pb.patch;
  if (pa.prerelease.length === 0 && pb.prerelease.length === 0) return 0;
  if (pa.prerelease.length === 0) return 1;
  if (pb.prerelease.length === 0) return -1;
  const len = Math.max(pa.prerelease.length, pb.prerelease.length);
  for (let i = 0; i < len; i += 1) {
    const ai = pa.prerelease[i];
    const bi = pb.prerelease[i];
    if (ai === undefined) return -1;
    if (bi === undefined) return 1;
    const aNum = /^\d+$/.test(ai);
    const bNum = /^\d+$/.test(bi);
    if (aNum && bNum) {
      const diff = Number(ai) - Number(bi);
      if (diff !== 0) return diff;
    } else if (aNum !== bNum) {
      return aNum ? -1 : 1;
    } else if (ai !== bi) {
      return ai < bi ? -1 : 1;
    }
  }
  return 0;
}

export function isNewerVersion(running: string, seen: string): boolean {
  return compareSemver(running, seen) > 0;
}

/// Split plain prose into concise sentences without breaking on abbreviations
/// (e.g. `e.g.`, `i.e.`), version strings (`v0.1.8`), decimals (`0.5×`), or quotes.
function splitSentences(text: string): string[] {
  const protectedText = text
    .replace(/\b(e\.g|i\.e|vs|etc)\./gi, (m) => m.replaceAll(".", "\u0000"))
    .replace(/\b(v?\d+)\.(\d+)/gi, "$1\u0000$2");
  const out: string[] = [];
  let buf = "";
  for (let i = 0; i < protectedText.length; i += 1) {
    const ch = protectedText[i];
    buf += ch;
    if (ch === "." || ch === "!" || ch === "?") {
      const next = protectedText[i + 1];
      const after = protectedText[i + 2];
      const endsSentence =
        next === undefined ||
        (next === " " && after !== undefined && /[A-Z0-9"“‘]/.test(after));
      if (endsSentence) {
        const sentence = buf.replaceAll("\u0000", ".").trim();
        if (sentence) out.push(sentence.replace(/^[a-z]/, (c) => c.toUpperCase()));
        buf = "";
      }
    }
  }
  const rest = buf.replaceAll("\u0000", ".").trim();
  if (rest) out.push(rest.replace(/^[a-z]/, (c) => c.toUpperCase()));
  return out;
}

function splitSemicolonClauses(text: string): string[] {
  return text
    .split(/\s*;\s+/)
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => part[0].toUpperCase() + part.slice(1));
}

/// Parse Play's plain-text `whats-new/<version>.txt` notes into sections and bullets.
export function parseWhatsNewText(raw: string): WhatsNewSection[] {
  const paragraphs = raw
    .replace(/\r\n?/g, "\n")
    .split(/\n{2,}/)
    .map((p) => p.replace(/\s+/g, " ").trim())
    .filter(Boolean);

  const sections: WhatsNewSection[] = [];
  for (const para of paragraphs) {
    const labeled = /^(New|Fixes|Fixed|Changed|Improved):\s*(.+)$/i.exec(para);
    if (labeled) {
      const heading = labeled[1][0].toUpperCase() + labeled[1].slice(1).toLowerCase();
      const body = labeled[2].trim();
      const items =
        heading === "Fixes" || heading === "Fixed"
          ? splitSemicolonClauses(body)
          : splitSentences(body);
      sections.push({ heading, items: items.length > 0 ? items : [body] });
    } else {
      const items = splitSentences(para);
      sections.push({ heading: null, items: items.length > 0 ? items : [para] });
    }
  }
  return sections;
}

/// Pure arrival rule mirroring desktop's `decideArrival`:
/// - Nothing recorded (`seenVersion === null`): a brand-new install isn't greeted
///   with "What's new", but a phone already used with a TV has updated from a
///   version that didn't record one, so it is.
/// - Same version or downgrade: say nothing.
/// - Upgrade without bundled notes for `running`: advance the mark silently.
/// - Upgrade with notes: show the pop-up and record `running` only once dismissed.
export function decideWhatsNewArrival(input: {
  running: string;
  seenVersion: string | null;
  hasNotes: boolean;
  usedBefore: boolean;
}): WhatsNewArrivalDecision {
  const { running, seenVersion, hasNotes, usedBefore } = input;
  if (seenVersion === null && !usedBefore) return { show: false, record: running };
  if (seenVersion !== null && !isNewerVersion(running, seenVersion)) return { show: false, record: null };
  if (!hasNotes) return { show: false, record: running };
  return { show: true, record: null };
}

/// Load all bundled release notes sorted newest-first.
export function loadBundledReleases(sources: Record<string, string>): WhatsNewRelease[] {
  const releases: WhatsNewRelease[] = [];
  for (const [path, text] of Object.entries(sources)) {
    const match = /\/([^/]+)\.txt$/.exec(path);
    if (!match) continue;
    const version = match[1].trim();
    const sections = parseWhatsNewText(text);
    if (sections.length === 0) continue;
    releases.push({ version, sections });
  }
  return releases.sort((a, b) => compareSemver(b.version, a.version));
}

export function readWhatsNewSeen(): string | null {
  try {
    const value = localStorage.getItem(WHATS_NEW_SEEN_KEY)?.trim();
    return value ? value : null;
  } catch {
    return null;
  }
}

export function writeWhatsNewSeen(version: string): void {
  try {
    localStorage.setItem(WHATS_NEW_SEEN_KEY, version.trim());
  } catch {
    // Storage unavailable; non-fatal.
  }
}
