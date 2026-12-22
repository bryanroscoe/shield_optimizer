<script lang="ts">
  import AbsentSnapshotApps from "../../../shared/components/AbsentSnapshotApps.svelte";
  import HelpSheet from "../components/HelpSheet.svelte";
  import Unfurl from "../components/Unfurl.svelte";
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import type { Screen } from "../lib/router.svelte";
  import type { SnapshotApplyPlan, SnapshotDriftReport, SnapshotFile } from "../lib/types";
  import { normalizeHardwareId } from "../lib/identity";
  import {
    countSelectedActions,
    countTotalActions,
    driftContextLine,
    driftItemSummary,
    driftKindTag,
    initialRestoreSelection,
    isRowSelected,
    keptPackages,
    launcherSkipNote,
    previewRows,
    previewSummary,
    restoreOutcome,
    snapshotName,
    toggleRowSelection,
    toRestoreSelection,
    type PreviewRow,
    type RestoreOutcomeRow,
    type RestoreSelectionDraft,
  } from "../lib/snapshotPreview";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import ErrorNotice from "../components/ErrorNotice.svelte";
  import { destructiveWarning } from "../../../shared/support";
  import PaywallSheet from "../components/PaywallSheet.svelte";
  import { billing } from "../lib/billing.svelte";
  import Toast from "../components/Toast.svelte";
  import { modal } from "../lib/modal";

  let {
    navigate,
    back,
  }: { navigate: (screen: Screen) => void; back: () => void } = $props();

  let loading = $state(true);
  let error = $state("");
  let locked = $state(false);
  let showPaywall = $state(false);
  let snapshots = $state<SnapshotFile[]>([]);

  let label = $state("");
  let saving = $state(false);
  let busyPath = $state("");
  let driftBusyPath = $state("");
  let driftByPath = $state<Record<string, SnapshotDriftReport>>({});
  let driftErrByPath = $state<Record<string, string>>({});

  // Apply flow: preview first, confirm with the real plan, then apply. The
  // connection the plan was computed against is pinned here: a silent redial
  // can land on a different id-less TV at the same address, so a new
  // generation invalidates the plan just like a different serial.
  let pending = $state<{
    snap: SnapshotFile;
    plan: SnapshotApplyPlan;
    selection: RestoreSelectionDraft;
    serial: string;
    generation: number;
  } | null>(null);
  let unchangedOpen = $state(false);
  let keptOpen = $state(false);
  let absentResult = $state<{ packages: string[]; serial: string; generation: number } | null>(null);
  let deleteTarget = $state<SnapshotFile | null>(null);

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(msg: string, type: "success" | "error" | "info" = "info") {
    toast = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 4200);
  }

  function isLocked(e: unknown): boolean {
    return String(e).includes("LOCKED:");
  }

  async function load() {
    loading = snapshots.length === 0;
    error = "";
    locked = false;
    try {
      snapshots = await api.listSnapshots();
    } catch (e) {
      if (isLocked(e)) locked = true;
      else error = String(e);
    } finally {
      loading = false;
    }
  }

  onMount(load);

  // Pro bought from this screen's paywall: reload instead of leaving the lock up.
  $effect(() => {
    if (locked && session.isPro) untrack(() => void load());
  });

  async function save() {
    if (saving || !session.serial) return;
    saving = true;
    try {
      const snap = await api.saveSnapshot(
        session.serial,
        session.deviceLabel,
        label.trim() || undefined,
      );
      showToast(`Saved "${snap.label ?? snap.device_name}".`, "success");
      label = "";
      await load();
    } catch (e) {
      if (isLocked(e)) showPaywall = true;
      else showToast(String(e), "error");
    } finally {
      saving = false;
    }
  }

  function ownsConnection(serial: string, generation: number): boolean {
    return session.isConnected && serial === session.serial && generation === session.generation;
  }

  const CONNECTION_CHANGED =
    "The TV connection changed since this preview was built, so nothing was applied. Preview again.";

  // A reconnect (even to the same address) or a lost connection closes the
  // preview: its plan and "Now" column describe the previous connection.
  $effect(() => {
    void session.serial;
    void session.generation;
    void session.isConnected;
    untrack(() => {
      driftByPath = {};
      driftErrByPath = {};
      if (absentResult && !ownsConnection(absentResult.serial, absentResult.generation)) absentResult = null;
      if (pending && !ownsConnection(pending.serial, pending.generation)) {
        pending = null;
        showToast(CONNECTION_CHANGED, "error");
      }
    });
  });

  /// Strict hardware-ID match: drift is only offered on snapshots of the same
  /// verified hardware id, never by IP address alone.
  function canCheckDriftFor(snap: SnapshotFile): boolean {
    if (!session.isConnected) return false;
    const devHw = normalizeHardwareId(session.connectedDevice?.properties?.serial_number);
    const snapHw = normalizeHardwareId(snap.hardware_id);
    return Boolean(devHw && snapHw && devHw === snapHw);
  }

  async function checkDrift(snap: SnapshotFile) {
    const serial = session.serial;
    const generation = session.generation;
    if (busyPath || driftBusyPath || !serial) return;
    if (!session.isConnected) {
      showToast("No TV connected. Connect a TV, then check drift again.", "error");
      return;
    }
    driftBusyPath = snap.path;
    const nextErr = { ...driftErrByPath };
    delete nextErr[snap.path];
    driftErrByPath = nextErr;
    try {
      const report = await api.checkSnapshotDrift(serial, snap.path);
      if (!ownsConnection(serial, generation)) {
        showToast("The TV connection changed while checking drift. Try again.", "error");
        return;
      }
      driftByPath = { ...driftByPath, [snap.path]: report };
    } catch (e) {
      if (!ownsConnection(serial, generation)) return;
      if (isLocked(e)) showPaywall = true;
      else {
        const nextReports = { ...driftByPath };
        delete nextReports[snap.path];
        driftByPath = nextReports;
        driftErrByPath = { ...driftErrByPath, [snap.path]: String(e) };
      }
    } finally {
      driftBusyPath = "";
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

  function togglePendingRow(row: PreviewRow) {
    if (!pending) return;
    pending = { ...pending, selection: toggleRowSelection(row, pending.selection) };
  }

  function setAllPendingSelected(select: boolean) {
    if (!pending) return;
    pending = {
      ...pending,
      selection: select
        ? initialRestoreSelection(pending.plan)
        : { packages: new Set(), launcher: false, writes: new Set(), deletes: new Set() },
    };
  }

  async function beginApply(snap: SnapshotFile) {
    const serial = session.serial;
    const generation = session.generation;
    if (busyPath || driftBusyPath || !serial) return;
    if (!session.isConnected) {
      showToast("No TV connected. Connect a TV, then preview again.", "error");
      return;
    }
    busyPath = snap.path;
    absentResult = null;
    try {
      const plan = await api.previewApply(serial, snap.path);
      if (!ownsConnection(serial, generation)) {
        showToast("The TV connection changed while the plan was loading. Preview again.", "error");
        return;
      }
      pending = { snap, plan, selection: initialRestoreSelection(plan), serial, generation };
      unchangedOpen = previewRows(plan, snap.launcher).unchanged.length <= 6;
      keptOpen = false;
    } catch (e) {
      if (isLocked(e)) showPaywall = true;
      else showToast(String(e), "error");
    } finally {
      busyPath = "";
    }
  }

  /// A restore that threw, or finished with items that didn't apply.
  let applyFailure = $state<{ title: string; error: unknown } | null>(null);
  /// What the finished restore skipped or kept, each with the backend's reason.
  let notRestored = $state<RestoreOutcomeRow[]>([]);

  async function confirmApply() {
    const p = pending;
    if (!p) return;
    if (countSelectedActions(p.plan, p.selection) === 0) return;
    pending = null;
    if (!ownsConnection(p.serial, p.generation)) {
      showToast(CONNECTION_CHANGED, "error");
      return;
    }
    const selection = toRestoreSelection(p.plan, p.selection);
    busyPath = p.snap.path;
    applyFailure = null;
    notRestored = [];
    absentResult = null;
    try {
      const res = await api.applySnapshot(p.serial, p.snap.path, selection);
      const absent = res.packages_absent_skipped ?? [];
      absentResult = absent.length && ownsConnection(p.serial, p.generation)
        ? { packages: absent, serial: p.serial, generation: p.generation } : null;
      const outcome = restoreOutcome(res, {
        launcher_to_set: selection.apply_launcher ? p.plan.launcher_to_set : null,
      });
      // Only the summary names a stock launcher left off with its setup
      // helper (Setup Wraith) still on; that is not a clean success either.
      const followUp = res.summary?.includes("Setup Wraith");
      showToast(
        res.summary || "Snapshot applied.",
        outcome.length || followUp || absent.length ? "info" : "success",
      );
      notRestored = outcome;
      if (outcome.length > 0) {
        applyFailure = {
          title: `${outcome.length} item${outcome.length === 1 ? "" : "s"} didn't restore`,
          error: res.summary || "Some changes didn't apply.",
        };
      }
      session.invalidateAll();
    } catch (e) {
      if (isLocked(e)) showPaywall = true;
      else applyFailure = { title: "Couldn't restore the snapshot", error: e };
    } finally {
      busyPath = "";
    }
  }

  async function doDelete(snap: SnapshotFile) {
    deleteTarget = null;
    if (busyPath) return;
    busyPath = snap.path;
    try {
      await api.deleteSnapshot(snap.path);
      dismissDrift(snap.path);
      showToast(`Deleted snapshot "${snapshotName(snap)}".`, "success");
      await load();
    } catch (e) {
      if (isLocked(e)) showPaywall = true;
      else showToast(String(e), "error");
    } finally {
      busyPath = "";
    }
  }

  function fmtDate(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleDateString(undefined, { month: "short", day: "numeric" }) +
      " · " + d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  }

  const rows = $derived(
    pending ? previewRows(pending.plan, pending.snap.launcher) : { acting: [], unchanged: [] },
  );
  const totalActionable = $derived(pending ? countTotalActions(pending.plan) : 0);
  const selectedActionable = $derived(
    pending ? countSelectedActions(pending.plan, pending.selection) : 0,
  );
  const nothingToDo = $derived(pending != null && rows.acting.length === 0);
  const nothingSelected = $derived(pending != null && selectedActionable === 0);
  const homeSkip = $derived(pending ? launcherSkipNote(pending.plan) : null);
  const kept = $derived(pending ? keptPackages(pending.plan) : []);
  const refused = $derived(pending?.plan.settings_refused ?? []);

  // As in ConfirmDialog: the plan scrolls inside the card and Cancel/Restore
  // stay pinned, with a divider once anything is cut off.
  let planBody = $state<HTMLElement>();
  let planContent = $state<HTMLElement>();
  let planOverflowing = $state(false);
  $effect(() => {
    if (!planBody || !planContent) return;
    const scroller = planBody;
    const update = () => (planOverflowing = scroller.scrollHeight > scroller.clientHeight + 1);
    const observer = new ResizeObserver(update);
    observer.observe(scroller);
    observer.observe(planContent);
    update();
    return () => observer.disconnect();
  });
</script>

{#snippet snapshotHelp()}
  <HelpSheet compact title="What snapshots include">
    <p>A snapshot records disabled and absent apps, your Home app and display, audio, HDMI-CEC and screensaver settings. Use it to set this TV up the same way again, for example after a factory reset.</p>
    <p>Restoring lets you choose which recorded apps and settings to apply or skip in Preview restore, and never re-enables, uninstalls, or reinstalls apps. Recorded absent apps are skipped because this TV's hardware ID isn't verified against the snapshot. Fire OS launcher accessibility settings aren't stored in snapshots; turn them on again from Launcher after restoring.</p>
  </HelpSheet>
{/snippet}

<div class="screen">
  <div class="topline">
    <div class="header-left">
      <button class="iconbtn" onclick={back} aria-label="Back">
        <span class="msr">arrow_back</span>
      </button>
    </div>
    <h3 class="header-title">Snapshots <span class="beta-tag">Beta</span></h3>
    <span style="width:44px"></span>
  </div>

  {#if applyFailure}
    <ErrorNotice
      error={applyFailure.error}
      title={applyFailure.title}
      action="Snapshot restore"
      onDismiss={() => {
        applyFailure = null;
        notRestored = [];
      }}
    />
    {#if notRestored.length > 0}
      <ul class="plan-list not-restored" aria-label="Not restored">
        {#each notRestored as row, i (i)}
          <li class="plan-item">
            <span class="plan-key mono">{row.item}</span>
            <span class="plan-why">{row.reason}</span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if absentResult}
    <section aria-label="Recorded absent apps left unchanged">
      <AbsentSnapshotApps packages={absentResult.packages} />
    </section>
  {/if}

  {#if loading}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Loading snapshots…</span>
    </div>
  {:else if locked}
    <div class="locked-card">
      <span class="locked-icon msr">photo_camera_back</span>
      <div class="card-head-row">
        <h2>Snapshots are a Pro feature</h2>
        {@render snapshotHelp()}
      </div>
      <ul class="locked-list" aria-label="What a snapshot does">
        <li>Records disabled apps, catalog apps that aren't installed, your Home app, and display, audio, HDMI-CEC, and screensaver settings</li>
        <li>Restoring disables any recorded apps that are currently enabled and puts the settings back</li>
        <li>It never re-enables anything, and never uninstalls or reinstalls apps</li>
      </ul>
      <button class="primary" onclick={() => (showPaywall = true)}>
        <span class="msr">bolt</span>Unlock Pro
      </button>
      {#if billing.licenseKeyEntry}
        <button class="ghost-link" onclick={() => navigate("more")}>Already have a key? Enter it in More</button>
      {/if}
    </div>
    <div class="spacer"></div>
  {:else if error}
    <ErrorNotice {error} title="Couldn't list snapshots" action="List snapshots" />
    <button class="primary" onclick={load}>Retry</button>
    <div class="spacer"></div>
  {:else}
    <p class="intro">Restoring disables the apps a snapshot recorded as disabled and restores settings. It never re-enables anything or reinstalls apps.</p>

    <!-- Create -->
    <div class="create-card">
      <div class="card-head-row">
        <span class="card-label">Save current setup</span>
        {@render snapshotHelp()}
      </div>
      <div class="create-row">
        <input class="label-input" aria-label="Snapshot label (optional)" bind:value={label} placeholder="Label (optional)" onkeydown={(e) => e.key === "Enter" && save()} />
        <button class="primary small-inline" disabled={saving} onclick={save}>
          {#if saving}<span class="pdot blink"></span>{:else}<span class="msr">add_circle</span>{/if}Save
        </button>
      </div>
    </div>

    <span class="section-label">Saved snapshots</span>
    {#if snapshots.length === 0}
      <p class="lede empty">No snapshots yet.</p>
      <div class="spacer"></div>
    {:else}
      <div class="snap-list">
        {#each snapshots as snap (snap.path)}
          {@const busy = busyPath === snap.path}
          {@const checkingDrift = driftBusyPath === snap.path}
          {@const canDrift = canCheckDriftFor(snap)}
          {@const driftReport = driftByPath[snap.path] ?? null}
          {@const driftErr = driftErrByPath[snap.path] ?? null}
          <div class="snap-card">
            <div class="snap-head">
              <div class="snap-title-wrap">
                <span class="snap-title">{snapshotName(snap)}</span>
                <span class="snap-date mono">{fmtDate(snap.saved_at)}</span>
              </div>
              <button
                class="icon-del"
                disabled={busyPath !== "" || driftBusyPath !== ""}
                onclick={() => (deleteTarget = snap)}
                aria-label={`Delete snapshot ${snapshotName(snap)}`}
              >
                <span class="msr">delete</span>
              </button>
            </div>
            <div class="snap-meta">
              <span class="chip"><span class="msr">block</span>{snap.disabled_count} disabled</span>
              <span class="chip"><span class="msr">tune</span>{snap.settings_count} settings</span>
              {#if snap.launcher}<span class="chip"><span class="msr">home</span>launcher</span>{/if}
            </div>
            <div class="snap-card-actions">
              {#if canDrift}
                <button
                  class="l-btn drift-btn"
                  disabled={busyPath !== "" || driftBusyPath !== ""}
                  onclick={() => checkDrift(snap)}
                >
                  {#if checkingDrift}
                    <span class="pdot blink"></span>Checking…
                  {:else}
                    <span class="msr" aria-hidden="true">compare_arrows</span>Check for drift
                  {/if}
                </button>
              {/if}
              <button
                class="apply-btn"
                disabled={busyPath !== "" || driftBusyPath !== ""}
                onclick={() => beginApply(snap)}
              >
                {#if busy}<span class="pdot blink"></span>Working…{:else}<span class="msr" aria-hidden="true">settings_backup_restore</span>Preview restore{/if}
              </button>
            </div>
            {#if driftErr}
              <div class="drift-error" role="alert">
                <span class="msr" aria-hidden="true">warning</span>
                <span class="drift-error-text">{driftErr}</span>
                <button class="drift-close" onclick={() => dismissDrift(snap.path)} aria-label="Dismiss drift check error">
                  <span class="msr">close</span>
                </button>
              </div>
            {:else if driftReport}
              {#if driftReport.items.length === 0}
                <div class="callout teal drift-clean" role="status" data-drift-status="clean">
                  <span class="msr" aria-hidden="true">check_circle</span>
                  <span class="drift-clean-text">{driftReport.device_name} matches '{driftReport.snapshot_name}'.</span>
                  <button class="drift-close" onclick={() => dismissDrift(snap.path)} aria-label="Dismiss drift result">
                    <span class="msr">close</span>
                  </button>
                </div>
              {:else}
                {@const count = driftReport.items.length}
                {@const ctx = driftContextLine(driftReport)}
                <div class="drift-card" role="region" aria-label="Drift check result" data-drift-status="drifted">
                  <div class="drift-head">
                    <div class="drift-title-wrap">
                      <strong class="drift-title">{count} {count === 1 ? "change" : "changes"} since this snapshot</strong>
                      {#if ctx}<span class="drift-context mono">{ctx}</span>{/if}
                    </div>
                    <button class="drift-close" onclick={() => dismissDrift(snap.path)} aria-label="Dismiss drift result">
                      <span class="msr">close</span>
                    </button>
                  </div>
                  <ul class="drift-list" aria-label="Detected drift">
                    {#each driftReport.items as item (`${item.kind}:${item.key}`)}
                      <li class="drift-item">
                        <span class="drift-kind mono">{driftKindTag(item.kind)}</span>
                        <span class="drift-detail">{driftItemSummary(item)}</span>
                      </li>
                    {/each}
                  </ul>
                  <button
                    class="primary drift-restore-btn"
                    disabled={busyPath !== "" || driftBusyPath !== ""}
                    onclick={() => beginApply(snap)}
                  >
                    <span class="msr" aria-hidden="true">settings_backup_restore</span>Preview restore…
                  </button>
                  <p class="drift-footnote">
                    Preview restore shows every change before anything runs. It never uninstalls apps.
                  </p>
                </div>
              {/if}
            {/if}
          </div>
        {/each}
      </div>
      <div class="spacer"></div>
    {/if}
  {/if}

  {#if pending}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="plan-overlay" use:modal={{ onClose: () => (pending = null) }} onclick={() => (pending = null)}>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="plan-card"
        role="dialog"
        aria-modal="true"
        aria-labelledby="plan-title"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
      >
        <div class="plan-body" bind:this={planBody}>
          <div class="plan-content" bind:this={planContent}>
            <span class="plan-icon msr" aria-hidden="true">settings_backup_restore</span>
            <h3 id="plan-title">Restore "{snapshotName(pending.snap)}"?</h3>
            <p class="plan-target">
              to <strong>{session.deviceLabel}</strong>
            </p>

            {#if pending.plan.cross_device_warning}
              <p class="plan-warning" role="alert">
                <span class="msr">warning</span>{pending.plan.cross_device_warning}
              </p>
            {/if}

            <AbsentSnapshotApps packages={pending.plan.packages_absent_skipped ?? []} />
            <p class="plan-summary mono">{previewSummary(pending.plan, pending.selection)}</p>

            {#if homeSkip}
              <p class="plan-skip" data-testid="home-skip">
                <span class="msr" aria-hidden="true">home</span>
                <span>The Home app won't change: {homeSkip}</span>
              </p>
            {/if}
            {#if kept.length > 0}
              <div class="plan-skip" data-testid="kept-for-home">
                <span class="msr" aria-hidden="true">info</span>
                <div class="refused-text">
                  <span>Kept on so the TV keeps a Home screen:</span>
                  <ul class="kept-list" aria-label="Kept on">
                    {#each kept as k (k.package)}
                      <li>
                        <span class="mono">{k.package}</span>{#if kept.length <= 2}<span class="kept-why">{k.reason}</span>{/if}
                      </li>
                    {/each}
                  </ul>
                  {#if kept.length > 2}
                    <Unfurl label="Why each is kept" open={keptOpen} onToggle={() => (keptOpen = !keptOpen)}>
                      <ul class="kept-list">
                        {#each kept as k (k.package)}
                          <li><span class="mono">{k.package}</span><span class="kept-why">{k.reason}</span></li>
                        {/each}
                      </ul>
                    </Unfurl>
                  {/if}
                </div>
              </div>
            {/if}

            {#if refused.length > 0}
              <div class="plan-skip" data-testid="refused-settings">
                <span class="msr" aria-hidden="true">warning</span>
                <span class="refused-text">
                  <span>
                    {refused.length === 1
                      ? "1 setting in this file is not one snapshots restore and will be skipped."
                      : `${refused.length} settings in this file are not ones snapshots restore and will be skipped.`}
                  </span>
                  <HelpSheet title="Skipped settings">
                    <p>Snapshots restore only the settings this app saves. These are never written:</p>
                    <ul class="refused-keys">
                      {#each refused as key, i (i)}
                        <li class="mono">{key}</li>
                      {/each}
                    </ul>
                  </HelpSheet>
                </span>
              </div>
            {/if}

            {#if nothingToDo}
              <p class="plan-empty">
                {(pending.plan.packages_absent_skipped?.length ?? 0) > 0
                  ? "Nothing to change. Recorded absent apps are skipped."
                  : homeSkip || kept.length > 0 || refused.length > 0 || (pending.plan.packages_protected?.length ?? 0) > 0
                  ? "Nothing to change. Everything else already matches the snapshot."
                  : "This TV already matches the snapshot — nothing to change."}
              </p>
            {:else}
              <div class="plan-heading-row">
                <span class="plan-heading">What happens</span>
                {#if rows.acting.length > 1}
                  <button
                    class="plan-select-toggle"
                    onclick={() => setAllPendingSelected(selectedActionable < totalActionable)}
                  >
                    {selectedActionable < totalActionable ? "Select all" : "Skip all"}
                  </button>
                {/if}
              </div>
              <ul class="plan-list" aria-label="Changes">
                {#each rows.acting as row (`${row.kind}:${row.item}`)}
                  {@const included = isRowSelected(row, pending.selection)}
                  <li class="plan-item selectable" class:acting={included} class:dim={!included} class:skipped={!included}>
                    <label class="plan-row-toggle">
                      <input
                        type="checkbox"
                        checked={included}
                        aria-label={`Apply ${row.item}`}
                        onchange={() => togglePendingRow(row)}
                      />
                      <span class="plan-key mono">{row.item}</span>
                      <span class="plan-now"><span class="now-label">Now</span><span class="mono">{row.now}</span></span>
                      {#if included}
                        <span class="plan-act {row.kind}">{row.result}</span>
                      {:else}
                        <span class="plan-reason">Skipped</span>
                      {/if}
                    </label>
                  </li>
                {/each}
              </ul>
            {/if}

            {#if rows.unchanged.length > 0}
              <button class="plan-toggle" onclick={() => (unchangedOpen = !unchangedOpen)} aria-expanded={unchangedOpen}>
                {rows.unchanged.length} already match or are skipped
                <span class="msr" class:flip={unchangedOpen}>expand_more</span>
              </button>
              {#if unchangedOpen}
                <ul class="plan-list" aria-label="No change">
                  {#each rows.unchanged as row, i (i)}
                    <li class="plan-item dim">
                      <span class="plan-key mono">{row.item}</span>
                      <span class="plan-now"><span class="now-label">Now</span><span class="mono">{row.now}</span></span>
                      <span class="plan-reason" class:long={row.result.length > 24}>{row.result}</span>
                    </li>
                  {/each}
                </ul>
              {/if}
            {/if}

            {#if destructiveWarning(session.support)}
              <p class="plan-support-warning" data-testid="support-warning" role="alert">
                <span class="msr" aria-hidden="true">warning</span>{destructiveWarning(session.support)}
              </p>
            {/if}

            <p class="plan-note">
              Restore never re-enables anything or reinstalls apps. Settings that were unset when the
              snapshot was saved are reset to the TV's defaults.
            </p>
            <HelpSheet title="Re-enabling an app">
              <p>A restore never re-enables apps. To re-enable one afterward, use Enable in the app's sheet, or Emergency recovery in More.</p>
            </HelpSheet>
          </div>
        </div>

        <div class="plan-actions" class:divided={planOverflowing}>
          <button class="ghost small" onclick={() => (pending = null)}>Cancel</button>
          <button class="primary small" disabled={nothingToDo || nothingSelected} onclick={confirmApply}>
            {selectedActionable > 0 && selectedActionable < totalActionable
              ? `Restore (${selectedActionable})`
              : "Restore"}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <ConfirmDialog
    open={deleteTarget !== null}
    danger
    icon="delete"
    title={deleteTarget ? `Delete snapshot "${snapshotName(deleteTarget)}"?` : "Delete snapshot?"}
    message={deleteTarget
      ? `Saved ${fmtDate(deleteTarget.saved_at)} · ${deleteTarget.filename}. This permanently deletes the saved file from this phone. Deleting a local snapshot does not change the TV.`
      : ""}
    confirmLabel="Delete"
    onConfirm={() => deleteTarget && doDelete(deleteTarget)}
    onCancel={() => (deleteTarget = null)}
  />

  <PaywallSheet open={showPaywall} {navigate} onClose={() => (showPaywall = false)} />
  <Toast message={toast} type={toastType} />
</div>

<style>
  .plan-support-warning {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--danger);
  }
  .plan-support-warning .msr {
    font-size: 18px;
    flex: none;
  }
  .header-left {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .header-title {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .locked-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 12px;
    padding: 32px 20px;
    border-radius: 22px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-top: 20px;
  }
  .locked-icon {
    font-size: 44px;
    color: var(--accent);
  }
  .locked-card h2 {
    margin: 0;
    font-size: 20px;
    font-weight: 700;
  }
  .locked-list {
    align-self: stretch;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding-left: 20px;
    font-size: 13px;
    color: var(--muted);
    line-height: 1.45;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .locked-card :global(.help-link) {
    align-self: center;
  }
  .locked-card .primary {
    max-width: 260px;
  }

  .card-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .create-card {
    padding: 16px;
    border-radius: 18px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-bottom: 6px;
  }
  .card-label {
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.12em;
    color: var(--dim);
    text-transform: uppercase;
  }
  .create-row {
    display: flex;
    gap: 8px;
  }
  .label-input {
    flex: 1;
    min-width: 0;
    min-height: 44px;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 11px;
    padding: 0 12px;
    color: var(--text);
    font-size: 13px;
  }
  .label-input:focus {
    outline: 2px solid var(--accent);
    border-color: transparent;
  }
  .small-inline {
    width: auto;
    min-height: 44px;
    padding: 0 18px;
    font-size: 14px;
    border-radius: 11px;
    flex: none;
    gap: 6px;
  }
  .small-inline .msr {
    font-size: 18px;
  }

  .snap-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .snap-card {
    padding: 15px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .snap-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .snap-title-wrap {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .snap-title {
    font-size: 15px;
    font-weight: 700;
  }
  .snap-date {
    font-size: 11px;
    color: var(--muted);
  }
  .icon-del {
    background: transparent;
    border: none;
    color: var(--dim);
    cursor: pointer;
    padding: 2px;
    flex: none;
  }
  .icon-del:active {
    color: var(--danger);
  }
  .icon-del .msr {
    font-size: 20px;
  }
  .snap-meta {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--text-soft);
    background: var(--surface-2);
    border: 1px solid var(--line);
    padding: 4px 9px;
    border-radius: 8px;
  }
  .chip .msr {
    font-size: 14px;
    color: var(--muted);
  }
  .snap-card-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .snap-card-actions > button {
    flex: 1 1 130px;
  }
  .l-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 44px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--text);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .l-btn:active {
    background: var(--canvas);
  }
  .l-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .l-btn .msr {
    font-size: 18px;
    color: var(--accent);
  }
  .drift-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border-radius: 12px;
    background: var(--canvas);
    border: 1px solid var(--line);
  }
  .drift-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }
  .drift-title-wrap {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .drift-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--text);
  }
  .drift-context {
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .drift-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 32px;
    min-height: 32px;
    padding: 0;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    flex: none;
  }
  .drift-close .msr {
    font-size: 18px;
  }
  .drift-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .drift-item {
    display: flex;
    align-items: baseline;
    gap: 7px;
    font-size: 12px;
    line-height: 1.4;
  }
  .drift-kind {
    flex: none;
    font-size: 9px;
    font-weight: 700;
    letter-spacing: 0.06em;
    padding: 2px 6px;
    border-radius: 5px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    color: var(--muted);
  }
  .drift-detail {
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--text-soft);
  }
  .drift-restore-btn {
    min-height: 42px;
    font-size: 13px;
    gap: 6px;
  }
  .drift-restore-btn .msr {
    font-size: 18px;
  }
  .drift-footnote {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }
  .drift-clean {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
  }
  .drift-clean-text {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    line-height: 1.4;
  }
  .drift-error {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger);
    font-size: 12px;
    line-height: 1.4;
  }
  .drift-error .msr {
    font-size: 18px;
    flex: none;
  }
  .drift-error-text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .plan-heading-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-top: 4px;
  }
  .plan-heading-row .plan-heading {
    margin-top: 0;
  }
  .plan-select-toggle {
    border: none;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 11px;
    font-weight: 600;
    padding: 4px 6px;
    border-radius: 6px;
    cursor: pointer;
  }
  .plan-item.selectable {
    display: block;
    padding: 0;
  }
  .plan-row-toggle {
    display: grid;
    grid-template-columns: auto minmax(min(8.5em, 45%), 1fr) auto;
    gap: 4px 8px;
    align-items: center;
    padding: 9px 11px;
    cursor: pointer;
  }
  .plan-row-toggle input[type="checkbox"] {
    grid-row: 1 / 3;
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .plan-row-toggle .plan-key {
    grid-column: 2 / -1;
  }
  .plan-item.skipped .plan-key {
    text-decoration: line-through;
  }
  .apply-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-height: 44px;
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    border-radius: 12px;
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--accent);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .apply-btn:active {
    background: color-mix(in srgb, var(--accent) 6%, transparent);
  }
  .apply-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .apply-btn .msr {
    font-size: 18px;
  }

  .plan-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: max(16px, env(safe-area-inset-top)) max(16px, env(safe-area-inset-right))
      max(16px, env(safe-area-inset-bottom)) max(16px, env(safe-area-inset-left));
    box-sizing: border-box;
    overscroll-behavior: contain;
    z-index: 400;
  }
  /* max-height: 100% of the fixed overlay follows Android's dynamic bars,
     where 100vh does not. */
  .plan-card {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 22px;
    width: 100%;
    max-width: 340px;
    max-height: 100%;
    overflow: hidden;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.7);
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
  }
  .plan-body {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 22px 22px 8px;
  }
  .plan-content {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .plan-icon {
    font-size: 36px;
    color: var(--accent);
    align-self: center;
  }
  .plan-card h3 {
    margin: 0;
    font-size: 17px;
    font-weight: 700;
    text-align: center;
  }
  .plan-target {
    margin: 0 0 4px;
    font-size: 12px;
    color: var(--muted);
    text-align: center;
  }
  .plan-warning {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 2px 0 6px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--amber) 42%, transparent);
    border-radius: 10px;
    background: color-mix(in srgb, var(--amber) 10%, transparent);
    color: var(--amber);
    font-size: 12px;
    line-height: 1.4;
  }
  .plan-warning .msr {
    flex: none;
    font-size: 17px;
  }
  .plan-skip {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 0 0 4px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--canvas);
    color: var(--text-soft);
    font-size: 12px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .refused-text {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    min-width: 0;
  }
  .refused-keys {
    margin: 8px 0 0;
    padding-left: 20px;
    overflow-wrap: anywhere;
  }
  .kept-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding-left: 18px;
    overflow-wrap: anywhere;
  }
  .kept-why {
    display: block;
    color: var(--muted);
  }
  .plan-skip .msr {
    flex: none;
    font-size: 17px;
    color: var(--muted);
  }
  .plan-empty {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
    text-align: center;
  }
  .plan-summary {
    margin: 0 0 4px;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.45;
    text-align: center;
  }
  .plan-heading {
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.12em;
    color: var(--dim);
    text-transform: uppercase;
    margin-top: 4px;
  }
  .plan-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .plan-item {
    display: grid;
    /* The current value keeps room for a word; the reason chip wraps instead. */
    grid-template-columns: minmax(min(8.5em, 50%), 1fr) auto;
    gap: 4px 10px;
    padding: 9px 11px;
    border-radius: 11px;
    background: var(--canvas);
    border: 1px solid var(--line);
  }
  .plan-item.acting {
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .plan-item.dim {
    opacity: 0.6;
  }
  .plan-key {
    grid-column: 1 / -1;
    font-size: 11px;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .plan-now {
    display: flex;
    gap: 6px;
    align-items: baseline;
    min-width: 0;
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .now-label {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--dim);
    flex: none;
  }
  .plan-act {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
    text-align: right;
    overflow-wrap: anywhere;
    max-width: 60vw;
  }
  .plan-act.setting,
  .plan-act.reset {
    color: var(--text-soft);
    font-weight: 500;
  }
  .not-restored {
    margin: -4px 0 12px;
  }
  .plan-why {
    grid-column: 1 / -1;
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .plan-reason {
    font-size: 10px;
    padding: 2px 7px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--text) 7%, transparent);
    color: var(--muted);
    align-self: center;
    text-align: right;
  }
  /* A sentence-long reason (a skipped Home app) gets its own line. */
  .plan-reason.long {
    grid-column: 1 / -1;
    justify-self: start;
    text-align: left;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .beta-tag {
    margin-left: 4px;
    padding: 2px 6px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--amber) 14%, transparent);
    color: var(--amber);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    vertical-align: middle;
  }
  .intro {
    margin: 0 0 12px;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
  }
  .plan-toggle {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    min-height: 36px;
    padding: 0 8px;
    border: none;
    border-radius: 9px;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    flex: none;
  }
  .plan-toggle .msr {
    font-size: 18px;
    transition: transform 0.15s;
  }
  .plan-toggle .msr.flip {
    transform: rotate(180deg);
  }
  .plan-note {
    margin: 4px 0 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.45;
  }
  .plan-actions {
    flex: none;
    display: flex;
    gap: 10px;
    padding: 8px 22px 22px;
    border-top: 1px solid transparent;
  }
  .plan-actions.divided {
    border-top-color: var(--line);
    padding-top: 14px;
  }
  .plan-actions .ghost,
  .plan-actions .primary {
    flex: 1;
  }
</style>
