import { targetConnectedAdbTv } from "./adbConnected";
import { normalizeHardwareId } from "./identity";
import { remote2 } from "./remote2.svelte";
import type { Remote2SavedTv } from "./remote2Types";
import type { Screen } from "./router.svelte";
import {
  autoConnectEnabled,
  listSavedDevices,
  savedDeviceMatchesConnection,
  setAutoConnect,
} from "./savedDevices";
import { session } from "./session.svelte";
import type { SavedDevice } from "./types";

/// Screens that read or change the TV and so can't work over the Wi-Fi remote alone.
const ADB_SCREENS: Partial<Record<Screen, string>> = {
  dashboard: "Home",
  apps: "Apps",
  tweaks: "Tweaks",
  optimize: "Optimize",
  diagnostics: "Diagnostics",
  launcher: "Launcher",
  snapshots: "Snapshots",
  files: "Files",
  sideload: "Install APK",
  logs: "Device logs",
  shell: "Shell",
};

/// The saved ADB TV proven to be this remote's TV. Matched on the verified
/// hardware id only, never on address or name.
export function savedAdbFor(tv: Remote2SavedTv | null, saved: SavedDevice[]): SavedDevice | null {
  const hw = normalizeHardwareId(tv?.adbLink?.hardwareId);
  if (!hw) return null;
  return saved.find((d) => normalizeHardwareId(d.hardwareId) === hw) ?? null;
}

class AdbGate {
  /// What the person tapped; the sheet is open while this is set.
  wanted = $state<{ name: string; screen: Screen | null } | null>(null);

  /// True while there is no ADB session, so `screen` would open empty. A lost
  /// connection keeps its session and its screens.
  blocks(screen: Screen): boolean {
    return session.connectedDevice === null && screen in ADB_SCREENS;
  }

  openFor(screen: Screen): void {
    this.wanted = { name: ADB_SCREENS[screen] ?? "This", screen };
  }

  openForFeature(name: string): void {
    this.wanted = { name, screen: null };
  }

  close(): void {
    this.wanted = null;
  }
}

export const adbGate = new AdbGate();

/// Adds ADB next to the Wi-Fi remote. For the remote's own TV nothing about the
/// remote changes: same transport choice, same launch screen. Any other TV
/// becomes the one the app works with.
///
/// A dial can outlast the sheet that started it. Resolves false, and leaves
/// Remote on whatever TV it is on by then, once `wanted` says the sheet was
/// closed or another TV was picked.
export async function connectAdbAlongside(device: SavedDevice, wanted: () => boolean): Promise<boolean> {
  const target = remote2.target;
  const current = target.kind === "remote2" ? (remote2.saved.find((t) => t.id === target.id) ?? null) : null;
  const sameTv = savedAdbFor(current, [device]) !== null;
  const epoch = remote2.epoch;
  const stillWanted = () => wanted() && remote2.epoch === epoch;
  const hardwareId = session.connectedDevice?.properties?.serial_number;
  const isSession = (d: SavedDevice) => savedDeviceMatchesConnection(d, session.host, session.connectPort, hardwareId);
  const previous = session.isConnected ? (listSavedDevices().find(isSession) ?? null) : null;
  const autoConnect = autoConnectEnabled();
  const alreadyConnected = session.isConnected && isSession(device);
  if (!alreadyConnected) {
    const res = await session.connectSaved(device, undefined, { allowWake: true });
    if (!stillWanted()) return false;
    if (!res.ok) throw new Error(res.message || `Couldn't connect to ${device.name}.`);
  }
  if (sameTv) return true;
  if (current) {
    const generation = session.generation;
    const check = await remote2.verifyAdbLink(current.id, session.serial).catch(() => null);
    if (!stillWanted() || session.generation !== generation) return false;
    if (check?.linked) return true;
    // A TV can change its remote key. Only a remote that is connected right now
    // proves its saved key is current, so only then is a mismatch another TV.
    if (check?.reason === "different-tv" && remote2.live) {
      if (!alreadyConnected) {
        await session.disconnect();
        setAutoConnect(autoConnect);
        if (previous) session.connectSaved(previous, undefined, { recovery: true }).catch(() => {});
      }
      throw new Error(`${device.name} at ${device.host} is a different TV from ${current.name}.`);
    }
  }
  targetConnectedAdbTv();
  return true;
}
