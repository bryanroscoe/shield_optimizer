<script lang="ts">
  import { onDestroy } from "svelte";
  import HelpSheet from "./HelpSheet.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { api } from "../lib/api";
  import { formatBytesMb } from "../../../shared/diagnostics";
  import type { DisabledSystemUpdate, ReclaimUpdatesResult } from "../lib/types";

  let {
    serial = "",
    generation = 0,
    connected = false,
    onDeviceChanged = () => {},
    onToast = () => {},
    reclaimBusy = $bindable(false),
  }: {
    serial?: string;
    generation?: number;
    connected: boolean;
    onDeviceChanged?: () => void;
    onToast?: (message: string, type?: "success" | "error" | "info") => void;
    /// Bound so Clear caches waits: both measure free space before and after.
    reclaimBusy?: boolean;
  } = $props();

  let destroyed = false;
  let disabledUpdates = $state<DisabledSystemUpdate[]>([]);
  let updatesLoaded = $state(false);
  let updatesBusy = $state(false);
  let updatesError = $state("");
  let updatesRequest = 0;
  let reclaimConfirmOpen = $state(false);
  let reclaimTarget = $state<{ serial: string; generation: number; packages: string[] } | null>(null);
  let reclaimResult = $state<ReclaimUpdatesResult | null>(null);
  let reclaimError = $state("");

  $effect(() => {
    void serial;
    void generation;
    void connected;
    ++updatesRequest;
    disabledUpdates = [];
    updatesLoaded = false;
    updatesBusy = false;
    updatesError = "";
    reclaimBusy = false;
    reclaimConfirmOpen = false;
    reclaimTarget = null;
    reclaimResult = null;
    reclaimError = "";
  });

  onDestroy(() => {
    destroyed = true;
    ++updatesRequest;
  });

  async function scanDisabledUpdates(preserveReclaim = false) {
    if (updatesBusy || reclaimBusy || !connected || !serial) return;
    const reqSerial = serial;
    const reqGeneration = generation;
    const request = ++updatesRequest;
    const current = () =>
      !destroyed &&
      request === updatesRequest &&
      reqSerial === serial &&
      reqGeneration === generation &&
      connected;
    updatesBusy = true;
    updatesError = "";
    if (!preserveReclaim) {
      reclaimResult = null;
      reclaimError = "";
    }
    try {
      const list = await api.listDisabledSystemUpdates(reqSerial);
      if (!current()) return;
      disabledUpdates = list;
      updatesLoaded = true;
    } catch (error) {
      if (current()) updatesError = String(error);
    } finally {
      if (current()) updatesBusy = false;
    }
  }

  function askReclaimUpdates() {
    if (reclaimBusy || updatesBusy || disabledUpdates.length === 0 || !connected || !serial) return;
    reclaimTarget = {
      serial,
      generation,
      packages: disabledUpdates.map((u) => u.package),
    };
    reclaimConfirmOpen = true;
  }

  async function confirmReclaimUpdates() {
    const target = reclaimTarget;
    reclaimConfirmOpen = false;
    reclaimTarget = null;
    if (
      !target ||
      reclaimBusy ||
      target.packages.length === 0 ||
      target.serial !== serial ||
      target.generation !== generation ||
      !connected
    ) {
      return;
    }
    const current = () =>
      !destroyed &&
      target.serial === serial &&
      target.generation === generation &&
      connected;
    reclaimBusy = true;
    reclaimError = "";
    reclaimResult = null;
    try {
      const res = await api.reclaimDisabledSystemUpdates(target.serial, target.packages);
      if (!current()) return;
      reclaimResult = res;
      onToast(res.message, res.ok ? "success" : "error");
      if (res.reclaimed_count > 0 || res.ok) {
        const reclaimedSet = new Set(res.packages.filter((p) => p.ok).map((p) => p.package));
        disabledUpdates = disabledUpdates.filter((u) => !reclaimedSet.has(u.package));
        onDeviceChanged();
        await scanDisabledUpdates(true);
      }
    } catch (error) {
      if (current()) {
        reclaimError = String(error);
        onToast(reclaimError, "error");
      }
    } finally {
      if (!destroyed && target.serial === serial && target.generation === generation) {
        reclaimBusy = false;
      }
    }
  }

  const reclaimCount = $derived(reclaimTarget?.packages.length ?? disabledUpdates.length);
  const unverifiedDisabled = $derived(
    reclaimResult?.packages.filter((p) => p.data_app_removed && !p.remained_disabled) ?? [],
  );
  const expanded = $derived(updatesLoaded || updatesError !== "" || reclaimError !== "" || reclaimResult !== null);
</script>

<section class="report-card" aria-label="Disabled app updates">
  <header class="report-header">
    <span class="msr heading-icon" aria-hidden="true">system_update</span>
    <div class="report-title">
      <h3>Disabled app updates</h3>
      <p class="report-sub">Find updates still taking up space.</p>
    </div>
    <HelpSheet compact title="About disabled app updates">
      <p>
        Disabling a preinstalled app can leave its downloaded updates on the TV. Scan checks for
        those updates without changing anything. The sizes shown are app sizes. The space you get
        back may differ.
      </p>
      <p>
        Reclaim removes the updates and restores the factory versions. Android briefly enables each
        app during the change. ATV Optimizer immediately disables it again and checks that it
        stayed disabled.
      </p>
      <p>
        Requires Android 10 or later. Protected apps are skipped. Saved logins, settings and
        downloads are permanently deleted.
      </p>
    </HelpSheet>
    <button
      type="button"
      class="chip-action report-run"
      disabled={updatesBusy || reclaimBusy || !connected || !serial}
      aria-label={updatesLoaded ? "Rescan disabled app updates" : "Scan disabled app updates"}
      onclick={() => scanDisabledUpdates()}
    >
      <span class="chip-face">{updatesBusy ? "Scanning…" : updatesLoaded ? "Rescan" : "Scan"}</span>
    </button>
  </header>

  {#if expanded}
    <div class="report-body">
      {#if updatesError}
        <p class="error" role="alert">{updatesError}</p>
      {:else if reclaimError}
        <p class="error" role="alert">{reclaimError}</p>
      {/if}

      {#if reclaimResult}
        <p class="result-note" role="status">{reclaimResult.message}</p>
        {#if unverifiedDisabled.length > 0}
          <p class="reclaim-danger" role="alert">
            {unverifiedDisabled.length === 1
              ? "1 app's update was removed, but ATV Optimizer couldn't confirm it stayed disabled. Check it in Apps."
              : `${unverifiedDisabled.length} apps had updates removed, but ATV Optimizer couldn't confirm they stayed disabled. Check them in Apps.`}
          </p>
        {/if}
        {#if reclaimResult.packages.length > 0}
          <ul class="update-list">
            {#each reclaimResult.packages as outcome (outcome.package)}
              <li class="outcome-item" class:error-note={!outcome.ok}>
                <span class="mono">{outcome.package}</span> — {outcome.message}
              </li>
            {/each}
          </ul>
        {/if}
      {/if}

      {#if updatesLoaded && disabledUpdates.length === 0 && !updatesError}
        <p class="report-note">No updates found for disabled preinstalled apps.</p>
      {:else if disabledUpdates.length > 0}
        <ul class="update-list">
          {#each disabledUpdates as item (item.package)}
            <li class="update-item">
              <div class="update-meta">
                <strong>{item.name ?? item.package}</strong>
                {#if item.name}<div class="mono muted-line">{item.package}</div>{/if}
              </div>
              <span class="mono update-size">{formatBytesMb(item.app_bytes)}</span>
            </li>
          {/each}
        </ul>
        <div class="reclaim-footer">
          <div class="reclaim-warnings">
            <p class="reclaim-danger">
              Restoring factory versions permanently deletes saved logins, settings and downloads.
              Re-enabling an app won't bring them back.
            </p>
            <p class="report-note">
              Requires Android 10+. Each app is immediately disabled again. Protected apps are excluded.
            </p>
          </div>
          <button
            type="button"
            class="chip-action danger"
            disabled={reclaimBusy || updatesBusy || !connected || !serial}
            aria-label={`Reclaim updates for ${disabledUpdates.length} disabled ${disabledUpdates.length === 1 ? "app" : "apps"}`}
            onclick={askReclaimUpdates}
          >
            <span class="chip-face">
              <span class="msr" aria-hidden="true">delete</span>
              <span>{reclaimBusy ? "Reclaiming…" : `Reclaim (${disabledUpdates.length})`}</span>
            </span>
          </button>
        </div>
      {/if}
    </div>
  {/if}
</section>

<ConfirmDialog
  open={reclaimConfirmOpen}
  icon="delete"
  danger
  title="Remove updates and erase app data?"
  warning={reclaimCount === 1
    ? "Restoring factory versions permanently deletes saved logins, settings and downloads. Re-enabling this app won't restore its data."
    : "Restoring factory versions permanently deletes saved logins, settings and downloads. Re-enabling these apps won't restore their data."}
  message={reclaimCount === 1
    ? "This removes updates from 1 disabled preinstalled app and immediately disables it again. Requires Android 10+. Protected apps are excluded."
    : `This removes updates from ${reclaimCount} disabled preinstalled apps and immediately disables each one again. Requires Android 10+. Protected apps are excluded.`}
  confirmLabel="Remove updates and data"
  onConfirm={confirmReclaimUpdates}
  onCancel={() => {
    reclaimConfirmOpen = false;
    reclaimTarget = null;
  }}
/>

<style>
  .report-card {
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 16px;
    background: var(--surface);
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .report-header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  .heading-icon {
    font-size: 19px;
    color: var(--teal);
    flex: none;
  }
  .report-title {
    flex: 1 1 9rem;
    min-width: 0;
  }
  h3 {
    margin: 0;
    font-size: 1.0625rem;
    line-height: 1.3;
    color: var(--text);
  }
  .report-sub {
    margin: 2px 0 0;
    font-size: 0.75rem;
    line-height: 1.35;
    color: var(--muted);
  }
  .report-run {
    margin-left: auto;
  }
  .report-body {
    border-top: 1px solid var(--line);
    padding-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .report-note,
  .result-note,
  .error {
    margin: 0;
    font-size: 0.875rem;
    line-height: 1.45;
  }
  .report-note {
    color: var(--muted);
  }
  .result-note {
    color: var(--text-soft);
  }
  .update-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 0.75rem;
    line-height: 1.4;
  }
  .update-item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--surface-2);
    overflow-wrap: anywhere;
  }
  .update-meta {
    min-width: 0;
  }
  .outcome-item {
    overflow-wrap: anywhere;
  }
  .muted-line {
    font-size: 0.6875rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .update-size {
    flex: none;
    color: var(--text-soft);
  }
  .reclaim-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 8px 12px;
    border-top: 1px solid var(--line);
    padding-top: 10px;
  }
  .reclaim-warnings {
    flex: 1 1 13rem;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .reclaim-danger,
  .error-note {
    margin: 0;
    font-size: 0.75rem;
    font-weight: 500;
    color: var(--danger);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .report-run .chip-face { font-size: .875rem; }
</style>
