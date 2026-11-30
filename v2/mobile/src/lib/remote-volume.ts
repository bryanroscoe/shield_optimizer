import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { hasOpenModal } from "./modal";

type VolumeKey = { owner: string; key: "volume_up" | "volume_down"; repeat: boolean };
// Serialize renewals and cleanup across screen instances. A slow bridge may have
// at most one pending renewal; Android expires its lease if JS stops responding.
let updates: Promise<unknown> = Promise.resolve();
export function startRemoteVolume(connected: () => boolean, send: (key: string, repeat: boolean) => void) {
  const owner = crypto.randomUUID();
  let stopped = false;
  let pending = false;
  let dirty = false;
  let wasEnabled = false;
  const eligible = () => !stopped && connected() && !document.hidden && document.hasFocus()
    && !hasOpenModal() && !document.activeElement?.matches("input, textarea, select, [contenteditable=true]");
  const listener = listen<VolumeKey>("remote-volume-key", ({ payload: { owner: source, key, repeat } }) => {
    if (source === owner && eligible() && (key === "volume_up" || key === "volume_down")) send(key, repeat);
  });
  function update() {
    if (pending) { dirty = true; return; }
    pending = true;
    dirty = false;
    updates = updates.catch(() => {}).then(async () => {
      await listener;
      const enabled = eligible();
      if (!enabled && !wasEnabled) return;
      await invoke("remote_volume_keys", { enabled, owner });
      wasEnabled = enabled;
    }).catch(() => { wasEnabled = false; }).finally(() => {
      pending = false;
      if (dirty && !stopped) update();
    });
  }
  const events = ["focus", "blur", "focusin", "focusout", "visibilitychange", "atv-modal-change"];
  for (const event of events) window.addEventListener(event, update, true);
  const timer = setInterval(update, 500);
  update();
  return () => {
    stopped = true;
    void listener.then(unlisten => unlisten()).catch(() => {});
    clearInterval(timer);
    for (const event of events) window.removeEventListener(event, update, true);
    // Even if a renewal is in flight, cleanup must follow it.
    updates = updates.catch(() => {}).then(() => invoke("remote_volume_keys", { enabled: false, owner })).catch(() => {});
  };
}
