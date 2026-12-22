<script lang="ts">
  import { modal } from "../lib/modal";
  import type { WhatsNewRelease } from "../lib/whatsNew";

  let {
    open,
    runningVersion,
    mode = "arrival",
    releases,
    onClose,
  }: {
    open: boolean;
    runningVersion: string;
    mode?: "arrival" | "history";
    releases: WhatsNewRelease[];
    onClose: () => void;
  } = $props();

  const id = $props.id();
  const currentRelease = $derived(
    releases.find((r) => r.version === runningVersion) ?? null,
  );
  const previousReleases = $derived(
    releases.filter((r) => r.version !== runningVersion),
  );
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="wn-overlay" use:modal={{ onClose }} onclick={onClose}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="wn-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="{id}-title"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <div class="wn-head">
        <div class="wn-icon" aria-hidden="true">
          <span class="msr">star</span>
        </div>
        <div class="wn-head-copy">
          <h3 id="{id}-title">
            {mode === "arrival" ? `What's new in v${runningVersion}` : "What's new"}
          </h3>
          <p class="wn-sub">
            {mode === "arrival"
              ? "Highlights from this update"
              : `Running v${runningVersion}`}
          </p>
        </div>
        <button type="button" class="wn-close" aria-label="Close" onclick={onClose}>
          <span class="msr" aria-hidden="true">close</span>
        </button>
      </div>

      <div class="wn-scroll">
        {#if mode === "arrival"}
          {#if currentRelease}
            {#each currentRelease.sections as section, si (si)}
              <div class="wn-section">
                {#if section.heading}
                  <h4 class="wn-section-title">{section.heading}</h4>
                {/if}
                <ul class="wn-list">
                  {#each section.items as item, ii (ii)}
                    <li>{item}</li>
                  {/each}
                </ul>
              </div>
            {/each}
          {:else}
            <p class="wn-empty">No release notes are bundled for v{runningVersion}.</p>
          {/if}

          {#if previousReleases.length > 0}
            <details class="wn-prev">
              <summary>Previous updates</summary>
              {#each previousReleases as rel (rel.version)}
                <div class="wn-release-block">
                  <div class="wn-release-head">
                    <span class="mono wn-ver">v{rel.version}</span>
                  </div>
                  {#each rel.sections as section, si (si)}
                    <div class="wn-section">
                      {#if section.heading}
                        <h4 class="wn-section-title">{section.heading}</h4>
                      {/if}
                      <ul class="wn-list">
                        {#each section.items as item, ii (ii)}
                          <li>{item}</li>
                        {/each}
                      </ul>
                    </div>
                  {/each}
                </div>
              {/each}
            </details>
          {/if}
        {:else if releases.length === 0}
          <p class="wn-empty">No release notes are bundled in this build.</p>
        {:else}
          {#each releases as rel (rel.version)}
            <div class="wn-release-block" class:current={rel.version === runningVersion}>
              <div class="wn-release-head">
                <span class="mono wn-ver">v{rel.version}</span>
                {#if rel.version === runningVersion}
                  <span class="wn-badge">Current</span>
                {/if}
              </div>
              {#each rel.sections as section, si (si)}
                <div class="wn-section">
                  {#if section.heading}
                    <h4 class="wn-section-title">{section.heading}</h4>
                  {/if}
                  <ul class="wn-list">
                    {#each section.items as item, ii (ii)}
                      <li>{item}</li>
                    {/each}
                  </ul>
                </div>
              {/each}
            </div>
          {/each}
        {/if}
      </div>

      <button type="button" class="primary wn-done" onclick={onClose}>
        {mode === "arrival" ? "Got it" : "Done"}
      </button>
    </div>
  </div>
{/if}

<style>
  .wn-overlay {
    position: fixed;
    inset: 0;
    z-index: 520;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.62);
    overscroll-behavior: contain;
  }
  .wn-sheet {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--content-max);
    max-height: 85vh;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow: hidden;
    padding: 20px max(22px, env(safe-area-inset-right)) calc(env(safe-area-inset-bottom) + 18px)
      max(22px, env(safe-area-inset-left));
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
    animation: wnSheetUp 0.22s ease-out;
  }
  .wn-sheet:focus {
    outline: none;
  }
  .wn-head {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
  }
  .wn-icon {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    background: var(--accent);
    color: var(--accent-ink);
    display: grid;
    place-items: center;
    flex: none;
  }
  .wn-icon .msr {
    font-size: 22px;
  }
  .wn-head-copy {
    flex: 1;
    min-width: 0;
  }
  h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .wn-sub {
    margin: 2px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .wn-close {
    width: 44px;
    height: 44px;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--muted);
    display: grid;
    place-items: center;
    cursor: pointer;
    flex: none;
  }
  .wn-close:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .wn-scroll {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior-y: contain;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .wn-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .wn-section-title {
    margin: 0;
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .wn-list {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--text-soft);
    font-size: 0.875rem;
    line-height: 1.48;
  }
  .wn-empty {
    margin: 0;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .wn-prev {
    border-top: 1px solid var(--line);
    padding-top: 12px;
  }
  .wn-prev summary {
    min-height: 36px;
    display: flex;
    align-items: center;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-soft);
    cursor: pointer;
  }
  .wn-release-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-top: 10px;
  }
  .wn-release-block:first-child {
    margin-top: 0;
  }
  .wn-release-block.current {
    border-color: var(--accent);
  }
  .wn-release-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .wn-ver {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
  }
  .wn-badge {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent);
    border: 1px solid var(--accent);
    border-radius: 6px;
    padding: 2px 6px;
  }
  .wn-done {
    flex: none;
    width: 100%;
    min-height: 48px;
    margin-top: 2px;
    font-size: 0.9375rem;
  }
  @keyframes wnSheetUp {
    from {
      transform: translateY(100%);
    }
    to {
      transform: translateY(0);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .wn-sheet {
      animation: none;
    }
  }
</style>
