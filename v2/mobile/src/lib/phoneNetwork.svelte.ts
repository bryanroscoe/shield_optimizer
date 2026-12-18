// Whether the phone is on mobile data alone, from the atv-adb plugin's
// all-networks watch (PhoneNetworkWatcher.kt). The TV is reached over the local
// network, so a phone with nothing but mobile data can't find or reach it. Only
// `cellular_only` warns: Wi-Fi or Ethernet beside mobile data, a VPN, a hotspot
// or tether, offline and anything unreadable all claim nothing.

import { listen } from "@tauri-apps/api/event";
import { api } from "./api";

/// Matches PHONE_NETWORK_EVENT in tauri-plugin-atv-adb/src/lib.rs.
export const PHONE_NETWORK_EVENT = "phone-network";

export type PhoneNetworkState = "cellular_only" | "local" | "other" | "offline" | "unknown";

const STATES: readonly PhoneNetworkState[] = ["cellular_only", "local", "other", "offline", "unknown"];

export function parsePhoneNetwork(value: unknown): PhoneNetworkState {
  return STATES.includes(value as PhoneNetworkState) ? (value as PhoneNetworkState) : "unknown";
}

/// A Wi-Fi handover passes through mobile data alone for a moment, so a
/// cellular-only report waits this long before the warning shows. Leaving it is
/// shown at once.
export const CELLULAR_SETTLE_MS = 2_000;

/// While the warning is up, or the state is unknown, read again this often: a
/// hotspot or tether started or stopped from the notification shade fires no
/// network callback and doesn't hide the app. Starting one turns the warning
/// off (unknown); stopping it can leave mobile data alone again.
export const CELLULAR_RECHECK_MS = 10_000;

class PhoneNetworkStore {
  state = $state<PhoneNetworkState>("unknown");
  private settle: ReturnType<typeof setTimeout> | undefined;
  private generation = 0;

  get cellularOnly(): boolean {
    return this.state === "cellular_only";
  }

  /// A change pushed by the watcher.
  report(value: unknown): void {
    this.generation++;
    this.apply(parsePhoneNetwork(value));
  }

  private apply(next: PhoneNetworkState): void {
    clearTimeout(this.settle);
    this.settle = undefined;
    if (next === "cellular_only" && this.state !== "cellular_only") {
      this.settle = setTimeout(() => {
        this.settle = undefined;
        this.state = next;
      }, CELLULAR_SETTLE_MS);
    } else {
      this.state = next;
    }
  }

  /// A fresh read (launch, resume, a setup screen opening). A hotspot or tether
  /// can start without a network callback, so the watcher alone isn't enough.
  async refresh(): Promise<void> {
    const generation = ++this.generation;
    let next: PhoneNetworkState = "unknown";
    try {
      next = parsePhoneNetwork((await api.phoneNetwork())?.state);
    } catch {
      // Unreadable claims nothing.
    }
    if (generation !== this.generation) return;
    // A read taken mid-handover may land on mobile data alone too: let a settle
    // that is already running finish instead of starting it over.
    if (next === "cellular_only" && this.settle !== undefined) return;
    this.apply(next);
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
      listen<{ state?: unknown }>(PHONE_NETWORK_EVENT, (event) => this.report(event.payload?.state))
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
