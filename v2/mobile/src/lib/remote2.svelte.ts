import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { normalizeHardwareId } from "./identity";
import { clearRemoteLaunchModeIfMatches, setRemoteAuto } from "./launchMode";
import {
  NETWORK_CHANGED_EVENT,
  createNetworkProbe,
  type NetworkChangePayload,
} from "./networkWatch";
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

const STABLE_LIVE_MS = 10_000;

function targetsEqual(a: RemoteTarget, b: RemoteTarget): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "remote2" && b.kind === "remote2") return a.id === b.id;
  return true;
}

function isDocumentVisible(): boolean {
  return typeof document === "undefined" || document.visibilityState === "visible";
}

function isPermanentRemote2Error(message: string | null | undefined): boolean {
  if (!message) return false;
  return /^REMOTE2_(?:NOT_PAIRED|IDENTITY_CHANGED|UNSUPPORTED_TV)\b/.test(message.trim());
}

class Remote2 {
  saved = $state<Remote2SavedTv[]>([]);
  activeId = $state<Remote2Id | null>(null);
  target = $state<RemoteTarget>({ kind: "none" });
  status = $state<Remote2Status>({ ...IDLE_STATUS });
  epoch = $state(0);
  loaded = $state(false);
  removedNote = $state("");
  pendingPairTarget = $state<{ host: string; port?: number; name?: string | null } | null>(null);

  private currentGen = Math.max(1, Date.now() * 1000);
  private checkedLinks = new Set<string>();
  private recoveryAttempted = false;
  private pendingNetworkRetry = false;
  private liveSince = 0;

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
    opts?: { hostHint?: string; asTarget?: boolean; reconnecting?: boolean },
  ): Promise<Remote2ConnectResult> {
    if (opts?.asTarget !== false) {
      this.setTarget({ kind: "remote2", id });
    } else if (this.activeId !== id) {
      this.activeId = id;
      this.epoch += 1;
    }

    if (!opts?.reconnecting) {
      this.recoveryAttempted = false;
      this.pendingNetworkRetry = false;
    }
    this.liveSince = 0;

    const gen = this.nextGeneration();
    this.status = {
      ...IDLE_STATUS,
      tvId: id,
      generation: gen,
      liveness: opts?.reconnecting ? "reconnecting" : "connecting",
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
        this.pendingNetworkRetry = false;
        try {
          const fresh = await api.remote2Status();
          if (
            gen === this.currentGen &&
            this.activeId === id &&
            fresh &&
            typeof fresh.liveness === "string" &&
            fresh.tvId === id
          ) {
            this.applyStatus(fresh);
          }
        } catch {
          if (gen === this.currentGen && this.activeId === id) {
            this.liveSince = Date.now();
            this.status = {
              ...this.status,
              liveness: "live",
              lastError: null,
            };
          }
        }
      } else {
        if (
          this.pendingNetworkRetry &&
          isDocumentVisible() &&
          !isPermanentRemote2Error(result.message)
        ) {
          this.pendingNetworkRetry = false;
          this.recoveryAttempted = true;
          return this.activate(id, {
            hostHint: opts?.hostHint,
            asTarget: false,
            reconnecting: true,
          });
        }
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
      if (
        gen === this.currentGen &&
        this.activeId === id &&
        this.pendingNetworkRetry &&
        isDocumentVisible() &&
        !isPermanentRemote2Error(message)
      ) {
        this.pendingNetworkRetry = false;
        this.recoveryAttempted = true;
        return this.activate(id, {
          hostHint: opts?.hostHint,
          asTarget: false,
          reconnecting: true,
        });
      }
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
      this.applyStatus(fresh);
      return this.status;
    }
    if (this.status.liveness === "live" && fresh !== null) {
      this.liveSince = 0;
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
    if (
      !id ||
      this.status.liveness === "connecting" ||
      this.status.liveness === "reconnecting" ||
      isPermanentRemote2Error(this.status.lastError)
    ) {
      return;
    }
    const fresh = await this.refreshStatus();
    if (this.activeId !== id || this.currentGen !== gen) return;
    if (isPermanentRemote2Error(this.status.lastError)) return;
    if (fresh?.tvId === id && fresh.generation === gen && fresh.liveness === "live") {
      return;
    }
    await this.activate(id, {
      asTarget: false,
      reconnecting: this.status.liveness !== "idle",
    });
  }

  /** Unlike `resume()`, dials even after a permanent error: the person may have fixed the cause. */
  async retry(): Promise<void> {
    const id = this.activeId;
    if (
      !id ||
      this.status.liveness === "connecting" ||
      this.status.liveness === "reconnecting"
    ) {
      return;
    }
    this.recoveryAttempted = false;
    await this.activate(id, { asTarget: false, reconnecting: true });
  }

  private onNetworkChange(reason: unknown): void {
    if (!isDocumentVisible() || !this.activeId) return;
    if (isPermanentRemote2Error(this.status.lastError)) return;
    if (
      this.status.liveness === "connecting" ||
      this.status.liveness === "reconnecting"
    ) {
      if (reason !== "lost") {
        this.pendingNetworkRetry = true;
      }
      return;
    }
    if (this.status.liveness === "lost") {
      if (reason === "lost") return;
      this.recoveryAttempted = false;
    }
    void this.resume();
  }

  private applyStatus(next: Remote2Status): void {
    if (!next || next.generation !== this.currentGen) return;
    if (
      this.pendingNetworkRetry &&
      next.liveness === "lost" &&
      (this.status.liveness === "connecting" || this.status.liveness === "reconnecting")
    ) {
      // Wait for the in-flight `activate()` to finish and start the queued network retry
      // so the disconnected banner doesn't flash in between.
      return;
    }
    if (next.liveness === "live") {
      if (this.status.liveness !== "live") {
        this.liveSince = Date.now();
      }
      this.pendingNetworkRetry = false;
      this.status = next;
      return;
    }
    const wasLive = this.status.liveness === "live";
    const wasStableLive =
      wasLive && this.liveSince > 0 && Date.now() - this.liveSince >= STABLE_LIVE_MS;
    this.liveSince = 0;
    if (wasStableLive) {
      this.recoveryAttempted = false;
    }
    if (
      wasLive &&
      isDocumentVisible() &&
      next.liveness === "lost" &&
      next.lastError &&
      !this.recoveryAttempted &&
      next.tvId !== null &&
      this.activeId === next.tvId &&
      !isPermanentRemote2Error(next.lastError)
    ) {
      this.recoveryAttempted = true;
      void this.activate(next.tvId, { asTarget: false, reconnecting: true });
      return;
    }
    this.status = next;
  }

  async deactivate(explicit: boolean): Promise<void> {
    if (explicit) {
      setRemoteAuto(false);
    }
    const gen = this.currentGen;
    this.nextGeneration();
    this.recoveryAttempted = false;
    this.pendingNetworkRetry = false;
    this.liveSince = 0;
    const hadActive = this.activeId !== null || this.target.kind === "remote2";
    this.activeId = null;
    if (this.target.kind === "remote2") {
      this.target = { kind: "none" };
    }
    if (hadActive) this.epoch += 1;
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
      this.recoveryAttempted = false;
      this.pendingNetworkRetry = false;
      this.liveSince = 0;
      this.activeId = null;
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
    // The backend moved the link off any older pairing of the same TV.
    const linkedHw = res.linked ? normalizeHardwareId(res.tv?.adbLink?.hardwareId) : null;
    if (linkedHw) {
      for (const other of this.saved) {
        if (other.id !== id && normalizeHardwareId(other.adbLink?.hardwareId) === linkedHw) {
          this.mergeSaved({ ...other, adbLink: null });
        }
      }
    }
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
    // A changed Remote key means the link may be out of date, so it is checked again.
    const identityChanged =
      this.status.tvId === id && /^REMOTE2_IDENTITY_CHANGED\b/.test(this.status.lastError ?? "");
    if (normalizeHardwareId(existing?.adbLink?.hardwareId) === hw && !identityChanged) return;
    const key = `${id}:${hw}:${sessionGeneration}${identityChanged ? ":changed" : ""}`;
    if (this.checkedLinks.has(key)) return;
    this.checkedLinks.add(key);
    try {
      await this.verifyAdbLink(id, serial);
    } catch {
      // Background probe failure never interrupts ADB usage.
    }
  }

  attach(): () => void {
    let stopState: (() => void) | null = null;
    let stopNetwork: (() => void) | null = null;
    let unmounted = false;
    const networkProbe = createNetworkProbe((reason) => {
      this.onNetworkChange(reason);
    });

    const onVisibility = () => {
      if (typeof document !== "undefined" && document.visibilityState === "visible") {
        this.recoveryAttempted = false;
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
        this.applyStatus(event.payload);
      })
        .then((stop) => (unmounted ? stop() : (stopState = stop)))
        .catch(() => {});

      listen<NetworkChangePayload>(NETWORK_CHANGED_EVENT, (event) => {
        networkProbe.notify(event.payload?.reason);
      })
        .then((stop) => (unmounted ? stop() : (stopNetwork = stop)))
        .catch(() => {});
    }

    return () => {
      unmounted = true;
      networkProbe.cancel();
      stopState?.();
      stopNetwork?.();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibility);
      }
    };
  }
}

export const remote2 = new Remote2();
