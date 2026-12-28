<script lang="ts">
  // The Connection dropdown on Remote: one list, one tap. A connection that
  // isn't set up says so and starts its setup from the same row.
  import { onDestroy } from "svelte";
  import { modal } from "../lib/modal";
  import { preferences } from "../lib/preferences.svelte";
  import { remote2 } from "../lib/remote2.svelte";
  import type { Remote2SavedTv, RemoteTransportPref } from "../lib/remote2Types";
  import type { RemoteRoute } from "../lib/remoteRoute";
  import { savedDeviceKey } from "../lib/savedDevices";
  import { session } from "../lib/session.svelte";
  import type { SavedDevice } from "../lib/types";

  let {
    open,
    targetLabel,
    route,
    hasAdbFeatures,
    adbSetUp,
    switchingTv,
    linkedRemote,
    matchedSavedAdb,
    savedAdbDevices,
    unlinkedSameHostRemote,
    latency,
    forceShell,
    onClose,
    onUseRemote,
    onUseAdb,
    onConnectSavedAdb,
    onReconnectAdb,
    onPairRemote,
    onAddAdb,
    onVerifyLink,
    onToggleForceShell,
  }: {
    open: boolean;
    targetLabel: string;
    route: RemoteRoute;
    hasAdbFeatures: boolean;
    /// This TV has an ADB connection, live or not.
    adbSetUp: boolean;
    /// Another TV's ADB is being dialed, so nothing here is known about it yet.
    switchingTv: boolean;
    linkedRemote: Remote2SavedTv | null;
    matchedSavedAdb: SavedDevice | null;
    savedAdbDevices: SavedDevice[];
    unlinkedSameHostRemote: Remote2SavedTv | null;
    latency: number | null;
    forceShell: boolean;
    onClose: () => void;
    onUseRemote: (pref: "remote2" | "auto") => void;
    onUseAdb: () => void;
    onConnectSavedAdb: (device: SavedDevice, pref: "adb" | "auto", wanted: () => boolean) => Promise<void>;
    onReconnectAdb: (pref: "adb" | "auto", wanted: () => boolean) => Promise<void>;
    onPairRemote: () => void;
    onAddAdb: () => void;
    onVerifyLink: (tv: Remote2SavedTv) => Promise<void>;
    onToggleForceShell: () => void;
  } = $props();

  const id = $props.id();
  let busyKey = $state("");
  let errorMsg = $state("");
  let choosingAdb = $state(false);

  const locked = $derived(busyKey !== "" || session.applyInProgress || switchingTv);
  const adbDialing = $derived(
    !hasAdbFeatures && adbSetUp && (session.liveness === "connecting" || session.liveness === "reconnecting"),
  );
  const hasBoth = $derived(linkedRemote !== null && adbSetUp);
  const autoReady = $derived(linkedRemote !== null && (adbSetUp || matchedSavedAdb !== null));
  // With one connection there is nothing to prefer, so the mark sits on that
  // one. Auto is the stored default, but it isn't running until the paired
  // Wi-Fi remote has been started for this TV.
  const autoIdle = $derived(
    preferences.remoteTransportPref === "auto" && remote2.activeId !== linkedRemote?.id,
  );
  const selected = $derived<RemoteTransportPref | null>(
    hasBoth
      ? autoIdle
        ? "adb"
        : preferences.remoteTransportPref
      : linkedRemote
        ? "remote2"
        : adbSetUp
          ? "adb"
          : null,
  );

  const wifiState = $derived.by(() => {
    if (!linkedRemote) return "Not set up";
    if (route.via === "remote2") return "In use";
    if (remote2.activeId !== linkedRemote.id) return "Paired";
    switch (remote2.status.liveness) {
      case "live":
        return "Connected";
      case "connecting":
      case "reconnecting":
        return "Connecting…";
      case "lost":
        return "Not reachable";
      default:
        return "Paired";
    }
  });
  const adbState = $derived.by(() => {
    if (busyKey.startsWith("adb:")) return "Connecting…";
    if (hasAdbFeatures) {
      if (route.via === "adb") return latency === null ? "In use" : `In use · ${latency} ms`;
      return "Connected";
    }
    if (adbDialing) return "Connecting…";
    if (adbSetUp) return "Not reachable. Tap to reconnect";
    return matchedSavedAdb ? "Tap to connect" : "Not set up";
  });

  // Closing the sheet drops the choice that was still connecting.
  let attempt = 0;
  $effect(() => {
    if (!open) {
      attempt += 1;
      busyKey = "";
      errorMsg = "";
      choosingAdb = false;
    }
  });
  onDestroy(() => (attempt += 1));

  async function run(key: string, work: (wanted: () => boolean) => Promise<void>) {
    if (locked) return;
    const mine = ++attempt;
    const wanted = () => mine === attempt;
    busyKey = key;
    errorMsg = "";
    try {
      await work(wanted);
    } catch (e) {
      if (wanted()) errorMsg = e instanceof Error ? e.message : String(e);
    } finally {
      if (wanted()) busyKey = "";
    }
  }

  function connectAdb(device: SavedDevice, pref: "adb" | "auto") {
    void run(`adb:${savedDeviceKey(device)}`, (wanted) => onConnectSavedAdb(device, pref, wanted));
  }

  function reconnectAdb(pref: "adb" | "auto") {
    void run("adb:current", (wanted) => onReconnectAdb(pref, wanted));
  }

  function pickAuto() {
    if (!autoReady) return;
    onUseRemote("auto");
    if (hasAdbFeatures || adbDialing) onClose();
    else if (adbSetUp) reconnectAdb("auto");
    else if (matchedSavedAdb) connectAdb(matchedSavedAdb, "auto");
  }

  function pickWifi() {
    if (!linkedRemote) {
      onClose();
      onPairRemote();
      return;
    }
    // Without ADB connected this is a retry, not a choice: Auto stays for when ADB joins.
    if (!hasBoth) {
      if (route.via !== "remote2") onUseRemote(preferences.remoteTransportPref === "remote2" ? "remote2" : "auto");
    } else if (selected !== "remote2" || route.via !== "remote2") {
      onUseRemote("remote2");
    }
    onClose();
  }

  function pickAdb() {
    if (hasAdbFeatures) {
      // With nothing else to choose, Auto stays for when a Wi-Fi remote is paired.
      if (linkedRemote) onUseAdb();
      onClose();
    } else if (adbSetUp) {
      reconnectAdb(linkedRemote ? "adb" : "auto");
    } else if (matchedSavedAdb) {
      connectAdb(matchedSavedAdb, "adb");
    } else if (savedAdbDevices.length > 0) {
      choosingAdb = !choosingAdb;
    } else {
      onClose();
      onAddAdb();
    }
  }
</script>

{#snippet option(opts: {
  key: RemoteTransportPref;
  icon: string;
  title: string;
  desc: string;
  state: string;
  dim: boolean;
  disabled?: boolean;
  expanded?: boolean;
  onPick: () => void;
})}
  <button
    type="button"
    class="option"
    class:selected={selected === opts.key}
    class:dim={opts.dim}
    data-option={opts.key}
    aria-pressed={selected === opts.key}
    aria-expanded={opts.expanded}
    disabled={locked || opts.disabled}
    onclick={opts.onPick}
  >
    <span class="option-icon"><span class="msr" aria-hidden="true">{opts.icon}</span></span>
    <span class="option-copy">
      <span class="option-title">{opts.title}</span>
      <span class="option-desc">{opts.desc}</span>
      {#if opts.state}
        <span class="option-state" class:live={opts.state.startsWith("In use")}>{opts.state}</span>
      {/if}
    </span>
    {#if selected === opts.key}
      <span class="msr option-check" aria-hidden="true">check</span>
    {/if}
  </button>
{/snippet}

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="conn-overlay" use:modal={{ onClose }} onclick={onClose}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="conn-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="{id}-title"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <div class="sheet-head">
        <div class="sheet-heading">
          <h3 id="{id}-title">Connection</h3>
          <p class="sheet-sub">{targetLabel}</p>
        </div>
        <button class="modal-close" type="button" aria-label="Close" onclick={onClose}>
          <span class="msr" aria-hidden="true">close</span>
        </button>
      </div>

      <div class="conn-scroll">
        {@render option({
          key: "auto",
          icon: "sync_alt",
          title: "Auto",
          desc: "Wi-Fi remote first, ADB if it drops.",
          state: autoReady ? "" : "Needs both connections",
          dim: !autoReady,
          disabled: !autoReady,
          onPick: pickAuto,
        })}

        {@render option({
          key: "remote2",
          icon: "settings_remote",
          title: "Wi-Fi remote",
          desc: "Buttons, typing and opening apps.",
          state: wifiState,
          dim: !linkedRemote,
          onPick: pickWifi,
        })}
        {#if !linkedRemote && unlinkedSameHostRemote && session.isConnected && session.liveness === "live"}
          {@const tv = unlinkedSameHostRemote}
          <button
            type="button"
            class="sub-action"
            disabled={locked}
            onclick={() => run(`verify:${tv.id}`, () => onVerifyLink(tv))}
          >
            {busyKey.startsWith("verify:") ? "Checking…" : `Check if ${tv.name} is this TV`}
          </button>
        {/if}

        {@render option({
          key: "adb",
          icon: "terminal",
          title: "ADB",
          desc: "Adds Home, Apps, Tweaks and screen view.",
          state: adbState,
          dim: !adbSetUp && !matchedSavedAdb,
          disabled: adbDialing,
          expanded: !adbSetUp && !matchedSavedAdb && savedAdbDevices.length > 0 ? choosingAdb : undefined,
          onPick: pickAdb,
        })}
        {#if choosingAdb && !adbSetUp && !matchedSavedAdb}
          <div class="adb-choices">
            <p class="adb-hint">Choose this TV's ADB connection. The app checks whether it's the same TV.</p>
            {#each savedAdbDevices as d (savedDeviceKey(d))}
              <button type="button" class="adb-choice" disabled={locked} onclick={() => connectAdb(d, "adb")}>
                <span class="adb-choice-copy">
                  <span class="adb-choice-name">{d.name}</span>
                  <span class="mono adb-choice-addr">{d.host}:{d.connectPort}</span>
                </span>
                <span class="adb-choice-act">
                  {busyKey === `adb:${savedDeviceKey(d)}` ? "Connecting…" : "Connect"}
                </span>
              </button>
            {/each}
            <button
              type="button"
              class="sub-action"
              disabled={locked}
              onclick={() => {
                onClose();
                onAddAdb();
              }}>Set up another TV</button
            >
          </div>
        {/if}
        {#if hasAdbFeatures}
          <label class="compat-toggle">
            <input type="checkbox" checked={forceShell} onchange={onToggleForceShell} />
            Compatibility mode (slower, universal)
          </label>
        {/if}

        {#if errorMsg}
          <p class="conn-error" role="alert">{errorMsg}</p>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .conn-overlay {
    position: fixed;
    inset: 0;
    z-index: 530;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.6);
    overscroll-behavior: contain;
  }
  .conn-sheet {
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
  .conn-sheet:focus {
    outline: none;
  }
  .sheet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .sheet-heading {
    min-width: 0;
  }
  .sheet-head h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    color: var(--text);
  }
  .sheet-sub {
    margin: 2px 0 0;
    font-size: 0.75rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .conn-scroll {
    display: flex;
    flex-direction: column;
    gap: 8px;
    overflow-y: auto;
    min-height: 0;
  }
  .option {
    flex: none;
    width: 100%;
    min-height: 60px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px 10px 12px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .option:disabled {
    cursor: not-allowed;
  }
  .option.selected {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }
  .option-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--surface-2);
    color: var(--text-soft);
    display: grid;
    place-items: center;
    flex: none;
  }
  .option-icon .msr {
    font-size: 21px;
  }
  .option.selected .option-icon {
    color: var(--accent);
  }
  .option.dim :is(.option-icon, .option-title, .option-desc) {
    opacity: 0.55;
  }
  .option-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .option-title {
    font-size: 0.875rem;
    font-weight: 700;
  }
  .option-desc {
    font-size: 0.75rem;
    line-height: 1.35;
    color: var(--text-soft);
  }
  .option-state {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--muted);
  }
  .option-state.live {
    color: var(--teal);
  }
  .option-check {
    font-size: 22px;
    color: var(--accent);
    flex: none;
  }
  .sub-action {
    align-self: flex-start;
    min-height: 44px;
    padding: 0 12px;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 0.8125rem;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .sub-action:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .adb-choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-left: 12px;
  }
  .adb-hint {
    margin: 0;
    font-size: 0.75rem;
    color: var(--muted);
    line-height: 1.4;
  }
  .adb-choice {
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
  .adb-choice-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .adb-choice-name {
    font-size: 0.8125rem;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .adb-choice-addr {
    font-size: 0.6875rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .adb-choice-act {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--accent);
    flex: none;
  }
  .compat-toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 0 14px;
    font-size: 0.8125rem;
    color: var(--text-soft);
    cursor: pointer;
  }
  .compat-toggle input {
    accent-color: var(--accent);
    width: 18px;
    height: 18px;
    min-height: 0;
    margin: 0;
    padding: 0;
    flex: none;
  }
  .conn-error {
    margin: 0;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    color: var(--danger);
    font-size: 0.75rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
</style>
