export type Remote2Id = `r2:${string}`;

export interface Remote2Identity {
  id: Remote2Id;
  short: string;
}

export interface Remote2DiscoveredTv {
  advertisedName: string | null;
  host: string;
  port: number;
  /// Verified TLS SPKI probe identity; null when unreadable.
  identity: Remote2Identity | null;
  /// Present ONLY when verified SPKI matches a saved TV pin.
  savedId: Remote2Id | null;
}

export interface Remote2Discovery {
  tvs: Remote2DiscoveredTv[];
  error: string | null;
}

export interface Remote2AdbLink {
  hardwareId: string;
  verifiedAt: string;
  method?: string;
}

export interface Remote2SavedTv {
  id: Remote2Id;
  short: string;
  name: string;
  lastHost: string;
  lastPort: number;
  model: string | null;
  vendor: string | null;
  pairedAt: string;
  lastUsed: string;
  adbLink: Remote2AdbLink | null;
}

export interface Remote2PairStart {
  pairingId: string;
  identity: Remote2Identity;
  alreadySaved: boolean;
}

export type Remote2Liveness = "idle" | "connecting" | "live" | "reconnecting" | "lost";

export interface Remote2Status {
  tvId: Remote2Id | null;
  generation: number;
  liveness: Remote2Liveness;
  power: "on" | "standby" | "unknown";
  volume: { level: number; max: number; muted: boolean } | null;
  textField: { label: string | null } | null;
  currentApp: string | null;
  lastError?: string | null;
}

export interface Remote2ConnectResult {
  ok: boolean;
  code: string | null;
  message: string;
  tv: Remote2SavedTv | null;
}

export type Remote2KeyAction = "short" | "down" | "up";

export interface Remote2SendResult {
  ok: boolean;
  message: string;
  transport: "remote2";
  delivered: "written" | "not-sent" | "unknown";
}

export type Remote2LinkReason =
  | "match"
  | "different-tv"
  | "no-remote-service"
  | "adb-unavailable"
  | "unsupported";

export interface Remote2LinkResult {
  linked: boolean;
  reason: Remote2LinkReason;
  tv: Remote2SavedTv | null;
}

export interface Remote2LaunchTarget {
  mode: "remote" | "full";
  remoteId: string | null;
}

export type RemoteTransportPref = "auto" | "adb" | "remote2";
