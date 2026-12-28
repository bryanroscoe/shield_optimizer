import { setFullLaunchMode } from "./launchMode";
import { preferences } from "./preferences.svelte";
import { remote2 } from "./remote2.svelte";
import { linkedAdb } from "./remoteRoute";
import { session } from "./session.svelte";

/// Point the Remote at the TV the person just connected over ADB. A live Remote v2 session to the
/// same verified TV is kept. Otherwise a leftover "Remote only" choice would leave the Remote
/// offline, so it goes back to Auto. The next launch then opens this TV, not an earlier Wi-Fi remote.
export function targetConnectedAdbTv(): void {
  const keepsLiveLinkedRemote =
    remote2.target.kind === "remote2" &&
    remote2.live &&
    linkedAdb(
      remote2.target,
      {
        isConnected: session.isConnected,
        liveness: session.liveness,
        serial: session.serial,
        generation: session.generation,
        hardwareId: session.connectedDevice?.properties?.serial_number,
      },
      remote2.saved,
    );
  if (keepsLiveLinkedRemote) return;
  remote2.setTarget({ kind: "adb" });
  setFullLaunchMode();
  if (preferences.remoteTransportPref === "remote2") preferences.setRemoteTransportPref("auto");
}
