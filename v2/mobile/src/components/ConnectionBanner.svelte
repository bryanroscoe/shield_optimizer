<script lang="ts">
  // Global connection strip. Lives in App so every connected screen shows the
  // same honest state during a drop: a silent redial first, then a banner with
  // the two things a user can do — retry this TV, or switch to another.
  import { untrack } from "svelte";
  import { session } from "../lib/session.svelte";
  import { isSavedTvIdentityFailure } from "../lib/connectFailure";
  import { phoneNetwork } from "../lib/phoneNetwork.svelte";

  let { onSwitch }: { onSwitch: () => void } = $props();

  let reconnecting = $state(false);
  const isReachabilityLoss = $derived(
    !isSavedTvIdentityFailure(session.reconnectFailure) &&
      !/authorization|declined|denied/i.test(session.reconnectFailure),
  );
  const networkHint = $derived(
    session.connectedDevice && session.liveness === "lost" && isReachabilityLoss
      ? phoneNetwork.hintForHost(session.host)
      : null,
  );

  $effect(() => {
    if (session.connectedDevice && session.liveness === "lost") {
      return untrack(() => phoneNetwork.watchDuringLoss());
    }
  });

  async function reconnect() {
    if (reconnecting) return;
    reconnecting = true;
    try {
      void phoneNetwork.refresh();
      await session.reconnect({ allowWake: true });
    } catch {
      // session.liveness already reflects the failure
    } finally {
      reconnecting = false;
    }
  }
</script>

{#if session.connectedDevice && session.liveness === "reconnecting"}
  <div class="conn-banner" role="status">
    <span class="msr pending">wifi_find</span>
    <span class="cb-text">{session.deviceLabel} isn't responding. Reconnecting…</span>
  </div>
{:else if session.connectedDevice && reconnecting && session.liveness === "connecting"}
  <div class="conn-banner" role="status">
    <span class="msr pending">wifi_find</span>
    <span class="cb-text">Reconnecting to {session.deviceLabel}…</span>
  </div>
{:else if session.connectedDevice && session.liveness === "lost"}
  <div class="conn-banner lost" role="alert">
    <span class="msr">wifi_off</span>
    <span class="cb-text">
      {session.reconnectFailure || `Lost ${session.deviceLabel} (${session.host}).`}
      {#if networkHint}
        <span
          class="cb-cellular"
          data-network-hint={networkHint.kind}
          data-cellular-notice={networkHint.kind === "cellular_only" ? "" : undefined}
        >{networkHint.message}</span>
      {/if}
    </span>
    <button class="cb-btn ghost" onclick={onSwitch}>Switch TV</button>
    <button class="cb-btn" disabled={reconnecting} onclick={reconnect}>
      {reconnecting ? "…" : "Retry"}
    </button>
  </div>
{/if}

<style>
  .conn-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--surface-2);
    border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.45);
  }
  .conn-banner.lost {
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }
  .conn-banner .msr {
    font-size: 20px;
    flex: none;
    color: var(--danger);
  }
  .conn-banner .msr.pending {
    color: var(--accent);
    animation: cb-pulse 1s ease-in-out infinite;
  }
  @keyframes cb-pulse {
    50% {
      opacity: 0.35;
    }
  }
  .cb-text {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-soft);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cb-cellular {
    display: block;
    margin-top: 2px;
    color: var(--amber);
  }
  .cb-btn {
    flex: none;
    background: var(--accent);
    color: var(--accent-ink);
    border: none;
    border-radius: 10px;
    padding: 8px 12px;
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 700;
    min-height: 36px;
  }
  .cb-btn.ghost {
    background: transparent;
    color: var(--text);
    border: 1px solid var(--line);
  }
  .cb-btn:disabled {
    opacity: 0.6;
  }
</style>
