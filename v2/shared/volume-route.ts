/// Whether the Remote's volume keys can reach the TV or receiver (core `engine::volume_route`).
export interface VolumeRoute {
  /// A streamer that reported HDMI-CEC volume control off. False when unknown.
  cec_volume_off: boolean;
  /// The Shield's volume control setup is installed.
  shield_setup: boolean;
}

export const RECHECK_MS = 5000;

/// Read one connection's volume route and report it only while it blocks volume; null
/// otherwise, and when the TV can't be read. While it blocks, it is read again so the
/// note clears once the setting is switched on the TV. The caller stops this and starts
/// another when the TV or connection changes: an answer that arrives after stop is dropped.
export function watchVolumeRoute(
  read: () => Promise<VolumeRoute | null>,
  show: (blocked: VolumeRoute | null) => void,
): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function check() {
    if (document.hidden) {
      timer = setTimeout(check, RECHECK_MS);
      return;
    }
    let route: VolumeRoute | null = null;
    try {
      route = await read();
    } catch {
      // Unreadable means unknown, and unknown claims nothing.
    }
    if (stopped) return;
    const blocked = route?.cec_volume_off === true ? route : null;
    show(blocked);
    if (blocked) timer = setTimeout(check, RECHECK_MS);
  }
  void check();
  return () => {
    stopped = true;
    clearTimeout(timer);
    show(null);
  };
}
