<script lang="ts">
  import { modal } from "../lib/modal";
  import { preferences } from "../lib/preferences.svelte";
  import { session } from "../lib/session.svelte";
  import { savedDeviceKey } from "../lib/savedDevices";
  import type { Remote2SavedTv } from "../lib/remote2Types";
  import type { RemoteRoute, RemoteTarget } from "../lib/remoteRoute";
  import type { SavedDevice } from "../lib/types";

  let {
    open,
    targetLabel,
    effectiveTarget,
    route,
    hasAdbFeatures,
    linkedRemote,
    matchedSavedAdb,
    savedAdbDevices,
    unlinkedSameHostRemote,
    onClose,
    onUseRemoteMode,
    onUseAdbMode,
    onConnectSavedAdb,
    onPairRemote,
    onAddAdb,
    onVerifyLink,
  }: {
    open: boolean;
    targetLabel: string;
    effectiveTarget: RemoteTarget;
    route: RemoteRoute;
    hasAdbFeatures: boolean;
    linkedRemote: Remote2SavedTv | null;
    matchedSavedAdb: SavedDevice | null;
    savedAdbDevices: SavedDevice[];
    unlinkedSameHostRemote: Remote2SavedTv | null;
    onClose: () => void;
    onUseRemoteMode: (pref: "remote2" | "auto") => void;
    onUseAdbMode: () => void;
    onConnectSavedAdb: (device: SavedDevice) => Promise<void>;
    onPairRemote: () => void;
    onAddAdb: () => void;
    onVerifyLink: (tv: Remote2SavedTv) => Promise<void>;
  } = $props();

  const id = $props.id();
  let busyKey = $state("");
  let errorMsg = $state("");

  const remoteActive = $derived(route.via === "remote2");
  const adbActive = $derived(route.via === "adb");
  const showAutoOption = $derived(linkedRemote !== null && hasAdbFeatures);

  $effect(() => {
    if (!open) {
      busyKey = "";
      errorMsg = "";
    }
  });

  async function handleConnectAdb(device: SavedDevice) {
    if (busyKey || session.applyInProgress) return;
    const key = `adb:${savedDeviceKey(device)}`;
    busyKey = key;
    errorMsg = "";
    try {
      await onConnectSavedAdb(device);
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyKey = "";
    }
  }

  async function handleVerify(tv: Remote2SavedTv) {
    if (busyKey || session.applyInProgress) return;
    busyKey = `verify:${tv.id}`;
    errorMsg = "";
    try {
      await onVerifyLink(tv);
    } catch (e) {
      errorMsg = String(e);
    } finally {
      busyKey = "";
    }
  }

  function handleSelectRemote() {
    if (!linkedRemote || session.applyInProgress) return;
    onUseRemoteMode("remote2");
    onClose();
  }

  function handleSelectAdb() {
    if (!hasAdbFeatures || session.applyInProgress) return;
    onUseAdbMode();
    onClose();
  }

  function handleSelectAuto() {
    if (!showAutoOption || session.applyInProgress) return;
    preferences.setRemoteTransportPref("auto");
    if (linkedRemote) {
      onUseRemoteMode("auto");
    }
    onClose();
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="mode-overlay" use:modal={{ onClose }} onclick={onClose}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="mode-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="{id}-title"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <div class="sheet-head">
        <div>
          <h3 id="{id}-title">Connection mode</h3>
          <p class="sheet-sub">{targetLabel}</p>
        </div>
        <button class="modal-close" type="button" aria-label="Close connection mode" onclick={onClose}>
          <span class="msr" aria-hidden="true">close</span>
        </button>
      </div>

      <div class="mode-scroll">
        <!-- Remote mode card -->
        <section class="mode-card" class:active={remoteActive} aria-label="Remote mode">
          <div class="mode-card-head">
            <span class="mode-icon"><span class="msr" aria-hidden="true">settings_remote</span></span>
            <div class="mode-copy">
              <span class="mode-title">Remote mode (Wi-Fi)</span>
              <span class="mode-desc">Fast Wi-Fi remote — no Developer options needed.</span>
            </div>
            <span class="mode-chip" class:live={remoteActive}>
              {remoteActive ? "Active" : linkedRemote ? "Paired" : "Not paired"}
            </span>
          </div>
          <div class="mode-actions">
            {#if linkedRemote}
              <button
                type="button"
                class={remoteActive && preferences.remoteTransportPref === "remote2" ? "ghost small" : "primary small"}
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={handleSelectRemote}
              >
                {remoteActive && preferences.remoteTransportPref === "remote2" ? "Using Remote mode" : "Use Remote mode"}
              </button>
            {:else}
              <button
                type="button"
                class="primary small"
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={() => {
                  onClose();
                  onPairRemote();
                }}
              >
                Pair Remote mode
              </button>
              {#if unlinkedSameHostRemote && session.isConnected && session.liveness === "live"}
                <button
                  type="button"
                  class="ghost small"
                  disabled={busyKey !== "" || session.applyInProgress}
                  onclick={() => handleVerify(unlinkedSameHostRemote)}
                >
                  {busyKey === `verify:${unlinkedSameHostRemote.id}`
                    ? "Checking…"
                    : `Check link with ${unlinkedSameHostRemote.name}`}
                </button>
              {/if}
            {/if}
          </div>
        </section>

        <!-- ADB mode card -->
        <section class="mode-card" class:active={adbActive} aria-label="ADB mode">
          <div class="mode-card-head">
            <span class="mode-icon"><span class="msr" aria-hidden="true">cast</span></span>
            <div class="mode-copy">
              <span class="mode-title">ADB mode (Full tools)</span>
              <span class="mode-desc">Unlocks Home, Apps, Tweaks, Optimize, Launcher, Screen view &amp; full app list.</span>
            </div>
            <span class="mode-chip" class:live={adbActive || hasAdbFeatures}>
              {adbActive
                ? "Active"
                : hasAdbFeatures
                  ? "Connected"
                  : matchedSavedAdb
                    ? "Saved"
                    : "Not connected"}
            </span>
          </div>
          <div class="mode-actions column">
            {#if hasAdbFeatures}
              <button
                type="button"
                class={adbActive ? "ghost small" : "primary small"}
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={handleSelectAdb}
              >
                {adbActive ? "Using ADB mode" : "Use ADB mode"}
              </button>
            {:else if matchedSavedAdb}
              <button
                type="button"
                class="primary small"
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={() => handleConnectAdb(matchedSavedAdb)}
              >
                {busyKey === `adb:${savedDeviceKey(matchedSavedAdb)}`
                  ? `Connecting to ${matchedSavedAdb.name}…`
                  : `Switch to ADB (${matchedSavedAdb.name})`}
              </button>
            {:else if savedAdbDevices.length > 0}
              <p class="adb-hint">Once connected, ATV Optimizer verifies whether this is the same TV.</p>
              <div class="saved-adb-list">
                {#each savedAdbDevices as d (savedDeviceKey(d))}
                  {@const key = `adb:${savedDeviceKey(d)}`}
                  <button
                    type="button"
                    class="saved-adb-row"
                    disabled={session.applyInProgress || busyKey !== ""}
                    onclick={() => handleConnectAdb(d)}
                  >
                    <span class="msr" aria-hidden="true">tv</span>
                    <span class="saved-adb-copy">
                      <span class="saved-adb-name">{d.name}</span>
                      <span class="mono saved-adb-addr">{d.host}:{d.connectPort}</span>
                    </span>
                    <span class="saved-adb-act">{busyKey === key ? "…" : "Connect"}</span>
                  </button>
                {/each}
              </div>
              <button
                type="button"
                class="ghost small"
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={() => {
                  onClose();
                  onAddAdb();
                }}
              >
                Connect another TV with ADB
              </button>
            {:else}
              <button
                type="button"
                class="primary small"
                disabled={session.applyInProgress || busyKey !== ""}
                onclick={() => {
                  onClose();
                  onAddAdb();
                }}
              >
                Connect a TV with ADB
              </button>
            {/if}
          </div>
        </section>

        {#if showAutoOption}
          <button
            type="button"
            class="auto-row"
            class:active={preferences.remoteTransportPref === "auto"}
            aria-pressed={preferences.remoteTransportPref === "auto"}
            disabled={session.applyInProgress || busyKey !== ""}
            onclick={handleSelectAuto}
          >
            <span class="msr auto-icon" aria-hidden="true">sync_alt</span>
            <span class="auto-copy">
              <span class="auto-title">Auto (Recommended)</span>
              <span class="auto-desc">Uses Remote mode when ready and falls back to ADB if it drops.</span>
            </span>
            {#if preferences.remoteTransportPref === "auto"}
              <span class="msr auto-check" aria-hidden="true">check</span>
            {/if}
          </button>
        {/if}

        {#if effectiveTarget.kind === "none"}
          <p class="adb-hint">Connect a TV above to start sending controls.</p>
        {/if}

        {#if errorMsg}
          <p class="mode-error" role="alert">{errorMsg}</p>
        {/if}
      </div>

      <button type="button" class="ghost mode-done" onclick={onClose}>Done</button>
    </div>
  </div>
{/if}

<style>
  .mode-overlay {
    position: fixed;
    inset: 0;
    z-index: 530;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.6);
    overscroll-behavior: contain;
  }
  .mode-sheet {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--content-max);
    max-height: 86vh;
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
  .mode-sheet:focus {
    outline: none;
  }
  .sheet-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }
  .sheet-head h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    color: var(--text);
  }
  .sheet-sub {
    margin: 2px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .modal-close {
    width: 44px;
    height: 44px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    display: grid;
    place-items: center;
    cursor: pointer;
    flex: none;
  }
  .mode-scroll {
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow-y: auto;
    min-height: 0;
  }
  .mode-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .mode-card.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .mode-card-head {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }
  .mode-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--surface-2);
    color: var(--accent);
    display: grid;
    place-items: center;
    flex: none;
  }
  .mode-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .mode-title {
    font-size: 14px;
    font-weight: 700;
    color: var(--text);
  }
  .mode-desc {
    font-size: 12px;
    line-height: 1.35;
    color: var(--text-soft);
  }
  .mode-chip {
    flex: none;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 8px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    color: var(--muted);
  }
  .mode-chip.live {
    color: var(--teal);
    border-color: color-mix(in srgb, var(--teal) 35%, transparent);
    background: color-mix(in srgb, var(--teal) 12%, transparent);
  }
  .mode-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .mode-actions.column {
    flex-direction: column;
    align-items: stretch;
  }
  .mode-actions button {
    min-height: 44px;
  }
  .adb-hint {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.35;
  }
  .saved-adb-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .saved-adb-row {
    width: 100%;
    min-height: 48px;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--canvas);
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .saved-adb-row .msr {
    font-size: 20px;
    color: var(--accent);
    flex: none;
  }
  .saved-adb-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .saved-adb-name {
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .saved-adb-addr {
    font-size: 11px;
    color: var(--muted);
  }
  .saved-adb-act {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent);
    flex: none;
  }
  .auto-row {
    width: 100%;
    min-height: 52px;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .auto-row.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .auto-icon {
    font-size: 20px;
    color: var(--accent);
    flex: none;
  }
  .auto-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .auto-title {
    font-size: 13px;
    font-weight: 700;
  }
  .auto-desc {
    font-size: 11px;
    color: var(--text-soft);
    line-height: 1.3;
  }
  .auto-check {
    font-size: 20px;
    color: var(--accent);
    flex: none;
  }
  .mode-error {
    margin: 0;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    color: var(--danger);
    font-size: 12px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .mode-done {
    flex: none;
    width: 100%;
    min-height: 48px;
  }
</style>
