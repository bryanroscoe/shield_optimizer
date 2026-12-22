// What the phone's networks say about reaching a TV on the local network, from
// the atv-adb plugin's all-networks watch (PhoneNetworkWatcher.kt). Setup screens
// warn only on `cellular_only`; post-failure banners can also hint when the phone
// is offline or when Wi-Fi's local subnet differs from the TV's last known IP.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";

/// Matches PHONE_NETWORK_EVENT in tauri-plugin-atv-adb/src/lib.rs.
export const PHONE_NETWORK_EVENT = "phone-network";

export type PhoneNetworkState = "cellular_only" | "local" | "other" | "offline" | "unknown";

export type NetworkHintKind = "offline" | "cellular_only" | "different_network";

export interface NetworkHint {
  kind: NetworkHintKind;
  message: string;
}

const STATES: readonly PhoneNetworkState[] = ["cellular_only", "local", "other", "offline", "unknown"];

export function parsePhoneNetwork(value: unknown): PhoneNetworkState {
  return STATES.includes(value as PhoneNetworkState) ? (value as PhoneNetworkState) : "unknown";
}

export function parseLocalSubnets(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const out: string[] = [];
  for (const item of value) {
    if (typeof item !== "string") continue;
    const trimmed = item.trim();
    if (trimmed && !out.includes(trimmed)) out.push(trimmed);
  }
  return out;
}

type ParsedIp = { family: 4 | 6; bytes: number[] };

function parseIpv4Bytes(raw: string): number[] | null {
  const parts = raw.split(".");
  if (parts.length !== 4) return null;
  const bytes: number[] = [];
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n < 0 || n > 255) return null;
    bytes.push(n);
  }
  return bytes;
}

function parseIpv6Bytes(raw: string): number[] | null {
  const lower = raw.toLowerCase();
  const halves = lower.split("::");
  if (halves.length > 2) return null;

  const parseSide = (side: string, allowIpv4Tail: boolean): number[] | null => {
    if (!side) return [];
    const tokens = side.split(":");
    const words: number[] = [];
    for (let i = 0; i < tokens.length; i++) {
      const token = tokens[i];
      if (allowIpv4Tail && i === tokens.length - 1 && token.includes(".")) {
        const v4 = parseIpv4Bytes(token);
        if (!v4) return null;
        words.push((v4[0] << 8) | v4[1], (v4[2] << 8) | v4[3]);
      } else {
        if (!/^[0-9a-f]{1,4}$/.test(token)) return null;
        words.push(parseInt(token, 16));
      }
    }
    return words;
  };

  let words: number[];
  if (halves.length === 1) {
    const parsed = parseSide(halves[0], true);
    if (!parsed || parsed.length !== 8) return null;
    words = parsed;
  } else {
    const left = parseSide(halves[0], false);
    const right = parseSide(halves[1], true);
    if (!left || !right || left.length + right.length >= 8) return null;
    words = [...left, ...new Array(8 - left.length - right.length).fill(0), ...right];
  }

  const bytes: number[] = [];
  for (const w of words) {
    bytes.push((w >> 8) & 0xff, w & 0xff);
  }
  return bytes;
}

function isUnusableIpv4(v4: number[]): boolean {
  const isLinkLocal = v4[0] === 169 && v4[1] === 254;
  return v4[0] === 127 || isLinkLocal || v4.every((b) => b === 0);
}

function parseIpLiteral(raw: string, rejectLoopbackAndLinkLocal: boolean): ParsedIp | null {
  let host = raw.trim();
  if (!host) return null;
  if (host.startsWith("[") && host.endsWith("]")) {
    host = host.slice(1, -1);
  }
  const scopeIdx = host.indexOf("%");
  if (scopeIdx >= 0) host = host.slice(0, scopeIdx);

  if (host.includes(".")) {
    const v4 = parseIpv4Bytes(host);
    if (v4) {
      if (rejectLoopbackAndLinkLocal && isUnusableIpv4(v4)) return null;
      return { family: 4, bytes: v4 };
    }
  }
  if (!host.includes(":")) return null;
  const v6 = parseIpv6Bytes(host);
  if (!v6) return null;

  // Unwrap IPv4-mapped IPv6 (`::ffff:192.168.1.50`) so it compares against IPv4 subnets.
  const isV4Mapped =
    v6.slice(0, 10).every((b) => b === 0) && v6[10] === 0xff && v6[11] === 0xff;
  if (isV4Mapped) {
    const v4 = v6.slice(12);
    if (rejectLoopbackAndLinkLocal && isUnusableIpv4(v4)) return null;
    return { family: 4, bytes: v4 };
  }

  if (rejectLoopbackAndLinkLocal) {
    const isZero = v6.every((b) => b === 0);
    const isLoopback = v6.slice(0, 15).every((b) => b === 0) && v6[15] === 1;
    const isLinkLocal = v6[0] === 0xfe && (v6[1] & 0xc0) === 0x80;
    if (isZero || isLoopback || isLinkLocal) return null;
  }
  return { family: 6, bytes: v6 };
}

function parseCidr(raw: string): { family: 4 | 6; bytes: number[]; prefix: number } | null {
  const parts = raw.trim().split("/");
  if (parts.length !== 2 || !/^\d{1,3}$/.test(parts[1])) return null;
  const prefix = Number(parts[1]);
  const ip = parseIpLiteral(parts[0], true);
  if (!ip) return null;
  if (ip.family === 4 && (prefix < 1 || prefix > 31)) return null;
  if (ip.family === 6 && (prefix < 1 || prefix > 127)) return null;
  return { family: ip.family, bytes: ip.bytes, prefix };
}

function ipInCidr(ip: ParsedIp, cidr: { family: 4 | 6; bytes: number[]; prefix: number }): boolean {
  if (ip.family !== cidr.family) return false;
  const fullBytes = Math.floor(cidr.prefix / 8);
  for (let i = 0; i < fullBytes; i++) {
    if (ip.bytes[i] !== cidr.bytes[i]) return false;
  }
  const rem = cidr.prefix % 8;
  if (rem > 0) {
    const mask = (0xff << (8 - rem)) & 0xff;
    if ((ip.bytes[fullBytes] & mask) !== (cidr.bytes[fullBytes] & mask)) return false;
  }
  return true;
}

/// True only when the phone is unambiguously on Wi-Fi/Ethernet with known local
/// subnets, `host` is a non-loopback/non-link-local IP literal, and `host` falls
/// outside every active subnet of the same IP family. Returns false whenever
/// network info is missing, a VPN/tether is active, or subnets match.
export function isDifferentNetworkHost(
  host: string | null | undefined,
  state: PhoneNetworkState,
  localSubnets: readonly string[],
): boolean {
  if (state !== "local" || !host || localSubnets.length === 0) return false;
  const ip = parseIpLiteral(host, true);
  if (!ip) return false;
  const cidrs = localSubnets
    .map(parseCidr)
    .filter((c): c is NonNullable<typeof c> => c !== null && c.family === ip.family);
  if (cidrs.length === 0) return false;
  return !cidrs.some((cidr) => ipInCidr(ip, cidr));
}

/// Post-failure hint explaining why a TV at `host` couldn't be reached.
/// Never blocks connecting; only shown after a connect attempt has failed.
export function networkHintForHost(
  host: string | null | undefined,
  state: PhoneNetworkState,
  localSubnets: readonly string[],
): NetworkHint | null {
  if (state === "offline") {
    return {
      kind: "offline",
      message: "Your phone is offline. Connect to the TV's Wi-Fi.",
    };
  }
  if (state === "cellular_only") {
    return {
      kind: "cellular_only",
      message: "Your phone is using mobile data only. Join the TV's Wi-Fi.",
    };
  }
  if (isDifferentNetworkHost(host, state, localSubnets)) {
    return {
      kind: "different_network",
      message: "The TV's last address isn't on your phone's current network. Check that both are on the same one.",
    };
  }
  return null;
}

/// A Wi-Fi handover passes through mobile data alone for a moment, so a
/// cellular-only report waits this long before the warning shows. Leaving it is
/// shown at once, and what was known before it is dropped at once.
export const CELLULAR_SETTLE_MS = 2_000;

/// While the warning is up, or the state is unknown, read again this often: a
/// hotspot or tether started or stopped from the notification shade fires no
/// network callback and doesn't hide the app. Starting one turns the warning
/// off (unknown); stopping it can leave mobile data alone again.
export const CELLULAR_RECHECK_MS = 10_000;

class PhoneNetworkStore {
  state = $state<PhoneNetworkState>("unknown");
  localSubnets = $state<string[]>([]);
  private settle: ReturnType<typeof setTimeout> | undefined;
  private generation = 0;

  get cellularOnly(): boolean {
    return this.state === "cellular_only";
  }

  get offline(): boolean {
    return this.state === "offline";
  }

  hintForHost(host: string | null | undefined): NetworkHint | null {
    return networkHintForHost(host, this.state, this.localSubnets);
  }

  /// A change pushed by the watcher. Accepts `(state, localSubnets?)` or a
  /// payload object `{ state, localSubnets }`.
  report(value: unknown, localSubnets?: unknown): void {
    this.generation++;
    if (value && typeof value === "object" && "state" in value) {
      const payload = value as { state?: unknown; localSubnets?: unknown };
      this.apply(parsePhoneNetwork(payload.state), parseLocalSubnets(payload.localSubnets));
      return;
    }
    this.apply(parsePhoneNetwork(value), parseLocalSubnets(localSubnets));
  }

  private apply(next: PhoneNetworkState, subnets: string[]): void {
    clearTimeout(this.settle);
    this.settle = undefined;
    if (next === "cellular_only" && this.state !== "cellular_only") {
      this.state = "unknown";
      this.localSubnets = [];
      this.settle = setTimeout(() => {
        this.settle = undefined;
        this.state = next;
      }, CELLULAR_SETTLE_MS);
    } else {
      this.state = next;
      this.localSubnets = next === "local" ? subnets : [];
    }
  }

  /// A fresh read (launch, resume, a setup screen opening). A hotspot or tether
  /// can start without a network callback, so the watcher alone isn't enough.
  async refresh(): Promise<void> {
    const generation = ++this.generation;
    let next: PhoneNetworkState = "unknown";
    let subnets: string[] = [];
    try {
      const res = await api.phoneNetwork();
      next = parsePhoneNetwork(res?.state);
      subnets = parseLocalSubnets(res?.localSubnets);
    } catch {
      // Unreadable claims nothing.
    }
    if (generation !== this.generation) return;
    // A read taken mid-handover may land on mobile data alone too: let a settle
    // that is already running finish instead of starting it over.
    if (next === "cellular_only" && this.settle !== undefined) return;
    this.apply(next, subnets);
  }

  /// While a lost-connection banner is up: a hotspot or tether started then can
  /// make its subnet hint wrong without any callback, so keep reading.
  watchDuringLoss(): () => void {
    void this.refresh();
    const recheck = setInterval(() => {
      if (document.visibilityState === "visible") void this.refresh();
    }, CELLULAR_RECHECK_MS);
    return () => clearInterval(recheck);
  }

  /// Called once from App: read now, on every return to the app, and on each push.
  attach(): () => void {
    void this.refresh();
    const onVisible = () => {
      if (document.visibilityState === "visible") void this.refresh();
    };
    document.addEventListener("visibilitychange", onVisible);
    const recheck = setInterval(() => {
      const unsettled = this.state === "cellular_only" || this.state === "unknown";
      if (unsettled && document.visibilityState === "visible") void this.refresh();
    }, CELLULAR_RECHECK_MS);
    let stop: (() => void) | null = null;
    let detached = false;
    if ("__TAURI_EVENT_PLUGIN_INTERNALS__" in window) {
      listen<{ state?: unknown; localSubnets?: unknown }>(PHONE_NETWORK_EVENT, (event) =>
        this.report(event.payload?.state, event.payload?.localSubnets),
      )
        .then((unlisten) => (detached ? unlisten() : (stop = unlisten)))
        .catch(() => {});
    }
    return () => {
      detached = true;
      clearInterval(recheck);
      stop?.();
      clearTimeout(this.settle);
      this.settle = undefined;
      document.removeEventListener("visibilitychange", onVisible);
    };
  }
}

export const phoneNetwork = new PhoneNetworkStore();
