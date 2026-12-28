<script lang="ts">
  // Under the Remote's volume buttons: the streamer reported that it doesn't pass
  // volume on over HDMI-CEC, so they can't change what you hear.
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { watchVolumeRoute, type VolumeRoute } from "../../../shared/volume-route";
  import ErrorNotice from "./ErrorNotice.svelte";
  import HelpSheet from "./HelpSheet.svelte";

  // `available`: ADB is connected to the TV this Remote controls. The keys may go over
  // either transport, but only ADB can read the setting.
  // `enqueue`: the Remote's press queue, so setup opens after the presses made before it.
  let { available, enqueue }: { available: boolean; enqueue: (work: () => Promise<void>) => void } = $props();

  let route = $state<VolumeRoute | null>(null);
  let opening = $state(false);
  let destroyed = false;
  let error = $state("");

  const serial = $derived(available && session.isConnected ? session.serial : "");

  $effect(() => {
    const target = serial;
    void session.generation;
    if (!target) return;
    const stop = untrack(() => watchVolumeRoute(() => api.volumeRoute(target), (blocked) => (route = blocked)));
    return () => {
      stop();
      error = "";
    };
  });

  // Setup still waiting in the queue isn't opened once Remote is closed.
  onDestroy(() => (destroyed = true));

  function openSetup() {
    if (opening || !serial || !route) return;
    const target = serial;
    const shieldSetup = route.shield_setup;
    const generation = session.generation;
    const current = () => !destroyed && serial === target && session.generation === generation;
    opening = true;
    error = "";
    enqueue(async () => {
      try {
        if (!current()) return;
        const r = await (shieldSetup ? api.openVolumeSetup(target) : api.openSettings(target));
        if (!r.ok && current()) error = r.message;
      } catch (e) {
        if (current()) error = String(e);
      } finally {
        opening = false;
      }
    });
  }
</script>

{#if serial && route}
  <div class="volume-note" data-testid="volume-route-note">
    <p role="status">Volume can't reach your TV.</p>
    <div class="volume-note-actions">
      <button class="volume-note-btn" type="button" disabled={opening} onclick={openSetup}>
        {route.shield_setup ? "Volume setup" : "Open Settings"}
      </button>
      <HelpSheet title="Volume help">
        {#if route.shield_setup}
          <p>HDMI-CEC volume control is off on this Shield. The Shield remote can still change the volume by infrared, but this app's volume buttons go through the Shield over HDMI-CEC.</p>
          <p>Volume setup opens the Shield's volume control setup on the TV. If your TV or receiver supports HDMI-CEC, choose it there.</p>
        {:else}
          <p>HDMI-CEC volume control is off. This app's volume buttons go through the streamer over HDMI-CEC.</p>
          <p>If your TV or receiver supports HDMI-CEC, turn it on in the streamer's settings.</p>
        {/if}
      </HelpSheet>
    </div>
    {#if error}
      <ErrorNotice {error} title={route.shield_setup ? "Couldn't open Volume setup" : "Couldn't open Settings"} />
    {/if}
  </div>
{/if}

<style>
  .volume-note {
    width: 100%;
    box-sizing: border-box;
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px 6px;
    border: 1px solid rgba(245, 181, 68, 0.3);
    border-radius: 12px;
    background: rgba(245, 181, 68, 0.06);
    color: var(--text-soft);
    font-size: 0.8125rem;
    line-height: 1.45;
  }
  .volume-note > p {
    margin: 0;
  }
  .volume-note-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 16px;
  }
  .volume-note-btn {
    min-height: 44px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-weight: 500;
    cursor: pointer;
  }
  .volume-note-btn:active {
    background: var(--surface-2);
  }
  .volume-note-btn:disabled {
    opacity: 0.6;
  }
</style>
