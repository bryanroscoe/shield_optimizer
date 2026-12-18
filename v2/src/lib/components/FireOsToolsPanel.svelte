<script lang="ts">
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import {
    FIRE_OS_SETTINGS,
    formatFireOsSizeKb,
    type FireOsSetting,
    type FireOsUninstallableReport,
  } from "../../../shared/fire-os";

  let { serial }: { serial: string } = $props();

  let openingSetting = $state<FireOsSetting | null>(null);
  let settingMessage = $state<{ ok: boolean; text: string } | null>(null);
  let settingRequest = 0;

  let appsLoading = $state(false);
  let appsReport = $state<FireOsUninstallableReport | null>(null);
  let appsError = $state<string | null>(null);
  let openingApp = $state<string | null>(null);
  let appMessage = $state<{ ok: boolean; text: string } | null>(null);
  let appsRequest = 0;

  $effect(() => {
    void serial;
    settingRequest++;
    appsRequest++;
    openingSetting = null;
    settingMessage = null;
    appsLoading = false;
    appsReport = null;
    appsError = null;
    openingApp = null;
    appMessage = null;
  });

  async function openSetting(setting: FireOsSetting) {
    const target = serial;
    const req = ++settingRequest;
    openingSetting = setting;
    settingMessage = null;
    try {
      const r = await api.openFireOsSetting(target, setting);
      if (serial !== target || req !== settingRequest) return;
      settingMessage = { ok: r.ok, text: r.message };
    } catch (e) {
      if (serial !== target || req !== settingRequest) return;
      settingMessage = { ok: false, text: String(e) };
    } finally {
      if (req === settingRequest) openingSetting = null;
    }
  }

  async function loadUninstallableApps() {
    const target = serial;
    const req = ++appsRequest;
    appsLoading = true;
    appsError = null;
    appMessage = null;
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
    appMessage = null;
    try {
      const r = await api.openAppDetails(target, pkg);
      if (serial !== target) return;
      appMessage = {
        ok: r.ok,
        text: r.ok
          ? `Opened ${pkg} on the TV — choose Uninstall there to free its space.`
          : r.message,
      };
    } catch (e) {
      if (serial !== target) return;
      appMessage = { ok: false, text: String(e) };
    } finally {
      if (openingApp === pkg) openingApp = null;
    }
  }
</script>

<section class="fire-os-tools" aria-label="Fire TV tools">
  <div class="fire-os-block">
    <div class="block-head">
      <h3><Icon name="settings" size={16} /> Fire TV Settings shortcuts</h3>
      <HelpDetails label="Why Fire TV needs dedicated shortcuts">
        <p>
          Fire OS redirects standard Android Settings actions to dummy screens. These buttons open
          Amazon's native Fire TV Settings screens directly — helpful after switching launchers.
          For Fire TV privacy and featured-content autoplay, use <strong>Privacy Settings</strong>
          on the TV: those switches sync with your Amazon account rather than sticking via ADB.
        </p>
      </HelpDetails>
    </div>
    <div class="shortcut-grid">
      {#each FIRE_OS_SETTINGS as item (item.id)}
        <button
          class="shortcut-btn"
          onclick={() => openSetting(item.id)}
          disabled={openingSetting !== null}
          title={item.hint}
        >
          <span class="shortcut-label">{openingSetting === item.id ? "Opening…" : item.label}</span>
          <span class="shortcut-hint muted small">{item.hint}</span>
        </button>
      {/each}
    </div>
    {#if settingMessage}
      <p class="small status-line" class:warn={!settingMessage.ok} role="status">{settingMessage.text}</p>
    {/if}
  </div>

  <div class="fire-os-block">
    <div class="block-head">
      <h3><Icon name="apps" size={16} /> Amazon uninstallable system apps (Fire OS 8)</h3>
      <button
        class="small-action subtle"
        onclick={loadUninstallableApps}
        disabled={appsLoading}
      >
        <Icon name="refresh" size={14} />
        {appsLoading ? "Checking…" : appsReport ? "Refresh" : "Check list"}
      </button>
    </div>
    <p class="muted small">
      Fire OS blocks <code>pm uninstall</code> on preinstalled apps like Silk or Amazon Music, but
      Fire OS 8 lets you uninstall their downloaded copy down to a small stub from Amazon's App Info
      screen.
    </p>

    {#if appsError}
      <p class="small status-line warn" role="status">{appsError}</p>
    {:else if appsReport}
      {#if appsReport.note}
        <p class="muted small">{appsReport.note}</p>
      {/if}
      {#if appsReport.apps.length > 0}
        <ul class="uninstallable-list">
          {#each appsReport.apps as app (app.package)}
            <li class="uninstallable-row">
              <div class="app-ident">
                <div class="app-name">{app.name || app.package}</div>
                <div class="muted small mono">{app.package}</div>
              </div>
              <div class="app-state">
                {#if app.state === "full"}
                  <span class="tag full">{formatFireOsSizeKb(app.size_kb)}</span>
                  <button
                    class="small-action"
                    onclick={() => openAppInfo(app.package)}
                    disabled={openingApp !== null}
                    title="Opens Amazon's App Info page on the TV so you can select Uninstall"
                  >
                    {openingApp === app.package ? "Opening…" : "Open on TV"}
                  </button>
                {:else if app.state === "stub"}
                  <span class="tag stub">Stub (removed)</span>
                {:else if app.state === "missing"}
                  <span class="tag stub">Not installed</span>
                {:else}
                  <span class="tag stub">Unknown</span>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    {#if appMessage}
      <p class="small status-line" class:warn={!appMessage.ok} role="status">{appMessage.text}</p>
    {/if}
  </div>
</section>

<style>
  .fire-os-tools {
    margin-top: 1.5rem;
    padding-top: 1.25rem;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
  }
  .fire-os-block {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }
  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    flex-wrap: wrap;
  }
  .block-head h3 {
    margin: 0;
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.95rem;
  }
  .shortcut-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 0.5rem;
  }
  .shortcut-btn {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.2rem;
    text-align: left;
    padding: 0.55rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-button);
    color: var(--fg-primary);
    cursor: pointer;
  }
  .shortcut-btn:hover:not(:disabled) {
    border-color: var(--accent);
    background: var(--bg-button-hover);
  }
  .shortcut-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .shortcut-label {
    font-weight: 600;
    font-size: 0.85rem;
  }
  .shortcut-hint {
    line-height: 1.3;
  }
  .uninstallable-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
  }
  .uninstallable-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.55rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-muted);
  }
  .app-ident {
    min-width: 0;
  }
  .app-name {
    font-weight: 600;
    font-size: 0.86rem;
  }
  .app-state {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    flex-shrink: 0;
  }
  .tag {
    font-size: 0.74rem;
    padding: 0.15rem 0.45rem;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .tag.full {
    color: var(--fg-primary);
  }
  .tag.stub {
    color: var(--fg-muted);
  }
  .status-line {
    margin: 0;
  }
  .status-line.warn {
    color: var(--danger-text, var(--danger));
  }
</style>
