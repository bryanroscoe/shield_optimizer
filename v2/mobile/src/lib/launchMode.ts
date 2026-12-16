import type { Remote2Id, Remote2LaunchTarget } from "./remote2Types";

export const LAUNCH_MODE_KEY = "atv.launch.v1";

export interface LaunchModeState {
  mode: "remote" | "full";
  remote?: {
    id: Remote2Id;
    name: string;
  };
  remoteAuto: boolean;
}

export type BootScreen = "remote" | "onboarding";

export function readLaunchMode(): LaunchModeState | null {
  try {
    const raw = localStorage.getItem(LAUNCH_MODE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<LaunchModeState> | null;
    if (!parsed || (parsed.mode !== "remote" && parsed.mode !== "full")) return null;
    const remote =
      parsed.remote &&
      typeof parsed.remote.id === "string" &&
      parsed.remote.id.startsWith("r2:") &&
      typeof parsed.remote.name === "string"
        ? { id: parsed.remote.id as Remote2Id, name: parsed.remote.name }
        : undefined;
    return {
      mode: parsed.mode,
      ...(remote ? { remote } : {}),
      remoteAuto: parsed.remoteAuto === true,
    };
  } catch {
    return null;
  }
}

export function writeLaunchMode(state: LaunchModeState): void {
  try {
    localStorage.setItem(LAUNCH_MODE_KEY, JSON.stringify(state));
  } catch {
    // Storage unavailable (e.g. private browsing / tests without DOM storage).
  }
}

export function setRemoteLaunchMode(id: Remote2Id, name: string, remoteAuto = true): void {
  writeLaunchMode({
    mode: "remote",
    remote: { id, name },
    remoteAuto,
  });
}

export function setRemoteAuto(remoteAuto: boolean): void {
  const prev = readLaunchMode();
  writeLaunchMode({
    mode: remoteAuto && prev?.remote ? "remote" : prev?.mode ?? "full",
    ...(prev?.remote ? { remote: prev.remote } : {}),
    remoteAuto,
  });
}

export function setFullLaunchMode(): void {
  const prev = readLaunchMode();
  writeLaunchMode({
    mode: "full",
    ...(prev?.remote ? { remote: prev.remote } : {}),
    remoteAuto: false,
  });
}

export function clearRemoteLaunchModeIfMatches(id: Remote2Id): void {
  const prev = readLaunchMode();
  if (!prev || prev.remote?.id !== id) return;
  writeLaunchMode({
    mode: "full",
    remoteAuto: false,
  });
}

/// Pure first-frame boot stack computation. Runs synchronously before mount so
/// returning Remote-only users never flash Onboarding.
export function bootStack(
  read: () => LaunchModeState | null = readLaunchMode,
  launchTarget: Remote2LaunchTarget | null = null,
): [BootScreen] {
  if (launchTarget?.mode === "remote") {
    return ["remote"];
  }
  if (launchTarget?.mode === "full") {
    return ["onboarding"];
  }
  const saved = read();
  if (saved?.mode === "remote" && saved.remoteAuto && saved.remote) {
    return ["remote"];
  }
  return ["onboarding"];
}
