<script lang="ts">
  // The connected TV's support tier: a compact badge, with its explanation
  // behind a "?" help sheet only when there is something to explain (beta
  // reports, an unverified model). An unsupported TV keeps a prominent banner
  // with its reason on screen. Informational only — it never gates an action.
  // `unknown` says "not verified", nothing more.
  import { TIER_LABEL, supportLine, type SupportInfo } from "../../../shared/support";
  import HelpSheet from "./HelpSheet.svelte";

  let { support }: { support: SupportInfo } = $props();

  const line = $derived(supportLine(support));
  const icon = $derived(
    support.tier === "not_supported"
      ? "block"
      : support.tier === "beta"
        ? "report"
        : support.tier === "unknown"
          ? "help"
          : "check_circle",
  );
  // "Fully supported" and a note-less "Supported" say all there is in the badge.
  const helpTitle = $derived(
    support.tier === "beta"
      ? "About beta support"
      : support.tier === "unknown"
        ? "About unverified TVs"
        : support.tier === "supported" && support.note
          ? "About support"
          : null,
  );
</script>

{#if support.tier === "not_supported"}
  <div class="support-banner" role="alert" data-tier={support.tier}>
    <span class="msr" aria-hidden="true">{icon}</span>
    <div class="sb-body">
      <span class="tier-badge not_supported">{TIER_LABEL[support.tier]}</span>
      <span class="sb-line">{line}</span>
    </div>
  </div>
{:else}
  <div class="support-row" data-tier={support.tier}>
    <span class={`tier-badge ${support.tier}`}>
      <span class="msr" aria-hidden="true">{icon}</span>{TIER_LABEL[support.tier]}
    </span>
    {#if helpTitle}
      <HelpSheet title={helpTitle}>
        <p>{line}</p>
        <p>The support level is informational. It doesn't change what the app lets you do on this TV.</p>
      </HelpSheet>
    {/if}
  </div>
{/if}

<style>
  .support-banner {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 14px 16px;
    border-radius: 16px;
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
    color: var(--text);
    font-size: 13px;
    line-height: 1.45;
    margin-bottom: 8px;
  }
  .support-banner > .msr {
    color: var(--danger);
    font-size: 22px;
    flex: none;
  }
  .sb-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sb-line {
    font-weight: 600;
  }
  .support-row {
    display: flex;
    align-items: center;
    gap: 4px 12px;
    flex-wrap: wrap;
    min-height: 32px;
    margin-bottom: 8px;
  }
  .tier-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    white-space: nowrap;
    border: 1px solid var(--line);
    background: var(--surface-2);
    color: var(--muted);
    flex: none;
  }
  .support-banner .tier-badge {
    align-self: flex-start;
  }
  .tier-badge .msr {
    font-size: 14px;
  }
  .tier-badge.fully_supported,
  .tier-badge.supported {
    color: var(--teal);
    border-color: color-mix(in srgb, var(--teal) 35%, transparent);
  }
  .tier-badge.beta {
    color: var(--amber);
    border-color: color-mix(in srgb, var(--amber) 35%, transparent);
  }
  .tier-badge.not_supported {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
  }
</style>
