<script lang="ts">
  import { untrack } from "svelte";
  import {
    appIcons,
    cssIconBackground,
    iconFallbackColor,
    iconInitial,
  } from "../lib/appIcons.svelte";

  /// The Remote's app shortcuts: a tile per pinned app, in pin order, then the
  /// button that opens the Apps sheet. Tiles show the TV's own app icon when it
  /// was read for this verified hardware ID, or a tinted initial.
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

  const COLUMNS = 4;
  // With no tile beside it, the sheet button is one slim row.
  const slim = $derived(pins.length % COLUMNS === 0);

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

<section class="apps-dock" aria-label="Apps" style:--columns={COLUMNS} data-shortcuts>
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
      <span class="dock-label">
        {#each label.split(".") as part, i}{#if i > 0}.<wbr />{/if}{part}{/each}
      </span>
    </button>
  {/each}
  <button
    type="button"
    class="dock-tile apps-key"
    class:slim
    onclick={onOpenApps}
    aria-haspopup="dialog"
    aria-expanded={appsOpen}
  >
    <span class="dock-icon apps-key-icon">
      <span class="msr" aria-hidden="true">add</span>
    </span>
    <span class="dock-label">{pins.length === 0 ? "Open or pin an app" : "More apps"}</span>
  </button>
</section>

<style>
  .apps-dock {
    --gap: 6px;
    display: grid;
    /* Four across; three on a 320px phone and fewer at large text, so a long word fits. */
    grid-template-columns: repeat(
      auto-fill,
      minmax(
        min(100%, max(4.1rem, (100% - (var(--columns) - 1) * var(--gap)) / var(--columns))),
        1fr
      )
    );
    gap: var(--gap);
    width: 100%;
  }
  .dock-tile {
    box-sizing: border-box;
    min-width: 0;
    min-height: 44px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 7px 0 6px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
    color: var(--text);
    font-family: var(--sans);
    text-align: center;
    cursor: pointer;
  }
  .dock-tile:active {
    background: var(--surface-2);
  }
  .dock-tile:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .dock-icon {
    flex: none;
    box-sizing: border-box;
    width: 36px;
    height: 36px;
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
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border-color: color-mix(in srgb, var(--accent) 28%, transparent);
    color: var(--accent);
  }
  .apps-key-icon .msr {
    font-size: 20px;
  }
  .dock-label {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    overflow: hidden;
    max-width: 100%;
    font-size: 0.6875rem;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.02em;
    color: var(--text-soft);
    overflow-wrap: break-word;
  }
  .apps-key .dock-label {
    color: var(--text);
  }
  .apps-key.slim {
    grid-column: 1 / -1;
    flex-direction: row;
    justify-content: center;
    gap: 10px;
    padding: 5px 12px;
  }
  .apps-key.slim .dock-icon {
    width: 32px;
    height: 32px;
  }
  .apps-key.slim .dock-label {
    font-size: 0.8125rem;
  }
</style>
