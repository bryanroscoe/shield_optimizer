import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { normalizeHardwareId } from "./identity";
import { clearRemoteLaunchModeIfMatches, setRemoteAuto } from "./launchMode";
import { NETWORK_CHANGED_EVENT } from "./networkWatch";
import type { RemoteTarget } from "./remoteRoute";
import type {
  Remote2ConnectResult,
  Remote2Id,
  Remote2SavedTv,
  Remote2Status,
} from "./remote2Types";

const IDLE_STATUS: Remote2Status = {
  tvId: null,
  generation: 0,
  liveness: "idle",
  power: "unknown",
  volume: null,
  textField: null,
  currentApp: null,
  lastError: null,
};

function targetsEqual(a: RemoteTarget, b: RemoteTarget): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "remote2" && b.kind === "remote2") return a.id === b.id;
  return true;
}

class Remote2 {
  saved = $state<Remote2SavedTv[]>([]);
  activeId = $state<Remote2Id | null>(null);
  target = $state<RemoteTarget>({ kind: "none" });
  status = $state<Remote2Status>({ ...IDLE_STATUS });
  epoch = $state(0);
  loaded = $state(false);
  removedNote = $state("");
  droppedAfterLive = $state(false);
  pendingPairTarget = $state<{ host: string; port?: number; name?: string | null } | null>(null);

  private currentGen = Math.max(1, Date.now() * 1000);
  private checkedLinks = new Set<string>();

  setPendingPairTarget(target: { host: string; port?: number; name?: string | null } | null): void {
    this.pendingPairTarget = target;
  }

  consumePendingPairTarget(): { host: string; port?: number; name?: string | null } | null {
    const next = this.pendingPairTarget;
    this.pendingPairTarget = null;
    return next;
  }

  get active(): Remote2SavedTv | null {
    if (!this.activeId) return null;
    return this.saved.find((t) => t.id === this.activeId) ?? null;
  }

  get live(): boolean {
    return (
      this.activeId !== null &&
      this.status.liveness === "live" &&
      this.status.tvId === this.activeId
    );
  }

  private nextGeneration(): number {
    this.currentGen = Math.max(this.currentGen + 1, Date.now() * 1000);
    return this.currentGen;
  }

  setTarget(next: RemoteTarget): void {
    const targetChanged = !targetsEqual(this.target, next);
    this.target = next;
    if (next.kind === "remote2") {
      if (this.activeId !== next.id || targetChanged) {
        this.activeId = next.id;
        this.epoch += 1;
      }
    } else if (next.kind === "adb") {
      if (this.activeId !== null || targetChanged) {
        this.epoch += 1;
      }
    } else if (targetChanged) {
      this.activeId = null;
      this.epoch += 1;
    }
  }

  private mergeSaved(tv: Remote2SavedTv): void {
    const idx = this.saved.findIndex((item) => item.id === tv.id);
    if (idx >= 0) {
      if (JSON.stringify(this.saved[idx]) === JSON.stringify(tv)) return;
      const next = [...this.saved];
      next[idx] = tv;
      this.saved = next;
    } else {
      this.saved = [tv, ...this.saved];
    }
  }

  async load(): Promise<Remote2SavedTv[]> {
    try {
      const list = await api.remote2ListSaved();
      this.saved = Array.isArray(list) ? list : [];
      this.loaded = true;
      return this.saved;
    } catch {
      this.loaded = true;
      return this.saved;
    }
  }

  async activate(
    id: Remote2Id,
    opts?: { hostHint?: string; asTarget?: boolean },
  ): Promise<Remote2ConnectResult> {
    if (opts?.asTarget !== false) {
      this.setTarget({ kind: "remote2", id });
    } else if (this.activeId !== id) {
      this.activeId = id;
      this.epoch += 1;
    }

    const gen = this.nextGeneration();
    this.droppedAfterLive = false;
    this.status = {
      ...IDLE_STATUS,
      tvId: id,
      generation: gen,
      liveness: "connecting",
      lastError: null,
    };

    try {
      const result = await api.remote2Connect(id, gen, opts?.hostHint);
      if (gen !== this.currentGen || this.activeId !== id) {
        return result;
      }
      if (result.tv) {
        this.mergeSaved(result.tv);
      }
      if (result.ok) {
        try {
          const fresh = await api.remote2Status();
          if (gen === this.currentGen && fresh && typeof fresh.liveness === "string" && fresh.tvId === id) {
            this.status = fresh;
          }
        } catch {
          this.status = {
            ...this.status,
            liveness: "live",
            lastError: null,
          };
        }
      } else {
        this.status = {
          ...IDLE_STATUS,
          tvId: id,
          generation: gen,
          liveness: result.code === "NOT_PAIRED" ? "idle" : "lost",
          lastError: result.message,
        };
      }
      return result;
    } catch (e) {
      const message = String(e);
      if (gen === this.currentGen && this.activeId === id) {
        this.status = {
          ...IDLE_STATUS,
          tvId: id,
          generation: gen,
          liveness: "lost",
          lastError: message,
        };
      }
      return { ok: false, code: "LOST", message, tv: this.active };
    }
  }

  async refreshStatus(): Promise<Remote2Status | null> {
    const id = this.activeId;
    const gen = this.currentGen;
    if (!id) return null;
    const fresh = await api.remote2Status().catch(() => null);
    if (this.activeId !== id || this.currentGen !== gen) return null;
    if (fresh && typeof fresh === "object" && fresh.tvId === id && fresh.generation === gen) {
      if (fresh.liveness === "live" || fresh.liveness === "connecting") {
        this.droppedAfterLive = false;
      }
      this.status = fresh;
      return fresh;
    }
    if (this.status.liveness === "live" && fresh !== null) {
      this.status = {
        ...IDLE_STATUS,
        tvId: id,
        generation: gen,
        liveness: "lost",
      };
      return this.status;
    }
    return fresh;
  }

  async resume(): Promise<void> {
    const id = this.activeId;
    const gen = this.currentGen;
    if (!id || this.status.liveness === "connecting") return;
    const fresh = await this.refreshStatus();
    if (this.activeId !== id || this.currentGen !== gen) return;
    if (fresh?.tvId === id && fresh.generation === gen && fresh.liveness === "live") {
      return;
    }
    await this.activate(id, { asTarget: false });
  }

  async deactivate(explicit: boolean): Promise<void> {
    if (explicit) {
      setRemoteAuto(false);
    }
    const gen = this.currentGen;
    this.nextGeneration();
    const hadActive = this.activeId !== null || this.target.kind === "remote2";
    this.activeId = null;
    if (this.target.kind === "remote2") {
      this.target = { kind: "none" };
    }
    if (hadActive) this.epoch += 1;
    this.droppedAfterLive = false;
    this.status = { ...IDLE_STATUS };
    await api.remote2Disconnect(gen).catch(() => {});
  }

  async rename(id: Remote2Id, name: string): Promise<Remote2SavedTv> {
    const updated = await api.remote2Rename(id, name);
    this.mergeSaved(updated);
    return updated;
  }

  async forget(id: Remote2Id): Promise<void> {
    await api.remote2Forget(id);
    this.saved = this.saved.filter((item) => item.id !== id);
    clearRemoteLaunchModeIfMatches(id);
    if (this.activeId === id) {
      this.activeId = null;
      this.droppedAfterLive = false;
      this.status = { ...IDLE_STATUS };
      if (this.target.kind === "remote2") {
        this.target = { kind: "none" };
      }
      this.epoch += 1;
    }
  }

  async verifyAdbLink(
    id: Remote2Id,
    serial: string,
  ): Promise<Awaited<ReturnType<typeof api.remote2VerifyAdbLink>>> {
    const res = await api.remote2VerifyAdbLink(id, serial);
    if (res.tv) this.mergeSaved(res.tv);
    return res;
  }

  async maybeVerifyAdbLink(
    id: Remote2Id,
    serial: string,
    hardwareId: string | null | undefined,
    sessionGeneration = 0,
  ): Promise<void> {
    const hw = normalizeHardwareId(hardwareId);
    if (!hw || !serial) return;
    const existing = this.saved.find((t) => t.id === id);
    if (normalizeHardwareId(existing?.adbLink?.hardwareId) === hw) return;
    const key = `${id}:${hw}:${sessionGeneration}`;
    if (this.checkedLinks.has(key)) return;
    this.checkedLinks.add(key);
    try {
      const res = await api.remote2VerifyAdbLink(id, serial);
      if (res.tv) this.mergeSaved(res.tv);
    } catch {
      // Background probe failure never interrupts ADB usage.
    }
  }

  attach(): () => void {
    let stopState: (() => void) | null = null;
    let stopNetwork: (() => void) | null = null;
    let unmounted = false;

    const onVisibility = () => {
      if (typeof document !== "undefined" && document.visibilityState === "visible") {
        void this.resume();
      }
    };
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibility);
    }

    const hasEvents =
      typeof window !== "undefined" && "__TAURI_EVENT_PLUGIN_INTERNALS__" in window;
    if (hasEvents) {
      listen<Remote2Status>("remote2-state", (event) => {
        const next = event.payload;
        if (!next || next.generation !== this.currentGen) return;
        const wasLive = this.status.liveness === "live";
        if (wasLive && next.liveness === "lost") {
          this.droppedAfterLive = true;
        } else if (next.liveness === "live" || next.liveness === "connecting") {
          this.droppedAfterLive = false;
        }
        this.status = next;
      })
        .then((stop) => (unmounted ? stop() : (stopState = stop)))
        .catch(() => {});

      listen(NETWORK_CHANGED_EVENT, () => {
        if (typeof document !== "undefined" && document.visibilityState === "visible") {
          void this.resume();
        }
      })
        .then((stop) => (unmounted ? stop() : (stopNetwork = stop)))
        .catch(() => {});
    }

    return () => {
      unmounted = true;
      stopState?.();
      stopNetwork?.();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibility);
      }
    };
  }
}

export const remote2 = new Remote2();
