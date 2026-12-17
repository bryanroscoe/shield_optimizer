<script lang="ts">
  import AbsentSnapshotApps from "../../../shared/components/AbsentSnapshotApps.svelte";
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import RefusedSettings from "$lib/components/RefusedSettings.svelte";
  import { onMount } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "$lib/api";
  import { confirmAction } from "$lib/confirm";
  import type {
    ApplyResult,
    Device,
    SnapshotApplyPlan,
    SnapshotDriftReport,
    SnapshotFile,
  } from "$lib/types";
  import { deviceTypeLabel } from "$lib/types";
  import {
    countSelectedActions,
    countTotalActions,
    failureOutcome,
    homeAlreadyMatches,
    initialRestoreSelection,
    launcherSkipReason,
    splitRestoreFailures,
    toRestoreSelection,
    type RestoreSelectionDraft,
  } from "$lib/snapshot-restore";
  import { idKey } from "$lib/hardware-id";
  import PackageOutcomeList from "$lib/components/PackageOutcomeList.svelte";
  import SnapshotDriftPanel from "$lib/components/SnapshotDriftPanel.svelte";
  import { destructiveWarning } from "../../../shared/support";
  import { onSupportTiersUpdated } from "$lib/support-updates";

  let snapshots = $state<SnapshotFile[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let snapshotDir = $state<string>("");

  let devices = $state<Device[]>([]);
  let actionBusy = $state<string | null>(null);
  let deletingPath = $state<string | null>(null);
  let actionMsg = $state<string>("");

  // Structured preview: the computed plan for applying `snap` to `serial`,
  // rendered as a table (a la the Optimize wizard) instead of a text dump.
  type PreviewState = {
    snap: SnapshotFile;
    serial: string;
    deviceName: string;
    plan: SnapshotApplyPlan;
  };
  let previewState = $state<PreviewState | null>(null);
  let selectionDraft = $state<RestoreSelectionDraft | null>(null);
  let applyBusy = $state(false);
  let applyResult = $state<ApplyResult | null>(null);
  let applyErr = $state<string | null>(null);

  let driftBusyPath = $state<string | null>(null);
  let driftByPath = $state<Record<string, SnapshotDriftReport>>({});
  let driftErrByPath = $state<Record<string, string>>({});

  async function load() {
    if (actionBusy || applyBusy || deletingPath) return;
    loading = true;
    error = null;
    try {
      const [snaps, dir, devs] = await Promise.all([
        api.listSnapshots(),
        api.snapshotDirPath().catch(() => ""),
        api.listDevices().catch(() => [] as Device[]),
      ]);
      snapshots = snaps;
      snapshotDir = dir;
      devices = devs;
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  /// Compute the plan for applying `snap` to `serial` and open the preview
  /// panel. Apply happens from the panel after the user reviews the table.
  async function previewTo(snap: SnapshotFile, serial: string) {
    if (loading || actionBusy || applyBusy || deletingPath || driftBusyPath) return;
    actionBusy = snap.path;
    actionMsg = "";
    applyResult = null;
    applyErr = null;
    previewState = null;
    selectionDraft = null;
    try {
      const plan = await api.previewApply(serial, snap.path);
      const deviceName = devices.find((d) => d.serial === serial)?.name ?? serial;
      previewState = { snap, serial, deviceName, plan };
      selectionDraft = initialRestoreSelection(plan);
    } catch (e) {
      actionMsg = String(e);
    } finally {
      actionBusy = null;
    }
  }

  /// Strict hardware-ID match: drift is only offered against a snapshot taken
  /// from the same physical TV (`ro.serialno`), never by IP address.
  function matchingDeviceForDrift(snap: SnapshotFile): Device | null {
    const snapHw = idKey(snap.hardware_id);
    if (!snapHw) return null;
    return authorizedDevices().find((d) => idKey(d.properties?.serial_number) === snapHw) ?? null;
  }

  async function checkDrift(snap: SnapshotFile, dev: Device) {
    if (loading || actionBusy || applyBusy || deletingPath || driftBusyPath) return;
    driftBusyPath = snap.path;
    const nextErr = { ...driftErrByPath };
    delete nextErr[snap.path];
    driftErrByPath = nextErr;
    try {
      const report = await api.checkSnapshotDrift(dev.serial, snap.path);
      driftByPath = { ...driftByPath, [snap.path]: report };
    } catch (e) {
      const nextReports = { ...driftByPath };
      delete nextReports[snap.path];
      driftByPath = nextReports;
      driftErrByPath = { ...driftErrByPath, [snap.path]: String(e) };
    } finally {
      driftBusyPath = null;
    }
  }

  function dismissDrift(path: string) {
    const nextReports = { ...driftByPath };
    delete nextReports[path];
    driftByPath = nextReports;
    const nextErr = { ...driftErrByPath };
    delete nextErr[path];
    driftErrByPath = nextErr;
  }

  function togglePkg(pkg: string) {
    if (!selectionDraft || applyBusy || applyResult !== null) return;
    const next = new Set(selectionDraft.packages);
    if (next.has(pkg)) next.delete(pkg);
    else next.add(pkg);
    selectionDraft = { ...selectionDraft, packages: next };
  }

  function toggleLauncher() {
    if (!selectionDraft || applyBusy || applyResult !== null) return;
    selectionDraft = { ...selectionDraft, launcher: !selectionDraft.launcher };
  }

  function toggleWrite(key: string) {
    if (!selectionDraft || applyBusy || applyResult !== null) return;
    const next = new Set(selectionDraft.writes);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    selectionDraft = { ...selectionDraft, writes: next };
  }

  function toggleDelete(key: string) {
    if (!selectionDraft || applyBusy || applyResult !== null) return;
    const next = new Set(selectionDraft.deletes);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    selectionDraft = { ...selectionDraft, deletes: next };
  }

  function setAllSelected(select: boolean) {
    if (!previewState || applyBusy || applyResult !== null) return;
    selectionDraft = select
      ? initialRestoreSelection(previewState.plan)
      : { packages: new Set(), launcher: false, writes: new Set(), deletes: new Set() };
  }

  function cancelPreview() {
    previewState = null;
    selectionDraft = null;
    applyResult = null;
    applyErr = null;
  }

  async function confirmApply() {
    if (!previewState || !selectionDraft || actionBusy || applyBusy || deletingPath || driftBusyPath) return;
    const { snap, serial, plan } = previewState;
    const total = countSelectedActions(plan, selectionDraft);
    if (total === 0) return;
    const selection = toRestoreSelection(plan, selectionDraft);
    const tierWarning = destructiveWarning(devices.find((d) => d.serial === serial)?.support);
    const current = previewState;
    if (!(await confirmAction(`Restore ${snap.filename} to ${current.deviceName}?\n\n${total} change(s). Disabled apps can be re-enabled with Emergency recovery.${tierWarning ? `\n\n${tierWarning}` : ""}`))
      || previewState !== current || actionBusy || applyBusy || deletingPath) return;
    applyBusy = true;
    applyErr = null;
    try {
      applyResult = await api.applySnapshot(serial, snap.path, selection);
    } catch (e) {
      applyErr = String(e);
    } finally {
      applyBusy = false;
    }
  }

  async function deleteSnap(snap: SnapshotFile) {
    if (loading || actionBusy || applyBusy || deletingPath) return;
    if (!(await confirmAction(`Delete snapshot "${snap.label ?? snap.device_name}"?\n\n${snap.filename}\n\nThis permanently deletes the saved file from this computer. It does not change the TV.`))
      || loading || actionBusy || applyBusy || deletingPath) return;
    deletingPath = snap.path;
    actionMsg = "";
    try {
      await api.deleteSnapshot(snap.path);
      snapshots = snapshots.filter((s) => s.path !== snap.path);
      if (previewState?.snap.path === snap.path) cancelPreview();
      dismissDrift(snap.path);
      actionMsg = `Deleted ${snap.label ?? snap.filename}.`;
    } catch (e) {
      actionMsg = `Delete failed: ${e}`;
    } finally {
      deletingPath = null;
    }
  }

  async function revealFolder() {
    if (!snapshotDir) return;
    try {
      // reveal_item_in_dir needs no path scope (unlike open_path) and opens the
      // system file manager at the snapshot folder. The backend ensures the dir
      // exists when it hands us the path, so this works even before the first
      // snapshot is saved.
      await revealItemInDir(snapshotDir);
    } catch (e) {
      actionMsg = `Open folder failed: ${e}`;
    }
  }

  function authorizedDevices(): Device[] {
    return devices.filter((d) => d.status === "device");
  }

  function formatTimestamp(iso: string): string {
    // Snapshot saved_at is "YYYY-MM-DDTHH:MM:SSZ". Replace T with a space and
    // Z with " UTC" for a slightly friendlier display while staying sortable.
    return iso.replace("T", " ").replace("Z", " UTC");
  }

  onMount(() => {
    void load();
    // Fetched support tiers replaced the ones this list was read with; only
    // the devices need re-reading for the restore warning to be current.
    return onSupportTiersUpdated(() => {
      void api
        .listDevices()
        .then((devs) => (devices = devs))
        .catch(() => {});
    });
  });
</script>

<section class="header-row">
  <div class="header-title">
    <h1>Snapshots <span class="beta-tag">Beta</span></h1>
    <p class="muted small mono header-sub">
      all devices · {snapshots.length} saved
    </p>
  </div>
  <div class="header-actions">
    {#if snapshotDir}
      <button onclick={revealFolder} title={snapshotDir}>
        <Icon name="folder_open" size={16} /> Open folder
      </button>
    {/if}
    <button onclick={load} disabled={loading || !!actionBusy || applyBusy || !!deletingPath}>{loading ? "Loading…" : "Refresh"}</button>
  </div>
</section>

<HelpDetails label="Snapshot help">
  <p class="muted">
    A snapshot records which apps are disabled, which catalog apps weren't installed, your Home app and a set of display, audio, HDMI-CEC and screensaver settings. Restore disables any of those apps it finds enabled and restores settings. It never uninstalls, re-enables or reinstalls apps.
    Restore to the same device, or to another one to copy its setup. Delete removes only the
    saved file from this computer. Files live at <code>{snapshotDir || "(unknown)"}</code> — copy them anywhere to share.
  </p>
</HelpDetails>

{#if actionMsg}
  <pre class="action-msg">{actionMsg}</pre>
{/if}

{#if previewState && selectionDraft}
  {@const plan = previewState.plan}
  {@const draft = selectionDraft}
  {@const settingKeys = Object.keys(plan.settings_to_write)}
  {@const nowValues = plan.current_values ?? {}}
  {@const launcherUnchanged = homeAlreadyMatches(plan, previewState.snap.launcher)}
  {@const launcherSkip = launcherSkipReason(plan)}
  {@const totalActionable = countTotalActions(plan)}
  {@const selectedActionable = countSelectedActions(plan, draft)}
  {@const skippedByUser = totalActionable - selectedActionable}
  {@const selectedPkgs = plan.packages_to_disable.filter((p) => draft.packages.has(p)).length}
  {@const selectedWrites = settingKeys.filter((k) => draft.writes.has(k)).length}
  {@const selectedDeletes = plan.settings_to_delete.filter((k) => draft.deletes.has(k)).length}
  {@const selectedLauncher = Boolean(plan.launcher_to_set && draft.launcher)}
  {@const allSelected = totalActionable > 0 && selectedActionable === totalActionable}
  {@const someSelected = selectedActionable > 0 && selectedActionable < totalActionable}
  {@const selectionLocked = applyBusy || applyResult !== null}
  <div class="preview-panel">
    <div class="preview-head">
      <div>
        <h2>Restore to {previewState.deviceName}</h2>
        <p class="muted small mono">{previewState.snap.filename} → {previewState.serial}</p>
      </div>
      <button onclick={cancelPreview} disabled={applyBusy || !!deletingPath}>Close</button>
    </div>

    {#if plan.cross_device_warning}
      <div class="warning"><Icon name="warning" size={16} /> {plan.cross_device_warning}</div>
    {/if}
    <RefusedSettings keys={plan.settings_refused ?? []} />
        <AbsentSnapshotApps packages={plan.packages_absent_skipped ?? []} />

    <div class="plan-summary">
      <strong>{selectedPkgs}</strong> to disable ·
      {plan.packages_already_disabled.length} already disabled ·
      {plan.packages_not_installed.length} not installed ·
      <strong>{selectedWrites}</strong> setting{selectedWrites === 1 ? "" : "s"}
      to change · <strong>{selectedDeletes}</strong> to reset
      {#if plan.packages_kept.length > 0}· {plan.packages_kept.length} kept on for Home{/if}
      {#if (plan.packages_protected ?? []).length > 0}· {(plan.packages_protected ?? []).length} protected{/if}
      {#if selectedLauncher}· Home app{/if}
      {#if skippedByUser > 0}· {skippedByUser} skipped{/if}
    </div>

    <table class="plan-table">
      <thead>
        <tr>
          <th class="plan-check-col">
            {#if totalActionable > 0}
              <input
                type="checkbox"
                checked={allSelected}
                indeterminate={someSelected}
                disabled={selectionLocked}
                aria-label="Select all changes"
                onchange={() => setAllSelected(!allSelected)}
              />
            {/if}
          </th>
          <th>Item</th>
          <th>Now</th>
          <th>What happens</th>
        </tr>
      </thead>
      <tbody>
        {#each plan.packages_to_disable as pkg (pkg)}
          {@const included = draft.packages.has(pkg)}
          <tr class:acting={included} class:dim={!included} class:skipped={!included}>
            <td class="plan-check-col">
              <input
                type="checkbox"
                checked={included}
                disabled={selectionLocked}
                aria-label={`Apply disable ${pkg}`}
                onchange={() => togglePkg(pkg)}
              />
            </td>
            <td class="mono small">{pkg}</td>
            <td class="mono small">enabled</td>
            <td>
              {#if included}
                <span class="plan-act disable">Disable</span>
              {:else}
                <span class="terminal-reason">Skipped</span>
              {/if}
            </td>
          </tr>
        {/each}
        {#if plan.launcher_to_set}
          {@const included = draft.launcher}
          <tr class:acting={included} class:dim={!included} class:skipped={!included} data-plan-item="launcher">
            <td class="plan-check-col">
              <input
                type="checkbox"
                checked={included}
                disabled={selectionLocked}
                aria-label={`Apply Home app ${plan.launcher_to_set}`}
                onchange={toggleLauncher}
              />
            </td>
            <td class="mono small">Home app</td>
            <td class="mono small">{plan.current_launcher ?? "—"}</td>
            <td>
              {#if included}
                <span class="plan-act launcher">Set Home → {plan.launcher_to_set}</span>
              {:else}
                <span class="terminal-reason">Skipped</span>
              {/if}
            </td>
          </tr>
        {/if}
        {#each settingKeys as k (k)}
          {@const included = draft.writes.has(k)}
          <tr class:acting={included} class:dim={!included} class:skipped={!included}>
            <td class="plan-check-col">
              <input
                type="checkbox"
                checked={included}
                disabled={selectionLocked}
                aria-label={`Apply setting ${k}`}
                onchange={() => toggleWrite(k)}
              />
            </td>
            <td class="mono small">{k}</td>
            <td class="mono small">{nowValues[k] ?? "unset"}</td>
            <td>
              {#if included}
                <span class="plan-act setting">Set → {plan.settings_to_write[k]}</span>
              {:else}
                <span class="terminal-reason">Skipped</span>
              {/if}
            </td>
          </tr>
        {/each}
        {#each plan.settings_to_delete as k (k)}
          {@const included = draft.deletes.has(k)}
          <tr class:acting={included} class:dim={!included} class:skipped={!included}>
            <td class="plan-check-col">
              <input
                type="checkbox"
                checked={included}
                disabled={selectionLocked}
                aria-label={`Apply reset ${k}`}
                onchange={() => toggleDelete(k)}
              />
            </td>
            <td class="mono small">{k}</td>
            <td class="mono small">{nowValues[k] ?? "—"}</td>
            <td>
              {#if included}
                <span class="plan-act setting">Reset → device default</span>
              {:else}
                <span class="terminal-reason">Skipped</span>
              {/if}
            </td>
          </tr>
        {/each}
        {#if launcherUnchanged}
          <tr class="dim"><td class="plan-check-col"></td><td class="mono small">Home app</td><td class="mono small">{plan.current_launcher ?? "—"}</td><td><span class="terminal-reason">Already Home</span></td></tr>
        {:else if launcherSkip}
          <tr class="dim" data-plan-item="launcher"><td class="plan-check-col"></td><td class="mono small">Home app</td><td class="mono small">{plan.current_launcher ?? "—"}</td><td><span class="terminal-reason">{launcherSkip}</span></td></tr>
        {/if}
        {#each plan.packages_kept as kept (kept.package)}
          <tr class="dim" data-plan-item="kept"><td class="plan-check-col"></td><td class="mono small">{kept.package}</td><td class="mono small">enabled</td><td><span class="terminal-reason">Kept on: {kept.reason}</span></td></tr>
        {/each}
        {#each plan.packages_protected ?? [] as held (held.package)}
          <tr class="dim" data-plan-item="protected"><td class="plan-check-col"></td><td class="mono small">{held.package}</td><td class="mono small">enabled</td><td><span class="terminal-reason">Protected, left on: {held.reason}</span></td></tr>
        {/each}
        {#each plan.settings_already_set as k (k)}
          <tr class="dim"><td class="plan-check-col"></td><td class="mono small">{k}</td><td class="mono small">{nowValues[k] ?? "unset"}</td><td><span class="terminal-reason">Already set</span></td></tr>
        {/each}
        {#each plan.packages_already_disabled as pkg (pkg)}
          <tr class="dim"><td class="plan-check-col"></td><td class="mono small">{pkg}</td><td class="mono small">disabled</td><td><span class="terminal-reason">Already disabled</span></td></tr>
        {/each}
        {#each plan.packages_not_installed as pkg (pkg)}
          <tr class="dim"><td class="plan-check-col"></td><td class="mono small">{pkg}</td><td class="mono small">not installed</td><td><span class="terminal-reason">Not installed</span></td></tr>
        {/each}
      </tbody>
    </table>

    <div class="apply-row">
      <button
        class="primary"
        onclick={confirmApply}
        disabled={applyBusy || !!actionBusy || !!deletingPath || !!driftBusyPath || applyResult !== null || selectedActionable === 0}
      >
        {applyBusy
          ? "Restoring…"
          : applyResult
            ? "Restored"
            : skippedByUser > 0
              ? `Restore selected (${selectedActionable} of ${totalActionable})`
              : "Restore snapshot"}
      </button>
      <span class="muted small">You can re-enable disabled apps with Emergency recovery on the device's Overview tab.</span>
    </div>
    {#if applyErr}<div class="error">{applyErr}</div>{/if}
    {#if applyResult}
      {@const outcome = splitRestoreFailures(applyResult)}
      <div class="apply-result">
        <p><strong>{applyResult.summary}</strong></p>
        {#if !applyResult.launcher_set && applyResult.launcher_message}
          <p>Home app: {applyResult.launcher_message}</p>
        {/if}
        {#if outcome.kept.length > 0}
          <PackageOutcomeList label="Kept on:" items={outcome.kept} reasonsLabel="Why they were kept on" />
        {/if}
        {#if outcome.protected.length > 0}
          <PackageOutcomeList label="Protected, left on:" items={outcome.protected} reasonsLabel="Why they are protected" />
        {/if}
        {#if outcome.failed.length > 0}
          <PackageOutcomeList label={`${outcome.failed.length} failed:`} items={outcome.failed.map(failureOutcome)} warn reasonsLabel="Why they failed" />
        {/if}
        {#if applyResult.settings_failed.length > 0}
          <PackageOutcomeList
            label={`${applyResult.settings_failed.length} setting${applyResult.settings_failed.length === 1 ? "" : "s"} failed:`}
            items={applyResult.settings_failed.map((entry) => ({ package: entry }))}
            warn
          />
        {/if}
      </div>
    {/if}
  </div>
{/if}

{#if error}
  <div class="error">{error}</div>
{:else if loading && snapshots.length === 0}
  <div class="muted">Loading…</div>
{:else if snapshots.length === 0}
  <div class="empty">
    <h2>No snapshots yet.</h2>
    <p class="muted">Open a device and save a snapshot from its Snapshot tab.</p>
  </div>
{:else}
  <!-- Board 11.12's table: what it is, where it came from, when, and what you
       can do with it. -->
  <div class="snap-table-box">
    <table class="snap-table">
      <thead>
        <tr>
          <th>Snapshot</th>
          <th>Source device</th>
          <th class="right">Saved</th>
          <th class="right action-col">Action</th>
        </tr>
      </thead>
      <tbody>
        {#each snapshots as s (s.path)}
          {@const driftDev = matchingDeviceForDrift(s)}
          {@const driftReport = driftByPath[s.path] ?? null}
          {@const driftErr = driftErrByPath[s.path] ?? null}
          <tr>
            <td>
              <div class="snap-name">{s.label ?? s.device_name}</div>
              <div class="muted small mono snap-sub">
                {s.disabled_count} disabled · {s.settings_count} settings ·
                launcher {s.launcher ?? "—"} · {s.filename}
              </div>
            </td>
            <td class="src-cell">
              <div class="mono">{s.device_name}</div>
              <div class="muted small mono">
                {deviceTypeLabel(s.device_type).toLowerCase()} · {s.device_serial}
              </div>
            </td>
            <td class="right mono nowrap">{formatTimestamp(s.saved_at)}</td>
            <td class="right action-cell">
              <div class="snap-actions">
              {#if driftDev}
                <button
                  class="snap-tool drift-btn"
                  onclick={() => checkDrift(s, driftDev)}
                  disabled={loading || !!actionBusy || applyBusy || !!deletingPath || !!driftBusyPath}
                  aria-label={`Check for drift on ${s.label ?? s.device_name}`}
                ><Icon name="compare_arrows" size={16} /> {driftBusyPath === s.path ? "Checking…" : "Check for drift"}</button>
              {/if}
              {#if authorizedDevices().length > 0}
                <select
                  disabled={loading || !!actionBusy || applyBusy || !!deletingPath || !!driftBusyPath}
                  aria-label={`Restore ${s.label ?? s.device_name} to a device`}
                  onchange={(e) => {
                    const target = e.target as HTMLSelectElement;
                    const serial = target.value;
                    if (serial) previewTo(s, serial);
                    target.value = "";
                  }}
                >
                  <option value="">Restore to device…</option>
                  {#each authorizedDevices() as d}
                    <option value={d.serial}>Preview restore → {d.name}</option>
                  {/each}
                </select>
              {/if}
              <button
                class="snap-tool danger"
                onclick={() => deleteSnap(s)}
                disabled={loading || !!actionBusy || applyBusy || !!deletingPath || !!driftBusyPath}
                title="Delete this snapshot file from disk"
                aria-label={`Delete ${s.filename}`}
              ><Icon name="delete" size={16} /> {deletingPath === s.path ? "Deleting…" : "Delete"}</button>
              </div>
            </td>
          </tr>
          {#if driftReport || driftErr}
            <tr class="drift-row">
              <td colspan="4">
                <SnapshotDriftPanel
                  report={driftReport}
                  error={driftErr}
                  previewDisabled={loading || !!actionBusy || applyBusy || !!deletingPath || !!driftBusyPath}
                  onPreviewRestore={driftDev ? () => previewTo(s, driftDev.serial) : undefined}
                  onDismiss={() => dismissDrift(s.path)}
                />
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  </div>
  <HelpDetails label="Copying a setup">
    <div class="callout snapshots-note">
      <Icon name="content_copy" size={16} />
      <span>
        Restoring a snapshot to a different device copies its setup. The preview lists every
        app the target is missing before anything runs.
      </span>
    </div>
  </HelpDetails>
{/if}

<style>
  .header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 0.6rem;
  }
  .header-title {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }
  .header-title h1 {
    margin: 0;
  }
  .header-sub {
    margin: 0;
  }
  .snap-table-box {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-surface);
    overflow-x: auto;
  }
  .snap-table {
    width: 100%;
    border-collapse: collapse;
  }
  .snap-table th {
    padding: 0.6rem 0.8rem;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
    font-weight: 500;
    font-size: 0.78rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    text-align: left;
  }
  .snap-table td {
    padding: 0.65rem 0.8rem;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  .snap-table tr:last-child td {
    border-bottom: none;
  }
  .snap-table th.right,
  .snap-table td.right {
    text-align: right;
  }
  .nowrap {
    white-space: nowrap;
  }
  .snap-name {
    font-weight: 600;
  }
  .snap-sub {
    margin-top: 0.15rem;
    /* break-word, not anywhere: a package id should break when it has to, but
       "23 disabled" should not be split across three lines. */
    overflow-wrap: break-word;
  }
  /* The name column takes the room; the rest claim only what they need. The
     `max-width: 0` trick used elsewhere does not work here — the Action cell
     holds a <select> whose min-content is its longest option, so the name
     column collapses to a word per line. Capping the select is what
     actually frees the width. */
  .snap-table th:first-child,
  .snap-table td:first-child {
    width: auto;
  }
  .src-cell,
  .snap-table th.right:not(.action-col),
  .snap-table td.right:not(.action-cell) {
    width: 1%;
    white-space: nowrap;
  }
  .snap-table th.action-col,
  .snap-table td.action-cell {
    width: 1%;
  }
  .snap-actions select {
    max-width: 10.2rem;
  }
  .snap-tool {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.25rem;
    padding: 0.28rem 0.45rem;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--fg-muted);
    cursor: pointer;
    vertical-align: middle;
    white-space: nowrap;
    font-size: 0.84rem;
  }
  .snap-tool.drift-btn {
    border-color: var(--border);
    color: var(--fg);
  }
  .snap-tool.drift-btn:hover:not(:disabled) {
    border-color: var(--accent);
    background: var(--accent-surface);
    color: var(--accent);
  }
  .snap-table tr.drift-row td {
    padding-top: 0;
    padding-bottom: 0.75rem;
    white-space: normal;
  }
  .plan-check-col {
    width: 2.2rem;
    text-align: center;
    padding-inline: 0.4rem;
  }
  .plan-check-col input[type="checkbox"] {
    width: 1rem;
    height: 1rem;
    accent-color: var(--accent);
    cursor: pointer;
    vertical-align: middle;
  }
  .plan-table tr.skipped td:nth-child(2) {
    text-decoration: line-through;
  }
  .snap-tool.danger {
    color: var(--danger);
  }
  .snap-tool.danger:hover {
    border-color: var(--danger);
    background: var(--danger-surface);
    color: var(--danger-surface-text);
  }
  .snapshots-note {
    margin-top: 1rem;
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  .beta-tag {
    margin-left: 0.4rem;
    padding: 0.05rem 0.4rem;
    border-radius: var(--radius-sm);
    background: var(--warn-surface-2);
    color: var(--warn);
    font-size: 0.65rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    vertical-align: middle;
  }
  /* A wrapper, not the cell itself: display:flex on a <td> takes it out of
     table layout, and its row border stops short of the table edge. */
  .snap-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.35rem;
    align-items: center;
  }
  .empty {
    text-align: center;
    padding: 3rem 1rem;
  }
  .empty h2 {
    margin: 0 0 0.4rem;
    font-size: 1.1rem;
  }
  .error {
    background: var(--danger-surface);
    color: var(--danger-text);
    padding: 0.7rem 1rem;
    border-radius: var(--radius-md);
  }
  .action-msg {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0.6rem 0.8rem;
    margin: 0.5rem 0;
    font-family: var(--mono);
    font-size: 0.82rem;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .small {
    font-size: 0.82rem;
  }
  .mono {
    font-family: var(--mono);
  }
  code {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 0.1rem 0.4rem;
    border-radius: var(--radius-sm);
    font-family: var(--mono);
    font-size: 0.85em;
  }

  /* Snapshot-apply preview — same visual language as the Optimize wizard. */
  .preview-panel {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-surface);
    padding: 1rem 1.2rem;
    margin: 0.5rem 0 1rem;
  }
  .preview-head {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
  }
  .preview-head h2 {
    margin: 0;
    font-size: 1.1rem;
  }
  .preview-head > div {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .preview-head > button {
    margin-left: auto;
  }
  .warning {
    background: var(--warn-surface);
    border: 1px solid var(--warn-border);
    color: var(--warn);
    padding: 0.6rem 0.9rem;
    border-radius: var(--radius-md);
    margin: 0.6rem 0;
    font-size: 0.9rem;
  }
  .plan-summary {
    margin: 0.6rem 0;
    font-size: 0.9rem;
  }
  .plan-table {
    width: 100%;
    border-collapse: collapse;
    margin: 0.4rem 0 0.8rem;
  }
  .plan-table th {
    text-align: left;
    font-size: 0.72rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--fg-muted);
    padding: 0.3rem 0.6rem;
    border-bottom: 1px solid var(--border);
  }
  .plan-table td {
    padding: 0.35rem 0.6rem;
    border-bottom: 1px solid var(--border);
    overflow-wrap: anywhere;
  }
  .plan-table tr.dim {
    opacity: 0.5;
  }
  .plan-table tr.acting td:first-child {
    box-shadow: inset 3px 0 0 var(--accent-strong);
  }
  .plan-act {
    font-weight: 500;
    font-size: 0.85rem;
  }
  .plan-act.disable { color: var(--accent); }
  .plan-act.launcher { color: var(--accent); }
  .plan-act.setting { color: var(--fg-secondary); font-weight: 400; }
  .terminal-reason {
    display: inline-block;
    font-size: 0.74rem;
    padding: 0.15rem 0.5rem;
    border-radius: var(--radius-sm);
    background: var(--bg-muted);
    color: var(--fg-faint);
  }
  .apply-row {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    flex-wrap: wrap;
    margin-top: 0.4rem;
  }
  .apply-result {
    margin-top: 0.8rem;
    padding: 0.6rem 0.9rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
</style>
