<script lang="ts">
  import { api } from "../lib/api";
  import {
    FIRE_OS_SETTINGS,
    formatFireOsSizeKb,
    type FireOsSetting,
    type FireOsUninstallableReport,
  } from "../../../shared/fire-os";

  let {
    serial,
    onToast,
  }: {
    serial: string;
    onToast: (message: string, kind: "success" | "error" | "info") => void;
  } = $props();

  let openingSetting = $state<FireOsSetting | null>(null);
  let settingRequest = 0;

  let appsLoading = $state(false);
  let appsReport = $state<FireOsUninstallableReport | null>(null);
  let appsError = $state<string | null>(null);
  let openingApp = $state<string | null>(null);
  let appsRequest = 0;

  $effect(() => {
    void serial;
    settingRequest++;
    appsRequest++;
    openingSetting = null;
    appsLoading = false;
    appsReport = null;
    appsError = null;
    openingApp = null;
  });

  async function openSetting(setting: FireOsSetting) {
    const target = serial;
    const req = ++settingRequest;
    openingSetting = setting;
    try {
      const r = await api.openFireOsSetting(target, setting);
      if (serial !== target || req !== settingRequest) return;
      onToast(r.message, r.ok ? "success" : "error");
    } catch (e) {
      if (serial !== target || req !== settingRequest) return;
      onToast(String(e), "error");
    } finally {
      if (req === settingRequest) openingSetting = null;
    }
  }

  async function loadUninstallableApps() {
    const target = serial;
    const req = ++appsRequest;
    appsLoading = true;
    appsError = null;
    try {
      const report = await api.listFireOsUninstallableApps(target);
      if (serial !== target || req !== appsRequest) return;
      appsReport = report;
    } catch (e) {
      if (serial !== target || req !== appsRequest) return;
      appsError = String(e);
    } finally {
      if (req === appsRequest) appsLoading = false;
    }
  }

  async function openAppInfo(pkg: string) {
    const target = serial;
    openingApp = pkg;
    try {
      const r = await api.openAppDetails(target, pkg);
      if (serial !== target) return;
      onToast(
        r.ok
          ? `Opened ${pkg} on the TV — choose Uninstall there to free its space.`
          : r.message,
        r.ok ? "success" : "error",
      );
    } catch (e) {
      if (serial !== target) return;
      onToast(String(e), "error");
    } finally {
      if (openingApp === pkg) openingApp = null;
    }
  }
</script>

<section class="fire-tools" aria-label="Fire TV tools">
  <div class="fire-card">
    <div class="fire-head">
      <h3>Fire TV Settings shortcuts</h3>
    </div>
    <p class="fire-note">
      Opens Amazon's native Settings screens on the TV directly. Use <strong>Privacy Settings</strong>
      for device/app usage data, ad tracking, and featured autoplay (those sync with your Amazon account).
    </p>
    <div class="shortcut-grid">
      {#each FIRE_OS_SETTINGS as item (item.id)}
        <button
          type="button"
          class="shortcut-chip"
          onclick={() => openSetting(item.id)}
          disabled={openingSetting !== null}
        >
          <span class="shortcut-label">{openingSetting === item.id ? "Opening…" : item.label}</span>
        </button>
      {/each}
    </div>
  </div>

  <div class="fire-card">
    <div class="fire-head">
      <h3>Amazon uninstallable apps (Fire OS 8)</h3>
      <button
        type="button"
        class="fire-btn"
        onclick={loadUninstallableApps}
        disabled={appsLoading}
      >
        {appsLoading ? "Checking…" : appsReport ? "Refresh" : "Check list"}
      </button>
    </div>
    <p class="fire-note">
      Fire OS blocks ADB uninstall for preinstalled apps like Silk or Amazon Music, but Fire OS 8 lets
      you uninstall their downloaded copy down to a small stub from Amazon's App Info screen.
    </p>
    {#if appsError}
      <p class="fire-error">{appsError}</p>
    {:else if appsReport}
      {#if appsReport.note}
        <p class="fire-note">{appsReport.note}</p>
      {/if}
      {#if appsReport.apps.length > 0}
        <ul class="app-list">
          {#each appsReport.apps as app (app.package)}
            <li class="app-row">
              <div class="app-info">
                <span class="app-name">{app.name || app.package}</span>
                <span class="app-pkg">{app.package}</span>
              </div>
              <div class="app-right">
                {#if app.state === "full"}
                  <span class="size-badge">{formatFireOsSizeKb(app.size_kb)}</span>
                  <button
                    type="button"
                    class="fire-btn accent"
                    onclick={() => openAppInfo(app.package)}
                    disabled={openingApp !== null}
                  >
                    {openingApp === app.package ? "Opening…" : "Open on TV"}
                  </button>
                {:else if app.state === "stub"}
                  <span class="stub-badge">Stub (removed)</span>
                {:else if app.state === "missing"}
                  <span class="stub-badge">Not installed</span>
                {:else}
                  <span class="stub-badge">Unknown</span>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
</section>

<style>
  .fire-tools {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-top: 8px;
  }
  .fire-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border-radius: 16px;
    border: 1px solid var(--line);
    background: color-mix(in srgb, var(--surface) 60%, transparent);
  }
  .fire-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .fire-head h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  .fire-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  .fire-error {
    margin: 0;
    font-size: 12px;
    color: var(--danger);
  }
  .shortcut-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .shortcut-chip {
    min-height: 44px;
    padding: 8px 10px;
    border-radius: 11px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    text-align: left;
  }
  .shortcut-chip:disabled {
    opacity: 0.55;
  }
  .fire-btn {
    min-height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
  }
  .fire-btn.accent {
    border-color: color-mix(in srgb, var(--accent, var(--teal)) 45%, transparent);
  }
  .fire-btn:disabled {
    opacity: 0.55;
  }
  .app-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .app-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: var(--surface);
  }
  .app-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .app-name {
    font-size: 13px;
    font-weight: 600;
  }
  .app-pkg {
    font-family: var(--mono);
    font-size: 10px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .app-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }
  .size-badge,
  .stub-badge {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }
</style>
