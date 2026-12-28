<script lang="ts">
  // 10-foot Android TV left navigation rail, rendered only while `tvMode.active`
  // is true on connected screens. Replaces the touch BottomTabs bar for D-pad
  // navigation across Home, Optimize, Apps, Diagnostics, Snapshots, and More.
  import BrandMark from "./BrandMark.svelte";
  import type { Screen } from "../lib/router.svelte";
  import { adbGate } from "../lib/adbGate.svelte";
  import { session } from "../lib/session.svelte";

  let { active, navigate }: { active: Screen; navigate: (screen: Screen) => void } = $props();

  const items: { id: Screen; icon: string; label: string }[] = [
    { id: "dashboard", icon: "grid_view", label: "Home" },
    { id: "optimize", icon: "auto_fix_high", label: "Optimize" },
    { id: "apps", icon: "apps", label: "Apps" },
    { id: "diagnostics", icon: "memory", label: "Diagnostics" },
    { id: "snapshots", icon: "photo_camera_back", label: "Snapshots" },
    { id: "more", icon: "more_horiz", label: "More" },
  ];
</script>

<aside class="tv-nav-rail" aria-label="TV navigation">
  <div class="tv-rail-brand">
    <BrandMark size={38} />
    <div class="tv-rail-title-wrap">
      <span class="tv-rail-wordmark">ATV Optimizer</span>
      <span class="tv-rail-sub mono">
        {session.isConnected ? session.deviceLabel : "TV mode"}
      </span>
    </div>
  </div>

  <nav class="tv-rail-list" aria-label="Primary TV screens">
    {#each items as item (item.id)}
      {@const needsAdb = adbGate.blocks(item.id)}
      <button
        type="button"
        class="tv-rail-btn"
        class:active={active === item.id}
        class:needs-adb={needsAdb}
        class:locked={session.applyInProgress}
        disabled={session.applyInProgress}
        aria-disabled={session.applyInProgress}
        aria-current={active === item.id ? "page" : undefined}
        aria-label={needsAdb ? `${item.label}, needs ADB` : undefined}
        onclick={() => navigate(item.id)}
      >
        <span class="msr" class:fill={active === item.id} aria-hidden="true">{item.icon}</span>
        <span class="tv-rail-label">{item.label}</span>
      </button>
    {/each}
  </nav>

  <div class="tv-rail-footer" aria-hidden="true">
    <span class="tv-key-hint">D-pad Move</span>
    <span class="tv-key-hint">OK Select</span>
    <span class="tv-key-hint">Back Return</span>
  </div>
</aside>

<style>
  .tv-nav-rail {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: 264px;
    box-sizing: border-box;
    padding: 36px 20px 32px 32px;
    background: var(--surface);
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 24px;
    z-index: 20;
  }

  .tv-rail-brand {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .tv-rail-title-wrap {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 2px;
  }

  .tv-rail-wordmark {
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.01em;
    color: var(--text);
  }

  .tv-rail-sub {
    font-size: 11px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tv-rail-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1;
  }

  .tv-rail-btn {
    width: 100%;
    min-height: 54px;
    padding: 12px 16px;
    border-radius: 14px;
    border: 1.5px solid transparent;
    background: transparent;
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 16px;
    font-weight: 600;
    display: flex;
    align-items: center;
    gap: 14px;
    text-align: left;
    cursor: pointer;
    box-sizing: border-box;
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .tv-rail-btn .msr {
    font-size: 26px;
    flex: none;
  }

  .tv-rail-btn.active {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border-color: color-mix(in srgb, var(--accent) 32%, transparent);
  }

  .tv-rail-btn:focus,
  .tv-rail-btn:focus-visible {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--text);
    border-color: var(--accent);
  }

  .tv-rail-btn.needs-adb {
    opacity: 0.55;
  }
  .tv-rail-btn.locked {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .tv-rail-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tv-rail-footer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }

  .tv-key-hint {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--dim);
    letter-spacing: 0.04em;
  }
</style>
