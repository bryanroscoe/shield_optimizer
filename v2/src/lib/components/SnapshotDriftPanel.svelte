<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { driftContextLine, driftItemSummary, driftKindTag } from "$lib/snapshot-restore";
  import type { SnapshotDriftReport } from "$lib/types";

  let {
    report = null,
    error = null,
    previewDisabled = false,
    onPreviewRestore,
    onDismiss,
  }: {
    report?: SnapshotDriftReport | null;
    error?: string | null;
    previewDisabled?: boolean;
    onPreviewRestore?: () => void;
    onDismiss?: () => void;
  } = $props();
</script>

{#if error}
  <div class="drift-panel drift-error" role="alert">
    <div class="drift-top">
      <div class="drift-error-text">
        <Icon name="warning" size={16} />
        <span>{error}</span>
      </div>
      {#if onDismiss}
        <button class="small-action subtle" onclick={onDismiss} aria-label="Dismiss drift check error">
          <Icon name="close" size={14} />
        </button>
      {/if}
    </div>
  </div>
{:else if report}
  {#if report.items.length === 0}
    <div class="callout callout-ok drift-clean" role="status" data-drift-status="clean">
      <Icon name="check_circle" size={16} />
      <span class="drift-clean-text">
        {report.device_name} matches '{report.snapshot_name}'.
      </span>
      {#if onDismiss}
        <button class="small-action subtle drift-dismiss" onclick={onDismiss} aria-label="Dismiss drift result">
          <Icon name="close" size={14} />
        </button>
      {/if}
    </div>
  {:else}
    {@const count = report.items.length}
    {@const ctx = driftContextLine(report)}
    <div class="drift-panel" role="region" aria-label="Drift check result" data-drift-status="drifted">
      <div class="drift-top">
        <div class="drift-heading-wrap">
          <strong class="drift-heading">
            {count} {count === 1 ? "change" : "changes"} since this snapshot
          </strong>
          {#if ctx}
            <span class="muted small mono drift-context">{ctx}</span>
          {/if}
        </div>
        {#if onDismiss}
          <button class="small-action subtle" onclick={onDismiss} aria-label="Dismiss drift result">
            <Icon name="close" size={14} />
          </button>
        {/if}
      </div>

      <ul class="drift-items" aria-label="Detected drift">
        {#each report.items as item (`${item.kind}:${item.key}`)}
          <li class="drift-item">
            <span class="drift-kind mono">{driftKindTag(item.kind)}</span>
            <span class="drift-detail">{driftItemSummary(item)}</span>
          </li>
        {/each}
      </ul>

      <div class="drift-footer">
        {#if onPreviewRestore}
          <button class="primary small-drift-btn" onclick={onPreviewRestore} disabled={previewDisabled}>
            <Icon name="restore" size={15} /> Preview restore…
          </button>
        {/if}
        <span class="muted small drift-footnote">
          Preview restore shows every change before anything runs. It never uninstalls apps.
        </span>
      </div>
    </div>
  {/if}
{/if}

<style>
  .drift-panel {
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
    padding: 0.75rem 0.9rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    text-align: left;
  }
  .drift-panel.drift-error {
    background: var(--danger-surface);
    border-color: var(--danger);
    color: var(--danger-text);
  }
  .drift-error-text {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.85rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .drift-clean {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    text-align: left;
  }
  .drift-clean-text {
    flex: 1;
    min-width: 0;
  }
  .drift-dismiss {
    margin-left: auto;
    flex: none;
  }
  .drift-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.6rem;
  }
  .drift-heading-wrap {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
  }
  .drift-heading {
    font-size: 0.9rem;
    color: var(--fg);
  }
  .drift-context {
    overflow-wrap: anywhere;
  }
  .drift-items {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }
  .drift-item {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    font-size: 0.83rem;
    line-height: 1.4;
  }
  .drift-kind {
    flex: none;
    font-size: 0.68rem;
    font-weight: 600;
    letter-spacing: 0.05em;
    padding: 0.1rem 0.38rem;
    border-radius: var(--radius-sm);
    background: var(--bg-muted);
    color: var(--fg-secondary);
  }
  .drift-detail {
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--fg);
  }
  .drift-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.65rem;
    margin-top: 0.1rem;
  }
  .small-drift-btn {
    padding: 0.35rem 0.7rem;
    font-size: 0.82rem;
  }
  .drift-footnote {
    line-height: 1.4;
  }
  .small-action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.25rem 0.45rem;
    font-size: 0.78rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--fg-muted);
    cursor: pointer;
    flex: none;
  }
  .small-action:hover:not(:disabled) {
    color: var(--fg);
    border-color: var(--fg-muted);
  }
</style>
