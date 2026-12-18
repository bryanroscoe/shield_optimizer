<script lang="ts">
  import { api } from "$lib/api";
  import type {
    AppStorage,
    AppUsage,
    BackgroundRestrictionLevel,
    BackgroundRestrictionMode,
    BackgroundRestrictionState,
    RecentBackgroundApp,
    Safety,
  } from "$lib/types";
  import type { AppReportDevice, AppReportState } from "$lib/app-report";
  import AppReportDialog from "$lib/components/AppReportDialog.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import {
    formatBytes,
    hasStorage,
    measuredAt,
    type AppMeasurements,
    type MeasureStatus,
  } from "$lib/app-details";
  import { daysSinceUsed, usageLabel } from "$lib/usage";
  import Icon from "$lib/components/Icon.svelte";

  // The one detail panel every app row opens — App List, "Everything else"
  // and the Optimize wizard all render it through AppRow, so a figure cannot
  // read one way in one table and another way in the next. Disable, enable
  // and uninstall stay on the row, behind their existing guarded paths.
  // "Force stop" is the one device action here, as on the phone's app sheet:
  // nothing persists (the app starts again on next launch), so it needs no
  // safety gate, and a stop re-measures so RAM reads "Not running".
  // "Re-measure" re-runs the same three reads.
  // "Report this app" only builds text for the user to copy, save or paste;
  // it changes nothing on the device and nothing about the verdict.
  let {
    package: pkg,
    kindLabel,
    kindClass,
    reason,
    description,
    reviewedAt,
    serial,
    measures,
    memoryMb,
    usage,
    storage,
    onRemeasure,
    appName,
    appState = null,
    verdict = null,
    reportDevice,
    startsAtBoot = null,
    recentBackground = null,
    onBackgroundChanged,
  }: {
    package: string;
    kindLabel: string;
    kindClass: string;
    reason: string;
    description?: string;
    /// The catalog entry's review date, passed only for a catalog verdict.
    reviewedAt?: string;
    serial?: string;
    measures?: AppMeasurements;
    memoryMb?: number;
    usage?: AppUsage;
    storage?: AppStorage;
    onRemeasure?: () => void;
    appName?: string;
    appState?: "enabled" | "disabled" | "missing" | null;
    /// The verdict the row shows, or null when the lookup did not complete.
    verdict?: Safety | null;
    /// Present when the page can say which device family this is.
    reportDevice?: AppReportDevice;
    startsAtBoot?: boolean | null;
    recentBackground?: RecentBackgroundApp | null;
    onBackgroundChanged?: (pkg: string, state: BackgroundRestrictionState | null) => void;
  } = $props();

  let reportOpen = $state(false);

  let stopBusy = $state(false);
  let stopMessage = $state<{ ok: boolean; text: string } | null>(null);
  // Hidden for a package the device says is not installed, and disabled while
  // its state is unknown, matching the phone.
  let offerForceStop = $derived(!!serial && appState !== "missing");

  async function forceStop() {
    if (!serial || stopBusy || appState == null) return;
    const target = serial;
    const name = appName || pkg;
    stopBusy = true;
    stopMessage = null;
    try {
      const r = await api.forceStop(target, pkg);
      if (serial !== target) return;
      stopMessage = r.ok
        ? { ok: true, text: `Stopped ${name}.` }
        : { ok: false, text: r.message || "Couldn't stop the app." };
      if (r.ok) onRemeasure?.();
    } catch (e) {
      if (serial !== target) return;
      stopMessage = { ok: false, text: String(e) };
    } finally {
      stopBusy = false;
    }
  }

  /// The figures the panel shows, and only those: a read that failed or never
  /// ran is null, while a successful read with no process is "not running".
  function reportState(): AppReportState {
    const memRead = measures?.memory.status === "ready";
    const running = memRead ? memoryMb !== undefined && memoryMb > 0 : null;
    let reported: AppReportState["storage"] = null;
    if (measures?.storage.status === "ready" && hasStorage(storage)) {
      reported = { source: "diskstats", ...storage };
    } else if (apk.status === "ready") {
      reported = { source: "apk_files", app_bytes: apk.value.app_bytes, data_bytes: null, cache_bytes: null };
    }
    return {
      status: appState,
      running,
      ramMb: running ? (memoryMb ?? null) : null,
      storage: reported,
    };
  }

  type ApkRead =
    | { status: "idle" }
    | { status: "loading" }
    | { status: "ready"; at: number; value: AppStorage }
    | { status: "unavailable"; at: number; reason: string };

  /// The fallback for a package diskstats has no row for: its APK files only.
  let apk = $state<ApkRead>({ status: "idle" });
  let apkToken = 0;

  let storageSettled = $derived(
    measures?.storage.status === "ready" || measures?.storage.status === "unavailable",
  );
  let needsApkFallback = $derived(!!serial && storageSettled && !hasStorage(storage));

  $effect(() => {
    if (!needsApkFallback || !serial) {
      apk = { status: "idle" };
      return;
    }
    // Keyed on the batch read it is falling back from: a re-measure starts a
    // fresh fallback, and a reply to an older one is dropped.
    void measures?.storage;
    const token = ++apkToken;
    const target = serial;
    apk = { status: "loading" };
    api.appApkSize(target, pkg).then(
      (value) => {
        if (token !== apkToken) return;
        apk = hasStorage(value)
          ? { status: "ready", at: Date.now(), value }
          : { status: "unavailable", at: Date.now(), reason: "no APK size reported" };
      },
      (e) => {
        if (token !== apkToken) return;
        apk = { status: "unavailable", at: Date.now(), reason: String(e) };
      },
    );
  });

  let busy = $derived(
    !!measures &&
      (measures.memory.status === "loading" ||
        measures.usage.status === "loading" ||
        measures.storage.status === "loading"),
  );

  type BgRead =
    | { status: "idle" }
    | { status: "loading" }
    | { status: "ready"; at: number; value: BackgroundRestrictionState }
    | { status: "unavailable"; at: number; reason: string };

  let bgRead = $state<BgRead>({ status: "idle" });
  let bgToken = 0;
  let bgBusy = $state(false);
  let bgActionMsg = $state<{ ok: boolean; warn?: boolean; text: string } | null>(null);
  let lastBgKey = "";

  function isValidBgState(raw: unknown): raw is BackgroundRestrictionState {
    if (!raw || typeof raw !== "object") return false;
    const candidate = raw as Record<string, unknown>;
    return typeof candidate.level === "string" && Array.isArray(candidate.ops);
  }

  $effect(() => {
    const target = serial ?? "";
    const currentPkg = pkg;
    const available = !!target && appState !== "missing";
    const key = `${target}|${currentPkg}`;
    if (key !== lastBgKey) {
      lastBgKey = key;
      bgActionMsg = null;
      bgBusy = false;
    }
    if (!available) {
      bgRead = { status: "idle" };
      return;
    }
    void measures?.memory;
    const token = ++bgToken;
    bgRead = { status: "loading" };
    api.appBackgroundState(target, currentPkg).then(
      (value) => {
        if (token !== bgToken) return;
        if (isValidBgState(value)) {
          bgRead = { status: "ready", at: Date.now(), value };
          onBackgroundChanged?.(currentPkg, value);
        } else {
          bgRead = { status: "unavailable", at: Date.now(), reason: "background state unavailable" };
        }
      },
      (e) => {
        if (token !== bgToken) return;
        bgRead = { status: "unavailable", at: Date.now(), reason: String(e) };
      },
    );
  });

  let bgState = $derived(bgRead.status === "ready" ? bgRead.value : null);
  let bgLevel = $derived<BackgroundRestrictionLevel | null>(bgState?.level ?? null);
  let bgUnsupported = $derived(bgState ? !bgState.supported : false);
  let restrictProtected = $derived(
    verdict?.kind === "never_disable" || pkg === "android" || pkg === "system",
  );
  let safetyUnknown = $derived(verdict === null);
  let canRestrict = $derived(
    !!serial &&
      appState !== "missing" &&
      appState != null &&
      !restrictProtected &&
      !safetyUnknown &&
      !bgUnsupported &&
      bgRead.status !== "unavailable",
  );
  let canReset = $derived(
    !!serial &&
      appState !== "missing" &&
      appState != null &&
      !bgUnsupported &&
      bgRead.status !== "unavailable",
  );

  async function applyBackground(mode: BackgroundRestrictionMode) {
    if (!serial || bgBusy || appState == null) return;
    if (mode !== "reset" && (restrictProtected || safetyUnknown)) return;
    const target = serial;
    const token = ++bgToken;
    bgBusy = true;
    bgActionMsg = null;
    try {
      const r = await api.setAppBackgroundRestriction(target, pkg, mode);
      if (serial !== target) return;
      if (isValidBgState(r.state)) {
        bgRead = { status: "ready", at: Date.now(), value: r.state };
        onBackgroundChanged?.(pkg, r.state);
      }
      bgActionMsg = {
        ok: r.ok,
        warn: Boolean(r.partial),
        text: r.message || (r.ok ? "Updated background behavior." : "Couldn't update background behavior."),
      };
      if (mode === "strict" && (r.ok || r.partial)) onRemeasure?.();
    } catch (e) {
      if (serial !== target) return;
      bgActionMsg = { ok: false, text: String(e) };
    } finally {
      if (token === bgToken || serial === target) bgBusy = false;
    }
  }

  function bgLevelLabel(level: BackgroundRestrictionLevel): string {
    switch (level) {
      case "default":
        return "Default";
      case "keep_asleep":
        return "Kept asleep";
      case "strict":
        return "Strict block";
      case "custom":
        return "Custom";
      case "unsupported":
        return "Unsupported";
      case "unknown":
        return "Unknown";
    }
  }

  let backgroundValue = $derived.by(() => {
    if (!serial || appState === "missing") return null;
    const cues: string[] = [];
    if (startsAtBoot === true) cues.push("Starts at boot");
    if (recentBackground) cues.push(`Ran recently (${recentBackground.summary})`);
    const cueText = cues.join(" · ");
    if (bgRead.status === "idle" || bgRead.status === "loading") {
      return {
        value: bgRead.status === "idle" ? "Not read yet" : "Reading…",
        scope: cueText || "Background restriction state",
      };
    }
    if (bgRead.status === "unavailable") {
      return {
        value: "Unavailable",
        scope: `${cueText ? `${cueText} · ` : ""}Couldn't read appops at ${measuredAt(bgRead.at)} — ${bgRead.reason}`,
        warn: true,
      };
    }
    const state = bgRead.value;
    const opsSummary = state.ops.map((o) => `${o.op}: ${o.mode}`).join(", ");
    const scopeParts = [cueText, state.note, `Read at ${measuredAt(bgRead.at)}${opsSummary ? ` · ${opsSummary}` : ""}`].filter(Boolean);
    return {
      value: bgLevelLabel(state.level),
      scope: scopeParts.join(" · "),
      warn: !state.supported || state.level === "unknown",
    };
  });

  function pending(m: MeasureStatus): string | null {
    if (m.status === "idle") return "Not read yet";
    if (m.status === "loading") return "Reading…";
    return null;
  }

  function sized(bytes: number | null): string {
    return formatBytes(bytes) ?? "unavailable";
  }

  let memoryValue = $derived.by(() => {
    const m = measures?.memory;
    if (!m) return null;
    const p = pending(m);
    if (p) return { value: p, scope: "RAM in use" };
    if (m.status === "unavailable") {
      return { value: "Unavailable", scope: `Couldn't read RAM use at ${measuredAt(m.at)} — ${m.reason}`, warn: true };
    }
    if (m.status !== "ready") return null;
    if (memoryMb !== undefined && memoryMb > 0) {
      return {
        value: `${memoryMb.toFixed(memoryMb >= 100 ? 0 : 1)} MB PSS`,
        scope: `RAM in use at ${measuredAt(m.at)}, summed over this app's processes. Stopping the app may free less.`,
      };
    }
    return {
      value: "Not running",
      scope: `Not running at ${measuredAt(m.at)}`,
    };
  });

  let storageValue = $derived.by(() => {
    const m = measures?.storage;
    if (!m) return null;
    if (m.status === "idle" || m.status === "loading") {
      return { value: pending(m) ?? "", scope: "Storage used" };
    }
    if (m.status === "ready" && hasStorage(storage)) {
      const cache = formatBytes(storage.cache_bytes);
      return {
        value: `App ${sized(storage.app_bytes)} · Data ${sized(storage.data_bytes)}${cache ? ` (incl. ${cache} cache)` : " · cache unavailable"}`,
        scope: `Storage, not RAM · read at ${measuredAt(m.at)} · Android updates these sizes on its own schedule, so they can be older than the read`,
      };
    }
    const why =
      m.status === "unavailable"
        ? `Couldn't read storage size at ${measuredAt(m.at)} — ${m.reason}`
        : `Storage size not reported at ${measuredAt(m.at)}`;
    if (apk.status === "loading") return { value: "Reading APK size…", scope: why };
    if (apk.status === "ready") {
      return {
        value: `APK files ${sized(apk.value.app_bytes)} · data and cache unavailable`,
        scope: `${why}. APK files only, measured at ${measuredAt(apk.at)}; excludes compiled code, data and cache`,
      };
    }
    if (apk.status === "unavailable") {
      return { value: "Unavailable", scope: `${why}. Couldn't read APK size either — ${apk.reason}`, warn: true };
    }
    return { value: "Unavailable", scope: why, warn: true };
  });

  let usageValue = $derived.by(() => {
    const m = measures?.usage;
    if (!m) return null;
    const p = pending(m);
    if (p) return { value: p, scope: "Last used" };
    if (m.status === "unavailable") {
      return { value: "Unavailable", scope: `Couldn't read usage history at ${measuredAt(m.at)} — ${m.reason}`, warn: true };
    }
    if (m.status !== "ready") return null;
    const history = "Android keeps about a year of history and clears it on a factory reset";
    if (!usage || daysSinceUsed(usage) === null) {
      return {
        value: "No recorded use",
        scope: `As of ${measuredAt(m.at)} · ${history}, so this isn't proof it was never opened`,
      };
    }
    const launches = usage.launch_count === 1 ? "1 launch" : `${usage.launch_count} launches`;
    return {
      value: `${usageLabel(usage).replace(/^./, (c) => c.toUpperCase())} · ${launches}`,
      scope: `${usage.last_used} · read at ${measuredAt(m.at)} · ${history}`,
    };
  });
</script>

<div class="safety-detail">
  <span class={`safety-detail-kind safety-${kindClass}`}>{kindLabel}</span>
  <p class="safety-detail-reason">{reason}</p>
  <!-- Only when the reason does not already contain it: a catalog verdict
       appends the app's own description to its sentence. -->
  {#if description && !reason.includes(description.trim())}
    <p class="muted small safety-detail-desc">{description}</p>
  {/if}
  <p class="muted small safety-detail-source mono">
    {pkg}{#if reviewedAt}<span class="safety-detail-reviewed">{` · Reviewed ${reviewedAt}`}</span>{/if}
  </p>

  {#if measures || backgroundValue}
    <dl class="measures" aria-label="Measurements">
      {#each [
        { key: "ram", label: "RAM", m: memoryValue },
        { key: "storage", label: "Storage", m: storageValue },
        { key: "usage", label: "Last used", m: usageValue },
        { key: "background", label: "Background", m: backgroundValue },
      ] as row (row.key)}
        {#if row.m}
          <div class="measure" data-measure={row.key}>
            <dt>{row.label}</dt>
            <dd>
              <span class="measure-value" class:warn={"warn" in row.m && row.m.warn}>{row.m.value}</span>
              <span class="measure-scope">{row.m.scope}</span>
            </dd>
          </div>
        {/if}
      {/each}
    </dl>
  {/if}
  {#if serial && appState !== "missing"}
    <div class="bg-controls">
      <div class="bg-controls-row">
        <HelpTip label="Background restriction" inline>
          <p><strong>Keep asleep</strong> sets <code>RUN_ANY_IN_BACKGROUND</code> to <code>ignore</code> (Android 9+).</p>
          <p><strong>Strict background block</strong> also sets <code>RUN_IN_BACKGROUND</code>, <code>WAKE_LOCK</code>, and <code>START_FOREGROUND</code> to <code>ignore</code>, then kills background processes (<code>am kill</code>).</p>
          <p><strong>Wake up</strong> resets those ops back to <code>default</code>.</p>
        </HelpTip>
        <div class="bg-buttons">
          <button
            class="remeasure"
            disabled={bgBusy || !canRestrict || bgLevel === "keep_asleep"}
            onclick={() => applyBackground("keep_asleep")}
          >
            {bgBusy ? "Applying…" : "Keep asleep"}
          </button>
          <button
            class="remeasure"
            disabled={bgBusy || !canRestrict || bgLevel === "strict"}
            onclick={() => applyBackground("strict")}
          >
            {bgBusy ? "Applying…" : "Strict block"}
          </button>
          <button
            class="remeasure"
            disabled={bgBusy || !canReset || bgLevel === "default"}
            onclick={() => applyBackground("reset")}
          >
            Wake up
          </button>
        </div>
      </div>
      {#if restrictProtected}
        <p class="muted small bg-note">Protected app — Keep asleep and Strict block are disabled. Wake up can still reset defaults.</p>
      {:else if safetyUnknown}
        <p class="muted small bg-note">Safety unavailable — Keep asleep and Strict block stay disabled until safety completes.</p>
      {/if}
      <p class="stop-status small" class:warn={bgActionMsg && (!bgActionMsg.ok || bgActionMsg.warn)} role="status">{bgActionMsg?.text ?? ""}</p>
    </div>
  {/if}
    <div class="panel-actions">
      <a class="remeasure" href={`/catalog?package=${encodeURIComponent(pkg)}`}>Research sources</a>
      {#if measures && onRemeasure}
        <button class="remeasure" onclick={() => onRemeasure?.()} disabled={busy}>
          <Icon name="refresh" size={14} /> {busy ? "Measuring…" : "Re-measure"}
        </button>
      {/if}
      {#if offerForceStop}
        <button class="remeasure force-stop" onclick={forceStop} disabled={stopBusy || appState == null}>
          {stopBusy ? "Stopping…" : "Force stop"}
        </button>
      {/if}
      {#if reportDevice}
        <button class="remeasure report-app" onclick={() => (reportOpen = true)}>
          <Icon name="bug_report" size={14} /> Report this app
        </button>
      {/if}
    </div>
    {#if offerForceStop}
      <!-- Rendered before any message so assistive tech announces the result. -->
      <p class="stop-status small" class:warn={stopMessage && !stopMessage.ok} role="status">{stopMessage?.text ?? ""}</p>
    {/if}
</div>
{#if reportOpen && reportDevice}
  <AppReportDialog
    package={pkg}
    appName={appName ?? null}
    {verdict}
    device={reportDevice}
    appState={reportState()}
    onClose={() => (reportOpen = false)}
  />
{/if}

<style>
  .safety-detail {
    margin: 0 0 0.5rem;
    padding: 0.6rem 0.8rem;
    background: var(--bg-inset);
    border-left: 3px solid var(--border);
    border-radius: 0 4px 4px 0;
  }
  .safety-detail-kind {
    font-size: 0.72rem;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .safety-detail-reason {
    margin: 0.25rem 0 0.35rem;
    line-height: 1.45;
  }
  .safety-detail-desc {
    margin: 0 0 0.3rem;
  }
  .safety-detail-source {
    margin: 0;
  }
  .safety-unavailable,
  .safety-unknown {
    color: var(--fg-muted);
  }
  .safety-protected {
    color: var(--danger);
  }
  .safety-caution {
    color: var(--warn);
  }
  .safety-high_risk {
    color: var(--high-risk);
  }
  .safety-safe {
    color: var(--ok);
  }
  .measures {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.35rem 0.9rem;
    margin: 0.6rem 0 0.4rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--border);
  }
  .measure {
    display: contents;
  }
  dt {
    font-size: 0.72rem;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-muted);
    padding-top: 0.1rem;
  }
  dd {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }
  .measure-value {
    font-family: var(--mono);
    font-size: 0.82rem;
  }
  .measure-value.warn {
    color: var(--warn);
  }
  .measure-scope {
    font-size: 0.75rem;
    color: var(--fg-muted);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .panel-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-top: 0.4rem;
  }
  .measures + .panel-actions {
    margin-top: 0;
  }
  .remeasure {
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .small {
    font-size: 0.82rem;
  }
  .stop-status {
    margin: 0.35rem 0 0;
    color: var(--fg-muted);
  }
  .stop-status:empty {
    margin: 0;
  }
  .stop-status.warn {
    color: var(--warn);
  }
  .bg-controls {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.45rem 0;
    border-top: 1px solid var(--border);
  }
  .bg-controls-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
  }
  .bg-buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
  }
  .bg-note {
    margin: 0;
    color: var(--fg-muted);
  }
  .mono {
    font-family: var(--mono);
  }
</style>
