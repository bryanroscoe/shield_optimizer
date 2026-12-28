<script module lang="ts">
  import { normalizeHardwareId } from "../lib/identity";
  import type { Remote2SavedTv } from "../lib/remote2Types";
  import type { SavedDevice } from "../lib/types";

  export interface SwitcherRow {
    key: string;
    name: string;
    remoteTv: Remote2SavedTv | null;
    adbDevice: SavedDevice | null;
    subtitle: string;
  }

  /// Build Switcher rows from saved Remote v2 TVs and saved ADB TVs.
  /// Merges a pair ONLY when verified `adbLink.hardwareId` matches the ADB TV's
  /// normalized hardware id — never on matching IP, host, or name.
  export function buildSwitcherRows(
    remoteTvs: Remote2SavedTv[],
    adbTvs: SavedDevice[],
  ): SwitcherRow[] {
    const usedAdbKeys = new Set<string>();
    const rows: SwitcherRow[] = [];

    for (const r of remoteTvs) {
      const linkHw = normalizeHardwareId(r.adbLink?.hardwareId);
      const matchedAdb = linkHw
        ? adbTvs.find((d) => {
            const dHw = normalizeHardwareId(d.hardwareId);
            if (!dHw || dHw !== linkHw) return false;
            const adbKey = `${d.host}:${d.connectPort}:${dHw}`;
            if (usedAdbKeys.has(adbKey)) return false;
            usedAdbKeys.add(adbKey);
            return true;
          }) ?? null
        : null;

      rows.push({
        key: `r:${r.id}`,
        name: r.name,
        remoteTv: r,
        adbDevice: matchedAdb,
        subtitle: matchedAdb
          ? `${r.lastHost} · Remote + ADB verified`
          : `${r.lastHost} · ${r.short}`,
      });
    }

    for (const d of adbTvs) {
      const dHw = normalizeHardwareId(d.hardwareId);
      const adbKey = `${d.host}:${d.connectPort}:${dHw ?? ""}`;
      if (dHw && usedAdbKeys.has(adbKey)) continue;
      rows.push({
        key: `a:${d.host}:${d.connectPort}:${dHw ?? d.name}`,
        name: d.name,
        remoteTv: null,
        adbDevice: d,
        subtitle: `${d.host}:${d.connectPort}`,
      });
    }

    return rows;
  }
</script>

<script lang="ts">
  import { modal } from "../lib/modal";
  import { setRemoteLaunchMode, setFullLaunchMode } from "../lib/launchMode";
  import { remote2 } from "../lib/remote2.svelte";
  import { listSavedDevices, savedDeviceIsLiveConnection } from "../lib/savedDevices";
  import { session } from "../lib/session.svelte";
  import { normalizeHardwareId as normHw } from "../lib/identity";
  import type { RemoteTarget } from "../lib/remoteRoute";

  let {
    open,
    currentTarget = remote2.target,
    onClose,
    onAddRemote,
    onAddAdb,
    onDisconnectRemote,
    onConnectError,
  }: {
    open: boolean;
    currentTarget?: RemoteTarget;
    onClose: () => void;
    onAddRemote: () => void;
    onAddAdb: () => void;
    onDisconnectRemote: () => void;
    onConnectError?: (message: string) => void;
  } = $props();

  const id = $props.id();
  const adbTvs = $derived(open ? listSavedDevices() : []);
  const rows = $derived(open ? buildSwitcherRows(remote2.saved, adbTvs) : []);

  function rowState(row: SwitcherRow): string {
    const r = row.remoteTv;
    const d = row.adbDevice;
    const target = currentTarget;

    const isTargetRemote = r !== null && target.kind === "remote2" && target.id === r.id;
    const isTargetAdb =
      d !== null &&
      target.kind === "adb" &&
      session.connectedDevice !== null &&
      savedDeviceIsLiveConnection(
        d,
        adbTvs,
        session.host,
        session.connectPort,
        session.connectedDevice.properties?.serial_number,
      );

    if (isTargetRemote) {
      if (remote2.live) return "Current";
      if (remote2.status.liveness === "connecting" || remote2.status.liveness === "reconnecting") {
        return "Connecting…";
      }
      if (d && session.isConnected && session.liveness === "live") {
        return "Current (ADB)";
      }
      if (remote2.status.liveness === "lost") return "Couldn't reach";
      return "Current";
    }
    if (isTargetAdb) {
      if (session.liveness === "live") return "Current";
      if (session.liveness === "connecting" || session.liveness === "reconnecting") {
        return "Connecting…";
      }
      return "Couldn't reach";
    }
    if (
      r &&
      d &&
      session.isConnected &&
      normHw(session.connectedDevice?.properties?.serial_number) ===
        normHw(d.hardwareId)
    ) {
      return session.liveness === "live" ? "Current (ADB)" : "";
    }
    return "";
  }

  function isSameLiveAdb(d: SavedDevice): boolean {
    return (
      session.isConnected &&
      session.liveness === "live" &&
      savedDeviceIsLiveConnection(
        d,
        adbTvs,
        session.host,
        session.connectPort,
        session.connectedDevice?.properties?.serial_number,
      )
    );
  }

  function connectAdbWithError(d: SavedDevice) {
    void session
      .connectSaved(d, undefined, { allowWake: true })
      .then((res) => {
        if (!res.ok) onConnectError?.(res.message || `Couldn't connect to ${d.name}.`);
      })
      .catch((e) => {
        onConnectError?.(String(e));
      });
  }

  function selectRow(row: SwitcherRow) {
    if (session.applyInProgress) return;
    onClose();
    const r = row.remoteTv;
    const d = row.adbDevice;

    if (r && d) {
      setRemoteLaunchMode(r.id, r.name, false);
      if (remote2.target.kind !== "remote2" || remote2.target.id !== r.id || !remote2.live) {
        void remote2.activate(r.id);
      }
      if (!isSameLiveAdb(d)) {
        connectAdbWithError(d);
      }
    } else if (r) {
      // This TV has no ADB: a dial still running is for the one being left.
      session.cancelConnect(session.generation).catch(() => {});
      setRemoteLaunchMode(r.id, r.name, true);
      if (remote2.target.kind !== "remote2" || remote2.target.id !== r.id || !remote2.live) {
        void remote2.activate(r.id);
      }
    } else if (d) {
      setFullLaunchMode();
      remote2.setTarget({ kind: "adb" });
      void remote2.deactivate(false);
      if (!isSameLiveAdb(d)) {
        connectAdbWithError(d);
      }
    }
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="switcher-overlay" use:modal={{ onClose }} onclick={onClose}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="switcher-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="{id}-title"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <div class="sheet-head">
        <h3 id="{id}-title">Switch TV</h3>
        <button class="modal-close" type="button" aria-label="Close TV switcher" onclick={onClose}>
          <span class="msr" aria-hidden="true">close</span>
        </button>
      </div>

      {#if rows.length === 0}
        <p class="empty-msg">No saved remotes or ADB TVs yet.</p>
      {:else}
        <ul class="tv-list">
          {#each rows as row (row.key)}
            {@const status = rowState(row)}
            <li>
              <button
                class="tv-row"
                class:current={status.startsWith("Current")}
                disabled={session.applyInProgress}
                onclick={() => selectRow(row)}
              >
                <span class="tv-icon">
                  <span class="msr">{row.adbDevice?.deviceType === "shield" ? "cast" : "tv"}</span>
                </span>
                <span class="tv-body">
                  <span class="tv-top">
                    <span class="tv-name">{row.name}</span>
                    {#if row.remoteTv}<span class="chip">Remote</span>{/if}
                    {#if row.adbDevice}<span class="chip">ADB</span>{/if}
                  </span>
                  <span class="tv-sub mono">{row.subtitle}</span>
                </span>
                {#if status}
                  <span class="tv-state" class:lost={status === "Couldn't reach"}>{status}</span>
                {/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      <div class="sheet-footer">
        <button
          class="ghost small"
          disabled={session.applyInProgress}
          onclick={() => {
            onClose();
            onAddRemote();
          }}
        >
          Pair a TV as a remote
        </button>
        <button
          class="ghost small"
          disabled={session.applyInProgress}
          onclick={() => {
            onClose();
            onAddAdb();
          }}
        >
          Connect a TV with ADB
        </button>
        {#if !session.connectedDevice && (remote2.target.kind === "remote2" || remote2.activeId)}
          <button
            class="ghost small danger"
            onclick={() => {
              onClose();
              onDisconnectRemote();
            }}
          >
            Disconnect
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .switcher-overlay {
    position: fixed;
    inset: 0;
    z-index: 520;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.6);
    overscroll-behavior: contain;
  }
  .switcher-sheet {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--content-max);
    max-height: 82vh;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 20px max(20px, env(safe-area-inset-right)) calc(env(safe-area-inset-bottom) + 18px)
      max(20px, env(safe-area-inset-left));
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
  }
  .switcher-sheet:focus {
    outline: none;
  }
  .sheet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .sheet-head h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
  }
  .modal-close {
    width: 36px;
    height: 36px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .empty-msg {
    margin: 8px 0;
    font-size: 13px;
    color: var(--text-soft);
  }
  .tv-list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tv-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    font-family: var(--sans);
  }
  .tv-row.current {
    border-color: var(--accent);
  }
  .tv-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--surface-2);
    display: grid;
    place-items: center;
    color: var(--accent);
    flex: none;
  }
  .tv-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .tv-top {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .tv-name {
    font-size: 14px;
    font-weight: 600;
  }
  .chip {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: var(--surface-2);
    color: var(--text-soft);
  }
  .tv-sub {
    font-size: 11px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tv-state {
    font-size: 11px;
    font-weight: 600;
    color: var(--teal);
    flex: none;
  }
  .tv-state.lost {
    color: var(--danger);
  }
  .sheet-footer {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 4px;
    border-top: 1px solid var(--line);
  }
  .danger {
    color: var(--danger);
  }
</style>
