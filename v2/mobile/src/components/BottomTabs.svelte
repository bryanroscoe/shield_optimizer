<script lang="ts">
  import type { Screen } from "../lib/router.svelte";
  import { adbGate } from "../lib/adbGate.svelte";
  import { session } from "../lib/session.svelte";

  // Tabs map directly to router screens. The Home tab routes to "dashboard";
  // the router has no "home" screen. `active` is the current screen so
  // highlighting is correct.
  let { active, navigate }: { active: Screen; navigate: (tab: Screen) => void } =
    $props();

  const tabs: { id: Screen; icon: string; label: string; center?: boolean }[] = [
    { id: "dashboard", icon: "grid_view", label: "Home" },
    { id: "apps", icon: "apps", label: "Apps" },
    { id: "remote", icon: "settings_remote", label: "Remote", center: true },
    { id: "tweaks", icon: "tune", label: "Tweaks" },
    { id: "more", icon: "more_horiz", label: "More" },
  ];
</script>

<nav class="bottom-tabs" aria-label="Main">
  {#each tabs as tab (tab.id)}
    {@const needsAdb = adbGate.blocks(tab.id)}
    <button
      class="tab-btn"
      class:center-tab={tab.center}
      class:active={active === tab.id}
      class:needs-adb={needsAdb}
      class:locked={session.applyInProgress}
      disabled={session.applyInProgress}
      aria-disabled={session.applyInProgress}
      aria-current={active === tab.id ? "page" : undefined}
      aria-label={needsAdb ? `${tab.label}, needs ADB` : undefined}
      onclick={() => navigate(tab.id)}
    >
      {#if tab.center}
        <span class="center-icon-badge" aria-hidden="true">
          <span class="msr" class:fill={active === tab.id}>{tab.icon}</span>
        </span>
      {:else}
        <span class="tab-icon" aria-hidden="true">
          <span class="msr" class:fill={active === tab.id}>{tab.icon}</span>
          {#if needsAdb}<span class="msr fill tab-lock">lock</span>{/if}
        </span>
      {/if}
      <span class="tab-label">{tab.label}</span>
    </button>
  {/each}
</nav>

<style>
  /* Five equal columns that always fit: at 150% text a phone is ~275 CSS px
     wide. A label that still runs out of room ellipsizes; its full text stays
     the button's accessible name. */
  .bottom-tabs {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    background: rgba(11, 13, 16, 0.95);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border-top: 1px solid rgba(255, 255, 255, 0.07);
    display: flex;
    align-items: flex-end;
    padding: 6px max(8px, env(safe-area-inset-right), calc((100% - var(--content-max)) / 2))
      calc(env(safe-area-inset-bottom) + 8px)
      max(8px, env(safe-area-inset-left), calc((100% - var(--content-max)) / 2));
    box-sizing: border-box;
    z-index: 10;
  }

  .tab-btn {
    flex: 1 1 0;
    min-width: 0;
    min-height: 44px;
    background: transparent;
    border: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    color: var(--dim);
    cursor: pointer;
    font-family: var(--sans);
    font-size: 10px;
    font-weight: 500;
    padding: 4px 2px;
    box-sizing: border-box;
  }

  .tab-btn.active {
    color: var(--accent);
    font-weight: 600;
  }

  .tab-btn .msr {
    font-size: 22px;
  }

  .tab-btn.center-tab {
    padding-top: 0;
    gap: 3px;
  }

  .center-icon-badge {
    width: 44px;
    height: 34px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    background: var(--surface-2);
    border: 1px solid rgba(201, 242, 78, 0.3);
    border-color: color-mix(in srgb, var(--accent) 30%, transparent);
    color: var(--text-soft);
    box-sizing: border-box;
  }

  .center-icon-badge .msr {
    font-size: 28px;
  }

  .tab-btn.center-tab.active .center-icon-badge {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
    box-shadow: 0 4px 14px rgba(201, 242, 78, 0.28);
    box-shadow: 0 4px 14px color-mix(in srgb, var(--accent) 28%, transparent);
  }

  .tab-label {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 1.25;
  }

  .tab-icon {
    position: relative;
    display: grid;
  }
  .tab-btn .tab-lock {
    position: absolute;
    top: -3px;
    right: -9px;
    font-size: 12px;
  }
  /* No ADB session: still tappable, to say what's missing and connect. */
  .tab-btn.needs-adb .tab-icon > .msr:not(.tab-lock),
  .tab-btn.needs-adb .tab-label {
    opacity: 0.55;
  }

  /* Locked while an apply loop is running so the loop can't be orphaned. */
  .tab-btn.locked {
    opacity: 0.4;
    cursor: not-allowed;
  }
</style>
