<script lang="ts">
  // Opens when something that needs ADB is tapped while only the Wi-Fi remote
  // is connected. Connects in place, then opens what was tapped.
  import { tick, untrack } from "svelte";
  import { adbGate, connectAdbAlongside, savedAdbFor } from "../lib/adbGate.svelte";
  import { modal } from "../lib/modal";
  import { remote2 } from "../lib/remote2.svelte";
  import { router, type Screen } from "../lib/router.svelte";
  import { listSavedDevices, savedDeviceKey } from "../lib/savedDevices";
  import { session } from "../lib/session.svelte";
  import type { SavedDevice } from "../lib/types";

  let { navigate }: { navigate: (screen: Screen) => void } = $props();

  const id = $props.id();
  let busyKey = $state("");
  let error = $state("");

  const wanted = $derived(adbGate.wanted);
  const remoteTv = $derived.by(() => {
    const target = remote2.target;
    return target.kind === "remote2" ? (remote2.saved.find((t) => t.id === target.id) ?? null) : null;
  });
  const saved = $derived(wanted ? listSavedDevices() : []);
  const matched = $derived(savedAdbFor(remoteTv, saved));

  // Closing the sheet abandons its dial; opening it again starts fresh.
  $effect(() => {
    if (!wanted) {
      error = "";
      busyKey = "";
    }
  });

  // An abandoned dial can still connect this TV while the sheet is open again.
  const alreadyConnected = $derived(
    wanted !== null &&
      busyKey === "" &&
      session.isConnected &&
      matched !== null &&
      savedAdbFor(remoteTv, [
        { ...matched, hardwareId: session.connectedDevice?.properties?.serial_number ?? undefined },
      ]) !== null,
  );
  $effect(() => {
    if (alreadyConnected) untrack(() => void finish(adbGate.wanted));
  });

  async function finish(asked: typeof adbGate.wanted) {
    adbGate.close();
    if (asked?.screen) navigate(asked.screen);
    else await focusUnlocked(asked?.name);
  }

  async function connect(device: SavedDevice) {
    if (busyKey || session.applyInProgress) return;
    const asked = wanted;
    busyKey = savedDeviceKey(device);
    error = "";
    try {
      // Closed while connecting: keep the connection, stay where they are.
      if (!(await connectAdbAlongside(device, () => adbGate.wanted === asked))) return;
      await finish(asked);
    } catch (e) {
      if (adbGate.wanted === asked) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (adbGate.wanted === asked) busyKey = "";
    }
  }

  /// The grayed-out control that opened the sheet is gone once ADB connects.
  async function focusUnlocked(name: string | undefined) {
    await tick();
    requestAnimationFrame(() => {
      if (document.activeElement !== document.body) return;
      const same = name ? document.querySelector<HTMLElement>(`button[aria-label="${name}"]`) : null;
      (same ?? document.querySelector<HTMLElement>('[data-testid="connection-pill"]'))?.focus();
    });
  }

  function setUp() {
    adbGate.close();
    router.push("addtv");
  }
</script>

{#if wanted}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="gate-overlay" use:modal={{ onClose: () => adbGate.close() }} onclick={() => adbGate.close()}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="gate-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="{id}-title"
      aria-describedby="{id}-body"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <div class="gate-scroll">
        <h3 id="{id}-title">{wanted.name} needs ADB</h3>
        <p class="gate-body" id="{id}-body">
          {remoteTv
            ? "The Wi-Fi remote only sends buttons, text and app launches."
            : "Connect a TV over ADB first."}
        </p>

        {#if !matched && saved.length > 0}
          {#if remoteTv}
            <p class="gate-body">
              Choose the ADB connection for {remoteTv.name}. The app checks whether it's the same TV.
            </p>
          {/if}
          <div class="gate-list">
            {#each saved as d (savedDeviceKey(d))}
              <button
                type="button"
                class="gate-row"
                disabled={busyKey !== "" || session.applyInProgress}
                onclick={() => connect(d)}
              >
                <span class="msr" aria-hidden="true">tv</span>
                <span class="gate-copy">
                  <span class="gate-name">{d.name}</span>
                  <span class="mono gate-addr">{d.host}:{d.connectPort}</span>
                </span>
                <span class="gate-act">{busyKey === savedDeviceKey(d) ? "Connecting…" : "Connect"}</span>
              </button>
            {/each}
          </div>
        {/if}

        {#if error}
          <p class="gate-error" role="alert">{error}</p>
        {/if}
      </div>

      <div class="gate-actions">
        {#if matched}
          <button
            type="button"
            class="primary"
            disabled={busyKey !== "" || session.applyInProgress}
            onclick={() => connect(matched)}
          >
            {busyKey ? "Connecting…" : "Connect over ADB"}
          </button>
        {:else}
          <button type="button" class={saved.length > 0 ? "ghost" : "primary"} disabled={busyKey !== ""} onclick={setUp}>
            {saved.length > 0 ? "Set up another TV" : "Set up ADB"}
          </button>
        {/if}
        <button type="button" class="ghost" onclick={() => adbGate.close()}>Not now</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .gate-overlay {
    position: fixed;
    inset: 0;
    z-index: 540;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.6);
    overscroll-behavior: contain;
  }
  .gate-sheet {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--content-max);
    max-height: 86vh;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 22px max(20px, env(safe-area-inset-right)) calc(env(safe-area-inset-bottom) + 18px)
      max(20px, env(safe-area-inset-left));
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
  }
  .gate-sheet:focus {
    outline: none;
  }
  .gate-scroll {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    overflow-y: auto;
  }
  h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    color: var(--text);
  }
  .gate-body {
    margin: 0;
    font-size: 0.875rem;
    line-height: 1.45;
    color: var(--text-soft);
  }
  .gate-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .gate-row {
    width: 100%;
    min-height: 52px;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .gate-row:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
  .gate-row .msr {
    font-size: 20px;
    color: var(--muted);
    flex: none;
  }
  .gate-copy {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .gate-name {
    font-size: 0.875rem;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gate-addr {
    font-size: 0.6875rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .gate-act {
    flex: none;
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--accent);
  }
  .gate-error {
    margin: 0;
    font-size: 0.8125rem;
    line-height: 1.4;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  .gate-actions {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .gate-actions button {
    width: 100%;
    min-height: 48px;
  }
</style>
