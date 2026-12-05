<script lang="ts">
  // Nonblocking: the phone is on mobile data alone, so the TV on the local
  // network can't be found or reached. Every button stays usable; manual entry
  // may still reach a TV some other way.
  import { phoneNetwork } from "../lib/phoneNetwork.svelte";
</script>

{#if phoneNetwork.cellularOnly}
  <div class="callout cellular" role="status" data-cellular-notice>
    <span class="msr" aria-hidden="true">wifi_off</span>
    <span>
      <span class="soft">Your phone is using mobile data only.</span>
      Connect your phone and TV to the same <span class="nowrap">Wi-Fi</span>, or to another local network they share.
    </span>
  </div>
{/if}

<style>
  /* Also sits in the centered connecting column; it reads as a left-aligned card there too. */
  .cellular {
    align-self: stretch;
    text-align: left;
    background: color-mix(in srgb, var(--amber) 9%, transparent);
    border: 1px solid color-mix(in srgb, var(--amber) 35%, transparent);
  }
  .nowrap {
    white-space: nowrap;
  }
  .cellular .msr {
    color: var(--amber);
  }
</style>
