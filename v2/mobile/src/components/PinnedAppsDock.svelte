<script lang="ts">
  import { untrack } from "svelte";
  import { MAX_PINS } from "../../../shared/remote-shortcuts";
  import {
    appIcons,
    cssIconBackground,
    iconFallbackColor,
    iconInitial,
  } from "../lib/appIcons.svelte";

  /// Pinned app shortcuts dock for the Remote screen: renders real cached TV
  /// app icons when available (strictly scoped by verified hardware ID), with
  /// tinted monogram tiles as fallback, ordered by `pins`.
  let {
    pins,
    scopeId = null,
    adbSerial = null,
    adbGeneration = 0,
    labelFor,
    appsOpen = false,
    onLaunch,
    onOpenApps,
  }: {
    pins: string[];
    scopeId?: string | null;
    adbSerial?: string | null;
    adbGeneration?: number;
    labelFor: (pkg: string) => string;
    appsOpen?: boolean;
    onLaunch: (pkg: string) => void;
    onOpenApps: () => void;
  } = $props();

  $effect(() => {
    const scope = scopeId;
    const serial = adbSerial;
    const generation = adbGeneration;
    const list = [...pins];
    if (serial && list.length > 0) {
      untrack(() => appIcons.ensureIcons(scope, serial, generation, list));
    }
  });
</script>

<section class="apps-dock" aria-label="Pinned apps" data-shortcuts>
  <div class="apps-dock-head">
    <span class="apps-dock-title">Pinned apps</span>
    <span class="apps-dock-count">{pins.length} / {MAX_PINS}</span>
  </div>
  <div class="dock-row">
    {#each pins as pkg (pkg)}
      {@const label = labelFor(pkg)}
      {@const icon = appIcons.get(scopeId, pkg)}
      <button
        type="button"
        class="dock-tile"
        onclick={() => onLaunch(pkg)}
        aria-label={`Open ${label}`}
      >
        <span
          class="dock-icon"
          style:background={icon ? cssIconBackground(icon.background) : iconFallbackColor(pkg)}
        >
          {#if icon}
            <img class="dock-icon-img" src={icon.dataUrl} alt="" />
          {:else}
            <span class="dock-icon-fallback" aria-hidden="true">{iconInitial(pkg, label)}</span>
          {/if}
        </span>
        <span class="dock-label">{label}</span>
      </button>
    {/each}
    <button
      type="button"
      class="dock-tile apps-key"
      onclick={onOpenApps}
      aria-haspopup="dialog"
      aria-expanded={appsOpen}
    >
      <span class="dock-icon apps-key-icon">
        <span class="msr" aria-hidden="true">smart_display</span>
      </span>
      <span class="dock-label">Open app</span>
    </button>
  </div>
</section>

<style>
  .apps-dock {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px 9px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    box-sizing: border-box;
    width: 100%;
  }
  .apps-dock-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    padding-inline: 2px;
  }
  .apps-dock-title {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .apps-dock-count {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
  }
  .dock-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: stretch;
  }
  .dock-tile {
    box-sizing: border-box;
    flex: 1 1 auto;
    min-width: min(100%, 4.25rem);
    max-width: 100%;
    min-height: 44px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    gap: 5px;
    padding: 7px 4px 6px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--text);
    font-family: var(--sans);
    text-align: center;
    cursor: pointer;
  }
  .dock-tile:active {
    transform: translateY(1px);
  }
  .dock-tile:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .dock-icon {
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 10px;
    display: grid;
    place-items: center;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: var(--surface);
  }
  .dock-icon-img {
    width: 100%;
    height: 100%;
    display: block;
    object-fit: cover;
  }
  .dock-icon-fallback {
    font-size: 16px;
    font-weight: 700;
    line-height: 1;
    color: var(--text);
    letter-spacing: -0.02em;
  }
  .apps-key-icon {
    background: rgba(201, 242, 78, 0.12);
    border-color: rgba(201, 242, 78, 0.28);
    color: var(--accent);
  }
  .apps-key-icon .msr {
    font-size: 20px;
  }
  .dock-label {
    max-width: 100%;
    font-size: 0.6875rem;
    font-weight: 600;
    line-height: 1.2;
    color: var(--text-soft);
    white-space: normal;
    word-break: normal;
    overflow-wrap: break-word;
  }
  .apps-key .dock-label {
    color: var(--text);
  }
</style>
