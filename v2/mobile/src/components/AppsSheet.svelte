<script lang="ts">
  import { untrack } from "svelte";
  import { modal } from "../lib/modal";
  import {
    appIcons,
    cssIconBackground,
    iconFallbackColor,
    iconInitial,
  } from "../lib/appIcons.svelte";
  import { readDate, type TvAppList } from "../lib/tvApps";
  import {
    appLabel,
    COMMON_TV_APPS,
    commonAppName,
    filterApps,
    isValidPackageId,
    MAX_PINS,
    type LaunchableRow,
  } from "../../../shared/remote-shortcuts";

  /// The Remote's Apps sheet: tap an app to open it on the TV, or pin it to
  /// Remote. Over ADB it lists the TV's own apps. Without ADB it shows the list
  /// last read from this TV, dated, or common TV apps when there is none.
  let {
    apps,
    savedApps = null,
    loading,
    error,
    pins,
    message,
    remoteOnly = false,
    adbDown = false,
    scopeId = null,
    onOpen,
    onPin,
    onRefresh,
    onClose,
    onSwitchToAdb,
  }: {
    apps: LaunchableRow[] | null;
    savedApps?: TvAppList | null;
    loading: boolean;
    error: string;
    pins: string[];
    message: string;
    remoteOnly?: boolean;
    /// ADB is set up for this TV but not connected right now.
    adbDown?: boolean;
    scopeId?: string | null;
    onOpen: (pkg: string) => void;
    onPin: (pkg: string) => void;
    onRefresh: () => void;
    onClose: () => void;
    onSwitchToAdb?: () => void;
  } = $props();

  const id = $props.id();
  let query = $state("");
  let customPkg = $state("");
  let cleanCustomPkg = $derived(customPkg.trim());
  let customValid = $derived(isValidPackageId(cleanCustomPkg));
  let customPinned = $derived(pins.includes(cleanCustomPkg));

  let listed = $derived<readonly LaunchableRow[]>(
    remoteOnly ? (savedApps?.apps ?? COMMON_TV_APPS) : (apps ?? []),
  );
  // Rows pinned when the sheet opened stay on top until it closes, so pinning
  // and unpinning never moves the row under the finger.
  let topPackages = $state(untrack(() => [...pins]));
  let topApps = $derived(
    topPackages.map(
      (pkg) => listed.find((app) => app.package === pkg) ?? { package: pkg, name: commonAppName(pkg) },
    ),
  );
  let topShown = $derived(filterApps(topApps, query));
  let listShown = $derived(filterApps(listed.filter((app) => !topPackages.includes(app.package)), query));

  function toggleCustom() {
    if (!customValid) return;
    const pkg = cleanCustomPkg;
    const wasPinned = customPinned;
    onPin(pkg);
    if (wasPinned || !pins.includes(pkg)) return;
    customPkg = "";
    if (!topPackages.includes(pkg) && !listed.some((app) => app.package === pkg)) {
      topPackages = [...topPackages, pkg];
    }
  }
</script>

{#snippet row(app: LaunchableRow)}
  {@const pinned = pins.includes(app.package)}
  {@const label = appLabel(app)}
  {@const icon = appIcons.get(scopeId, app.package)}
  <li class="app-item" data-app={app.package}>
    <button class="app-open" onclick={() => onOpen(app.package)} aria-label={`Open ${label}`}>
      <span
        class="app-badge"
        style:background={icon ? cssIconBackground(icon.background) : iconFallbackColor(app.package)}
        aria-hidden="true"
      >
        {#if icon}
          <img class="app-badge-img" src={icon.dataUrl} alt="" />
        {:else}
          <span class="app-badge-initial">{iconInitial(app.package, label)}</span>
        {/if}
      </span>
      <span class="app-text">
        <span class="app-name">{label}</span>
        {#if app.name}<span class="mono app-pkg">{app.package}</span>{/if}
      </span>
    </button>
    <button
      class="app-pin"
      class:pinned
      onclick={() => onPin(app.package)}
      aria-label={`${pinned ? "Unpin" : "Pin"} ${label}`}
    >{pinned ? "Unpin" : "Pin"}</button>
  </li>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="apps-overlay" use:modal={{ onClose }} onclick={onClose}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="apps-sheet"
    role="dialog"
    aria-modal="true"
    aria-labelledby="{id}-title"
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <div class="apps-head">
      <h3 id="{id}-title">Open an app</h3>
      <span class="pin-count">{pins.length} of {MAX_PINS} pinned to Remote</span>
    </div>
    <input
      class="apps-search"
      type="search"
      placeholder="Search apps"
      aria-label="Search apps"
      bind:value={query}
    />
    <div class="apps-scroll">
      {#if topShown.length > 0}
        <h4 class="apps-section-label">Pinned to Remote</h4>
        <ul class="apps-list" data-section="pinned">
          {#each topShown as app (app.package)}{@render row(app)}{/each}
        </ul>
      {/if}

      {#if listShown.length > 0 || !query.trim()}
        <h4 class="apps-section-label">
          {remoteOnly && !savedApps ? "Common TV apps" : "Apps on this TV"}
        </h4>
      {/if}
      {#if remoteOnly && !query.trim()}
        <div class="remote-apps-note">
          <p class="apps-note">
            {#if savedApps}
              Read over ADB on {readDate(savedApps.readAt)}. Apps may have changed since.
            {:else if adbDown}
              ADB isn't connected. Some of these may not be installed.
            {:else}
              The Wi-Fi remote can't read this TV's apps. Some of these may not be installed.
            {/if}
          </p>
          {#if onSwitchToAdb}
            <button
              type="button"
              class="ghost small switch-adb-btn"
              onclick={onSwitchToAdb}
            >
              {adbDown ? "Reconnect ADB" : "Connect ADB"}
            </button>
          {/if}
        </div>
      {/if}
      {#if !remoteOnly && loading && !apps}
        <p class="apps-note" role="status">Reading the TV's apps…</p>
      {:else if !remoteOnly && error}
        <p class="apps-error" role="alert">Couldn't list the TV's apps. {error}</p>
        <button class="ghost apps-retry" onclick={onRefresh}>Try again</button>
      {:else if !remoteOnly && apps && apps.length === 0}
        <p class="apps-note">The TV didn't list any apps it can open.</p>
      {:else if listShown.length > 0}
        <ul class="apps-list">
          {#each listShown as app (app.package)}{@render row(app)}{/each}
        </ul>
      {:else if query.trim() && topShown.length === 0}
        <p class="apps-note">No app matches "{query.trim()}".</p>
      {/if}

      <div class="custom-pkg-box">
        <h4 class="apps-section-label">Custom package ID</h4>
        <div class="custom-pkg-row">
          <input
            type="text"
            class="custom-pkg-input mono"
            placeholder="com.example.app"
            aria-label="Package ID"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            bind:value={customPkg}
          />
          <button
            type="button"
            class="app-pin"
            disabled={!customValid}
            onclick={() => onOpen(cleanCustomPkg)}
          >Open</button>
          <button
            type="button"
            class="app-pin"
            class:pinned={customPinned}
            disabled={!customValid}
            onclick={toggleCustom}
          >{customPinned ? "Unpin" : "Pin"}</button>
        </div>
      </div>
    </div>
    <p class="apps-message" role="status">{message}</p>
    <button type="button" class="ghost apps-done" onclick={onClose}>Done</button>
  </div>
</div>

<style>
  .apps-overlay {
    position: fixed;
    inset: 0;
    z-index: 500;
    display: flex;
    align-items: flex-end;
    background: rgba(0, 0, 0, 0.6);
    overscroll-behavior: contain;
  }
  .apps-sheet {
    box-sizing: border-box;
    width: 100%;
    max-width: var(--content-max);
    max-height: 85vh;
    margin-inline: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow: hidden;
    padding: 20px max(20px, env(safe-area-inset-right)) calc(env(safe-area-inset-bottom) + 18px)
      max(20px, env(safe-area-inset-left));
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
  }
  .apps-sheet:focus {
    outline: none;
  }
  .apps-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: 4px 12px;
  }
  h3 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    color: var(--text);
  }
  .pin-count,
  .apps-note,
  .apps-message {
    color: var(--text-soft);
    font-size: 0.8125rem;
    margin: 0;
  }
  .apps-message {
    min-height: 1.4em;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .apps-error {
    color: var(--danger);
    font-size: 0.8125rem;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .apps-search {
    box-sizing: border-box;
    width: 100%;
    min-height: 44px;
  }
  .apps-scroll {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior-y: contain;
  }
  .apps-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .app-item {
    display: flex;
    align-items: center;
    gap: 8px;
    border-bottom: 1px solid var(--line);
  }
  .app-open {
    flex: 1 1 auto;
    min-width: 0;
    min-height: 52px;
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 10px;
    padding: 6px 4px;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .app-badge {
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: var(--surface);
  }
  .app-badge-img {
    width: 100%;
    height: 100%;
    display: block;
    object-fit: cover;
  }
  .app-badge-initial {
    font-size: 13px;
    font-weight: 700;
    line-height: 1;
    color: var(--text);
  }
  .app-text {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
  }
  .app-name {
    font-size: 0.9375rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .app-pkg {
    font-size: 0.6875rem;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .app-pin {
    flex: none;
    min-height: 44px;
    min-width: 64px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: transparent;
    color: var(--text);
    font-family: var(--sans);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }
  .app-pin.pinned {
    border-color: var(--accent);
    color: var(--accent);
  }
  .app-pin:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .app-open:focus-visible,
  .app-pin:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 8px;
  }
  .apps-retry,
  .apps-done {
    flex: none;
    width: 100%;
    min-height: 48px;
  }
  .remote-apps-note {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    margin-bottom: 10px;
    border-radius: 12px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .switch-adb-btn {
    align-self: flex-start;
    min-height: 44px;
    padding: 0 14px;
  }
  .apps-section-label {
    margin: 10px 0 4px;
    line-height: 1.4;
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .custom-pkg-box {
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .custom-pkg-row {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .custom-pkg-input {
    flex: 1 1 150px;
    min-width: 0;
    min-height: 44px;
    padding: 0 10px;
    font-size: 13px;
  }
</style>
