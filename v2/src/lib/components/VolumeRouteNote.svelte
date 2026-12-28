<script lang="ts">
  // Under the Remote's volume buttons: the streamer reported that it doesn't pass
  // volume on over HDMI-CEC, so they can't change what you hear.
  import { untrack } from "svelte";
  import { api } from "$lib/api";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import { watchVolumeRoute, type VolumeRoute } from "../../../shared/volume-route";

  let {
    serial,
    active,
    hardwareId,
    onOpen,
  }: {
    serial: string;
    active: boolean;
    hardwareId: string | null;
    /// Open the Shield's volume setup, or Settings when it has none, in the Remote's order.
    onOpen: (shieldSetup: boolean) => void;
  } = $props();

  let route = $state<VolumeRoute | null>(null);

  $effect(() => {
    const target = serial;
    // The same address can start answering as another TV.
    void hardwareId;
    if (!target || !active) return;
    return untrack(() => watchVolumeRoute(() => api.volumeRoute(target), (blocked) => (route = blocked)));
  });
</script>

{#if route}
  {@const shieldSetup = route.shield_setup}
  <div class="volume-note" role="status" data-testid="volume-route-note">
    <HelpTip label="Volume can't reach your TV">
      {#if shieldSetup}
        <p>HDMI-CEC volume control is off on this Shield. The Shield remote can still change the volume by infrared, but this app's volume buttons go through the Shield over HDMI-CEC.</p>
        <p>Volume setup opens the Shield's volume control setup on the TV. If your TV or receiver supports HDMI-CEC, choose it there.</p>
      {:else}
        <p>HDMI-CEC volume control is off. This app's volume buttons go through the streamer over HDMI-CEC.</p>
        <p>If your TV or receiver supports HDMI-CEC, turn it on in the streamer's settings.</p>
      {/if}
    </HelpTip>
    <button class="small-action" onclick={() => onOpen(shieldSetup)}>
      {shieldSetup ? "Volume setup" : "Open Settings"}
    </button>
  </div>
{/if}

<style>
  .volume-note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.35rem 0.6rem;
    padding: 0.35rem 0.4rem 0.35rem 0.65rem;
    border: 1px solid var(--warn-border);
    border-radius: 8px;
    background: var(--warn-surface);
  }
  .volume-note :global(.help-title) {
    font-size: 0.82rem;
    font-weight: 500;
  }
  .small-action {
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
  }
</style>
