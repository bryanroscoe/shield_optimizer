import { normalizeHardwareId } from "./identity";
import type {
  Remote2Id,
  Remote2SavedTv,
  Remote2Status,
  RemoteTransportPref,
} from "./remote2Types";

export type RemoteTarget =
  | { kind: "remote2"; id: Remote2Id }
  | { kind: "adb" }
  | { kind: "none" };

export type RemoteRoute =
  | { via: "remote2"; tvId: Remote2Id; generation: number }
  | { via: "adb"; serial: string; generation: number; forceShell: boolean }
  | { via: "none"; reason: "connecting" | "lost" | "no-tv" };

export interface SessionRouteView {
  isConnected: boolean;
  liveness: "idle" | "connecting" | "live" | "reconnecting" | "lost";
  serial: string;
  generation: number;
  hardwareId: string | null | undefined;
}

export interface Remote2RouteView {
  status: Remote2Status;
  saved: Remote2SavedTv[];
}

export function linkedRemoteTv(
  target: RemoteTarget,
  session: SessionRouteView,
  saved: Remote2SavedTv[],
): Remote2SavedTv | null {
  const sessionHw = normalizeHardwareId(session.hardwareId);
  if (!sessionHw) return null;
  if (target.kind === "remote2") {
    const tv = saved.find((item) => item.id === target.id);
    if (!tv?.adbLink) return null;
    return normalizeHardwareId(tv.adbLink.hardwareId) === sessionHw ? tv : null;
  }
  if (target.kind === "adb") {
    return (
      saved.find(
        (tv) => tv.adbLink && normalizeHardwareId(tv.adbLink.hardwareId) === sessionHw,
      ) ?? null
    );
  }
  return null;
}

/// True ONLY when the active ADB session is cryptographically proven (`adbLink.hardwareId`)
/// to be the same physical TV as `target`. Never true solely from matching IP addresses.
export function linkedAdb(
  target: RemoteTarget,
  session: SessionRouteView,
  saved: Remote2SavedTv[],
): boolean {
  if (target.kind === "adb") return session.isConnected && !!session.serial;
  if (target.kind === "none") return false;
  return linkedRemoteTv(target, session, saved) !== null;
}

/// Whether ADB-backed UI features (Apps browser, Screen View, Find remote, compat toggle,
/// ADB Settings) may be shown on Remote.
export function adbFeaturesAvailable(
  target: RemoteTarget,
  session: SessionRouteView,
  saved: Remote2SavedTv[],
): boolean {
  if (!session.isConnected || !session.serial) return false;
  if (target.kind === "adb") return true;
  if (target.kind === "remote2") return linkedAdb(target, session, saved);
  return false;
}

/// Single authoritative router choosing Remote v2 vs ADB (or none) for every input.
export function routeFor(
  target: RemoteTarget,
  session: SessionRouteView,
  remote2: Remote2RouteView,
  pref: RemoteTransportPref,
  forceShell: boolean,
): RemoteRoute {
  const adbLive = session.isConnected && session.liveness === "live" && !!session.serial;
  const adbConnecting =
    session.liveness === "connecting" || session.liveness === "reconnecting";

  if (target.kind === "remote2") {
    const remoteLive =
      remote2.status.liveness === "live" && remote2.status.tvId === target.id;
    const remoteConnecting =
      remote2.status.tvId === target.id &&
      (remote2.status.liveness === "connecting" ||
        remote2.status.liveness === "reconnecting");
    const hasLinkedAdb = linkedAdb(target, session, remote2.saved);

    if (pref === "adb" && adbLive && hasLinkedAdb) {
      return {
        via: "adb",
        serial: session.serial,
        generation: session.generation,
        forceShell,
      };
    }
    if (remoteLive) {
      return {
        via: "remote2",
        tvId: target.id,
        generation: remote2.status.generation,
      };
    }
    if (pref !== "remote2" && adbLive && hasLinkedAdb) {
      return {
        via: "adb",
        serial: session.serial,
        generation: session.generation,
        forceShell,
      };
    }
    if (remoteConnecting || (pref !== "remote2" && hasLinkedAdb && adbConnecting)) {
      return { via: "none", reason: "connecting" };
    }
    return { via: "none", reason: "lost" };
  }

  if (target.kind === "adb") {
    const linked = linkedRemoteTv(target, session, remote2.saved);
    const linkedLive =
      linked !== null &&
      remote2.status.liveness === "live" &&
      remote2.status.tvId === linked.id;

    if (pref !== "adb" && linkedLive && linked) {
      return {
        via: "remote2",
        tvId: linked.id,
        generation: remote2.status.generation,
      };
    }
    // "Remote only" can't apply to a TV with no Remote pairing.
    if ((pref !== "remote2" || linked === null) && adbLive) {
      return {
        via: "adb",
        serial: session.serial,
        generation: session.generation,
        forceShell,
      };
    }
    if (pref === "remote2" && linkedLive && linked) {
      return {
        via: "remote2",
        tvId: linked.id,
        generation: remote2.status.generation,
      };
    }
    if (pref === "adb" && adbLive) {
      return {
        via: "adb",
        serial: session.serial,
        generation: session.generation,
        forceShell,
      };
    }
    if (
      adbConnecting ||
      (pref !== "adb" &&
        linked !== null &&
        remote2.status.tvId === linked.id &&
        (remote2.status.liveness === "connecting" ||
          remote2.status.liveness === "reconnecting"))
    ) {
      return { via: "none", reason: "connecting" };
    }
    return { via: "none", reason: session.isConnected ? "lost" : "no-tv" };
  }

  return { via: "none", reason: "no-tv" };
}

/// Only allow retrying over linked ADB BEFORE a write was attempted on the wire
/// (`delivered === "not-sent"`). Once a write was attempted (`"unknown"` or `"written"`),
/// never silently replay over ADB.
export function canFallbackAfterRemote2Error(
  delivered: "written" | "not-sent" | "unknown",
  target: RemoteTarget,
  session: SessionRouteView,
  saved: Remote2SavedTv[],
  pref: RemoteTransportPref,
): boolean {
  if (delivered !== "not-sent") return false;
  if (pref === "remote2") return false;
  return (
    session.isConnected &&
    session.liveness === "live" &&
    !!session.serial &&
    linkedAdb(target, session, saved)
  );
}
