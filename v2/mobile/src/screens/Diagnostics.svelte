<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import type { Screen } from "../lib/router.svelte";
  import { safetyLabel, type SafetyStatus } from "../lib/safety";
  import { installSource, type PackageState } from "../lib/recommendation";
  import {
    memorySuggestion,
    safetyQuery,
    suggestionDisplay,
    type CatalogState,
    type InstalledState,
  } from "../lib/memorySuggestion";
  import { catalogItem, otherItem, type AppItem } from "../lib/appsList";
  import type {
    DisabledSystemUpdate,
    MemoryEntry,
    OtherPackage,
    ReclaimUpdatesResult,
    ResourceSample,
  } from "../lib/types";
  import { formatBytesMb } from "../../../shared/diagnostics";
  import AppSheetHost from "../components/AppSheetHost.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import Toast from "../components/Toast.svelte";
  import DiagnosticReports from "../components/DiagnosticReports.svelte";
  import { type MediaCapabilities } from "../../../shared/media";
  import { memoryUsage, storageUsage, temperatureContext, metricNumber, formatTemperature } from "../lib/healthPresentation";
  import { preferences } from "../lib/preferences.svelte";
  import { parseFireOsVersion } from "../../../shared/fire-os";

  let { navigate, back }: {
    navigate: (screen: Screen) => void;
    back: () => void;
  } = $props();

  // Verdicts come from the backend — `safety_info` for a row the TV confirms
  // is an installed package, `process_safety_info` (catalog-free) for any
  // other name — keyed by the full process name. No inline classifier.
  let memorySafety = $state<Record<string, SafetyStatus>>({});
  let installed = $state<InstalledState>({ status: "loading" });
  let catalog = $state<CatalogState>({ status: "loading" });
  let installedRows = new Map<string, OtherPackage>();
  let safetyRetry = $state(0);
  let safetyRequest = 0;
  let sheetApp = $state<AppItem | null>(null);

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(message: string, type: "success" | "error" | "info" = "info") {
    toast = message;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 4200);
  }

  /// Open a confirmed package in the app sheet, as desktop's Health opens it
  /// in the App List. Only rows the TV confirmed are tappable.
  function openSheet(pkg: string) {
    const row = installedRows.get(pkg);
    if (!row || installed.status !== "ready") return;
    const entry = catalog.status === "ready" ? catalog.entries.get(pkg) : undefined;
    sheetApp = entry ? catalogItem(entry, installed.packages.get(pkg) ?? null) : otherItem(row);
  }

  function afterSheetChange() {
    ++safetyRetry;
    void session.loadHealth(true);
  }
  // Real catalog names (app_list_for_device). Missing package = no name, and we
  // then show the package itself rather than inventing one from its last dot
  // segment ("…youtube.tv" is not an app called "Tv").
  let catalogNames = $state<Record<string, string>>({});
  let catalogRequest = 0;
  let destroyed = false;
  let playback = $state<MediaCapabilities | null>(null);
  let playbackError = $state("");
  let playbackBusy = $state(false);
  let playbackRequest = 0;
  let resources = $state<ResourceSample | null>(null);
  let resourceError = $state("");
  let resourceBusy = $state(false);
  let resourceRequest = 0;

  let ramTrimBusy = $state(false);
  let ramTrimMessage = $state("");
  let cacheTrimBusy = $state(false);
  let cacheTrimMessage = $state("");
  let disabledUpdates = $state<DisabledSystemUpdate[]>([]);
  let updatesLoaded = $state(false);
  let updatesBusy = $state(false);
  let updatesError = $state("");
  let updatesRequest = 0;
  let reclaimBusy = $state(false);
  let reclaimConfirmOpen = $state(false);
  let reclaimTarget = $state<{ serial: string; generation: number; packages: string[] } | null>(null);
  let reclaimResult = $state<ReclaimUpdatesResult | null>(null);
  let reclaimError = $state("");

  $effect(() => {
    void session.serial;
    void session.generation;
    void session.liveness;
    ++playbackRequest;
    ++resourceRequest;
    ++updatesRequest;
    playback = null;
    resources = null;
    playbackError = "";
    resourceError = "";
    playbackBusy = false;
    resourceBusy = false;
    ramTrimBusy = false;
    ramTrimMessage = "";
    cacheTrimBusy = false;
    cacheTrimMessage = "";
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

  async function readPlayback() {
    if (playbackBusy || resourceBusy || !session.isConnected) return;
    const serial = session.serial;
    const generation = session.generation;
    const request = ++playbackRequest;
    const current = () => !destroyed && request === playbackRequest && serial === session.serial && generation === session.generation && session.isConnected;
    playbackBusy = true;
    playbackError = "";
    playback = null;
    try {
      const report = await api.mediaReport(serial);
      if (current()) playback = report;
    } catch (error) {
      if (current()) playbackError = String(error);
    } finally {
      if (current()) playbackBusy = false;
    }
  }

  async function sampleResources() {
    if (resourceBusy || playbackBusy || !session.isConnected) return;
    const serial = session.serial;
    const generation = session.generation;
    const request = ++resourceRequest;
    const current = () => !destroyed && request === resourceRequest && serial === session.serial && generation === session.generation && session.isConnected;
    resourceBusy = true;
    resourceError = "";
    resources = null;
    try {
      const sample = await api.resourceSample(serial);
      if (current()) resources = sample;
    } catch (error) {
      if (current()) resourceError = String(error);
    } finally {
      if (current()) resourceBusy = false;
    }
  }

  async function trimRam() {
    if (ramTrimBusy || !session.isConnected) return;
    const serial = session.serial;
    const generation = session.generation;
    const current = () => !destroyed && serial === session.serial && generation === session.generation && session.isConnected;
    ramTrimBusy = true;
    ramTrimMessage = "";
    try {
      const res = await api.trimMemory(serial);
      if (!current()) return;
      ramTrimMessage = res.message;
      showToast(res.message, res.ok ? "success" : "error");
      if (res.ok) {
        session.invalidateHealth();
        void session.loadHealth(true);
      }
    } catch (error) {
      if (current()) {
        ramTrimMessage = String(error);
        showToast(ramTrimMessage, "error");
      }
    } finally {
      if (!destroyed && serial === session.serial && generation === session.generation) ramTrimBusy = false;
    }
  }

  async function trimStorageCaches() {
    if (cacheTrimBusy || reclaimBusy || !session.isConnected) return;
    const serial = session.serial;
    const generation = session.generation;
    const current = () => !destroyed && serial === session.serial && generation === session.generation && session.isConnected;
    cacheTrimBusy = true;
    cacheTrimMessage = "";
    try {
      const res = await api.trimCaches(serial);
      if (!current()) return;
      cacheTrimMessage = res.message;
      showToast(res.message, res.ok ? "success" : "error");
      if (res.ok) {
        session.invalidateHealth();
        void session.loadHealth(true);
      }
    } catch (error) {
      if (current()) {
        cacheTrimMessage = String(error);
        showToast(cacheTrimMessage, "error");
      }
    } finally {
      if (!destroyed && serial === session.serial && generation === session.generation) cacheTrimBusy = false;
    }
  }

  async function scanDisabledUpdates(preserveReclaim = false) {
    if (updatesBusy || reclaimBusy || !session.isConnected) return;
    const serial = session.serial;
    const generation = session.generation;
    const request = ++updatesRequest;
    const current = () =>
      !destroyed &&
      request === updatesRequest &&
      serial === session.serial &&
      generation === session.generation &&
      session.isConnected;
    updatesBusy = true;
    updatesError = "";
    if (!preserveReclaim) {
      reclaimResult = null;
      reclaimError = "";
    }
    try {
      const list = await api.listDisabledSystemUpdates(serial);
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
    if (reclaimBusy || updatesBusy || disabledUpdates.length === 0 || !session.isConnected) return;
    reclaimTarget = {
      serial: session.serial,
      generation: session.generation,
      packages: disabledUpdates.map((u) => u.package),
    };
    reclaimConfirmOpen = true;
  }

  async function confirmReclaimUpdates() {
    const target = reclaimTarget;
    reclaimConfirmOpen = false;
    reclaimTarget = null;
    if (!target || reclaimBusy || target.packages.length === 0 || target.serial !== session.serial || target.generation !== session.generation || !session.isConnected) {
      return;
    }
    const current = () =>
      !destroyed &&
      target.serial === session.serial &&
      target.generation === session.generation &&
      session.isConnected;
    reclaimBusy = true;
    reclaimError = "";
    reclaimResult = null;
    try {
      const res = await api.reclaimDisabledSystemUpdates(target.serial, target.packages);
      if (!current()) return;
      reclaimResult = res;
      showToast(res.message, res.ok ? "success" : "error");
      if (res.reclaimed_count > 0 || res.ok) {
        const reclaimedSet = new Set(res.packages.filter((p) => p.ok).map((p) => p.package));
        disabledUpdates = disabledUpdates.filter((u) => !reclaimedSet.has(u.package));
        session.invalidateHealth();
        void session.loadHealth(true);
        await scanDisabledUpdates(true);
      }
    } catch (error) {
      if (current()) {
        reclaimError = String(error);
        showToast(reclaimError, "error");
      }
    } finally {
      if (!destroyed && target.serial === session.serial && target.generation === session.generation) reclaimBusy = false;
    }
  }


  let liveMode = $state(false);
  let liveTimer: ReturnType<typeof setInterval> | undefined;

  const health = $derived(session.health);
  // Full process names, deduplicated: the safety lookup is per name.
  const topPackages = $derived([
    ...new Set((health?.top_memory ?? []).slice(0, 8).map((m) => m.process)),
  ]);
  // Stable dependency for the safety effect: refetch when the *set* of top
  // packages changes, not on every 3-second refresh of the same set. Sorted,
  // because top_memory is ranked by size and a rank swap is not a new set.
  const topKey = $derived([...topPackages].sort().join(","));

  onMount(() => {
    void session.loadHealth();
  });

  // Driven by data, not by awaiting loadHealth(): `loadHealth` resolves
  // immediately when another load is already in flight, so a safety lookup
  // chained after it would run before any top-memory rows exist.
  //
  // A process name is not an app until the TV confirms a package by that name
  // is installed (desktop's Health does the same), so the installed list is
  // read first and each row is then asked about as a package or a process.
  $effect(() => {
    const key = topKey;
    const names = key ? key.split(",") : [];
    const device = session.connectedDevice;
    const liveness = session.liveness;
    const generation = session.generation;
    void safetyRetry;
    const request = ++safetyRequest;
    const serial = device?.serial ?? "";
    memorySafety = {};
    installed = { status: "loading" };
    if (names.length === 0 || !device || liveness !== "live") return;
    const rows = untrack(() => {
      const byName = new Map<string, MemoryEntry>();
      for (const m of session.health?.top_memory ?? []) if (!byName.has(m.process)) byName.set(m.process, m);
      return names.map((n) => byName.get(n)).filter((m): m is MemoryEntry => m !== undefined);
    });
    const current = () =>
      !destroyed &&
      request === safetyRequest &&
      serial === session.serial &&
      generation === session.generation &&
      session.isConnected;
    void (async () => {
      let next: InstalledState;
      try {
        const list = await api.listInstalledPackages(serial);
        const packages = new Map<string, PackageState>();
        for (const p of list) packages.set(p.package, p.enabled ? "enabled" : "disabled");
        const user = list.filter((p) => !p.system).map((p) => p.package);
        next = { status: "ready", packages, userInstalled: user.length > 0 ? new Set(user) : null };
        if (current()) installedRows = new Map(list.map((p) => [p.package, p]));
      } catch {
        // No installed list means nothing is confirmed as an app.
        next = { status: "failed" };
      }
      if (!current()) return;
      installed = next;
      const queries = rows.map((m) => [m.process, safetyQuery(m, next)] as const);
      memorySafety = Object.fromEntries(
        queries.map(([name]) => [name, { status: "checking" } satisfies SafetyStatus]),
      );
      const results = await Promise.allSettled(
        queries.map(([, q]) =>
          q?.kind === "package" ? api.safetyInfo(q.name) : api.processSafetyInfo(q?.name ?? ""),
        ),
      );
      if (!current()) return;
      memorySafety = Object.fromEntries(
        queries.map(([name], i) => {
          const r = results[i];
          return [
            name,
            r.status === "fulfilled"
              ? ({ status: "ready", verdict: r.value } satisfies SafetyStatus)
              : ({ status: "unavailable", reason: String(r.reason) } satisfies SafetyStatus),
          ];
        }),
      );
    })();
  });

  const safetyFailed = $derived(
    Object.values(memorySafety).some((status) => status.status === "unavailable"),
  );

  $effect(() => {
    const device = session.connectedDevice;
    const liveness = session.liveness;
    const generation = session.generation;
    const request = ++catalogRequest;
    catalogNames = {};
    catalog = { status: "loading" };
    if (!device || liveness !== "live") return;
    const serial = device.serial;
    api
      .appListForDevice(device.device_type)
      .then((entries) => {
        if (
          destroyed ||
          request !== catalogRequest ||
          serial !== session.serial ||
          generation !== session.generation ||
          !session.isConnected
        ) return;
        const map: Record<string, string> = {};
        for (const e of entries) map[e.package] = e.name;
        catalogNames = map;
        catalog = { status: "ready", entries: new Map(entries.map((e) => [e.package, e])) };
      })
      .catch(() => {
        if (request !== catalogRequest) return;
        catalogNames = {};
        catalog = { status: "failed" };
      });
  });

  function startLive() {
    stopLive();
    // A lost link skips ticks instead of polling a dead socket; live mode
    // picks up again once the session is back.
    liveTimer = setInterval(() => {
      if (session.isConnected) void session.loadHealth(true);
    }, 3000);
  }

  function stopLive() {
    clearInterval(liveTimer);
    liveTimer = undefined;
  }

  function toggleLive() {
    liveMode = !liveMode;
    if (liveMode) {
      startLive();
      void session.loadHealth(true);
    } else {
      stopLive();
    }
  }

  onDestroy(() => {
    destroyed = true;
    ++safetyRequest;
    ++catalogRequest;
    ++playbackRequest;
    ++resourceRequest;
    ++updatesRequest;
    stopLive();
    clearTimeout(toastTimer);
  });

  async function refresh() {
    await session.loadHealth(true);
  }

  // Both capacity bars represent USED space, with neutral color (not severity).
  const memory = $derived(memoryUsage(health?.ram));
  const storagePercent = $derived(storageUsage(health?.storage));
  const thermal = $derived(temperatureContext(health, preferences.temperatureUnit));
  /// The status sentence stays on the card when it asks the person to act (the
  /// device or the selected sensor reports throttling) or points at the limits
  /// shown under it; otherwise it is routine and sits behind help.
  const statusHelpInline = $derived(
    Math.max(thermal.status ?? -1, thermal.sensorStatus ?? -1) >= 2 ||
      (thermal.status == null && thermal.throttle != null),
  );
  const totalRam = $derived(health?.ram?.total_mb ?? null);

  // --- Display & audio ---
  const displayRes = $derived(health?.display?.resolution ?? "—");
  const displayHz = $derived(
    health?.display?.refresh_hz != null ? `${health.display.refresh_hz} Hz` : "",
  );
  const hdrTypes = $derived(health?.display?.hdr_types ?? []);
  const hdrText = $derived(hdrTypes.length ? hdrTypes.join(" · ") : "");
  const audioOutput = $derived(health?.audio_device ?? "Unavailable");

  // --- About this TV ---
  // Every value here comes from the shared core's one device-profile read.
  // A property the TV didn't answer arrives as an empty string; show an em
  // dash rather than guessing or hiding the row, so the reading is always
  // traceable to something the device actually reported.
  const deviceProps = $derived(session.connectedDevice?.properties ?? null);
  const shown = (value: string | null | undefined): string => {
    const trimmed = value?.trim() ?? "";
    return trimmed === "" || trimmed === "unknown" ? "—" : trimmed;
  };
  const fireOsVersion = $derived(parseFireOsVersion(deviceProps?.build_version_name));
  const androidText = $derived.by(() => {
    const release = shown(deviceProps?.android_release);
    const sdk = shown(deviceProps?.sdk_level);
    if (release === "—") return sdk === "—" ? "—" : `API ${sdk}`;
    return sdk === "—" ? release : `${release} (API ${sdk})`;
  });
  const totalRamText = $derived(
    totalRam != null ? `${Math.round(totalRam)} MB` : "—",
  );
  const totalStorageText = $derived(shown(health?.storage?.total));
  const aboutRows = $derived([
    ...(fireOsVersion ? [{ label: "Fire OS", value: fireOsVersion }] : []),
    { label: "Android version", value: androidText },
    { label: "Manufacturer", value: shown(deviceProps?.manufacturer || deviceProps?.brand) },
    { label: "Model", value: shown(deviceProps?.model) },
    { label: "Codename", value: shown(deviceProps?.device_codename) },
    { label: "Chipset", value: shown(deviceProps?.board_platform) },
    { label: "Build ID", value: shown(deviceProps?.build_id) },
    { label: "Total RAM", value: totalRamText },
    { label: "Total storage", value: totalStorageText },
    // The same id saved-TV matching trusts. Shown so a user can tell two
    // identical TVs apart, and so a missing id is visible rather than silent.
    { label: "Hardware ID", value: shown(deviceProps?.serial_number) },
  ]);

</script>

<div class="screen">
  <div class="topline">
    <div class="header-left">
      <button class="iconbtn" onclick={back} aria-label="Back">
        <span class="msr">arrow_back</span>
      </button>
    </div>
    <h3 class="header-title">Diagnostics</h3>
    {#if session.connectedDevice}
      <button
        class="live-refresh-btn"
        class:on={liveMode}
        onclick={toggleLive}
        aria-pressed={liveMode}
      >
        <span class="msr" class:blink={liveMode && session.healthLoading}>refresh</span>live
      </button>
    {:else}
      <span style="width:44px"></span>
    {/if}
  </div>

  {#if !session.connectedDevice}
    <div class="empty-state">
      <span class="msr empty-icon">tv_gen</span>
      <h4>No TV connected</h4>
      <button class="primary" onclick={() => navigate("devices")}>
        <span class="msr">devices_other</span>Connect a TV
      </button>
    </div>
    <div class="spacer"></div>
  {:else if session.healthLoading && !health}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Gathering metrics…</span>
    </div>
  {:else if session.healthError && !health}
    <p class="error">{session.healthError}</p>
    <button class="primary" onclick={refresh}>Retry</button>
  {:else if health}
    {#if session.healthError}
      <div class="stale-warning" role="alert">
        <span class="msr">cloud_off</span>
        <span>Couldn't refresh. Showing the last readings from this TV.</span>
      </div>
    {/if}
    <div class="diagnostics-content">
      <section class="diagnostic-card" aria-label="RAM usage">
        <div class="card-header">
          <span class="card-title">RAM used</span>
          <span class="mono card-value">{memory ? `${memory.percent}% used` : "Unavailable"}</span>
        </div>
        {#if memory}
          <div class="progress-track" role="progressbar" aria-label="RAM used" aria-valuemin="0" aria-valuemax="100" aria-valuenow={memory.percent} aria-valuetext={`${memory.percent}% used`}>
            <div class="progress-fill usage-fill" style={`width: ${memory.percent}%`}></div>
          </div>
          <p class="metric-detail mono">{metricNumber(memory.used)} / {metricNumber(memory.total)} MB used</p>
          <p class="metric-detail">{memory.free == null ? "Free/available RAM not reported" : `${metricNumber(memory.free)} MB reported free/available`}</p>
        {/if}
        <div class="card-actions">
          <button class="inline-action" disabled={ramTrimBusy || !session.isConnected} onclick={trimRam}>
            <span class="msr" aria-hidden="true">sync_alt</span>
            <span>{ramTrimBusy ? "Trimming RAM…" : "Trim background RAM"}</span>
          </button>
        </div>
        {#if ramTrimMessage}
          <p class="metric-detail mono" role="status">{ramTrimMessage}</p>
        {/if}
        <HelpSheet title="About RAM use">
          <p>Android can reclaim cached memory, so high RAM use alone doesn't mean the TV is low on memory. Trim background RAM asks background third-party apps to trim memory without closing the active app.</p>
        </HelpSheet>
      </section>

      <section class="diagnostic-card" aria-label="Storage usage">
        <div class="card-header">
          <span class="card-title">Storage used</span>
          <span class="mono card-value">{storagePercent == null ? "Percentage unavailable" : `${storagePercent}% used`}</span>
        </div>
        {#if storagePercent != null}
          <div class="progress-track" role="progressbar" aria-label="Storage used" aria-valuemin="0" aria-valuemax="100" aria-valuenow={storagePercent} aria-valuetext={`${storagePercent}% used`}>
            <div class="progress-fill usage-fill" style={`width: ${storagePercent}%`}></div>
          </div>
        {/if}
        <p class="metric-detail mono">{health.storage?.used != null && health.storage?.total != null ? `${health.storage.used} / ${health.storage.total} used` : "Used size not reported"}</p>
        <p class="metric-detail">{health.storage?.available != null ? `${health.storage.available} available on /data` : "Available storage not reported"}</p>
        <div class="card-actions">
          <button class="inline-action" disabled={cacheTrimBusy || reclaimBusy || !session.isConnected} onclick={trimStorageCaches}>
            <span class="msr" aria-hidden="true">cleaning_services</span>
            <span>{cacheTrimBusy ? "Clearing…" : "Clear caches"}</span>
          </button>
          <button class="inline-action" disabled={updatesBusy || reclaimBusy || !session.isConnected} onclick={() => scanDisabledUpdates()}>
            <span class="msr" aria-hidden="true">refresh</span>
            <span>{updatesBusy ? "Scanning…" : updatesLoaded ? "Rescan updates" : "Scan disabled app updates"}</span>
          </button>
          {#if disabledUpdates.length > 0}
            <button class="inline-action danger-action" disabled={reclaimBusy || updatesBusy || !session.isConnected} onclick={askReclaimUpdates}>
              <span class="msr" aria-hidden="true">delete</span>
              <span>{reclaimBusy ? "Reclaiming…" : `Reclaim (${disabledUpdates.length})`}</span>
            </button>
          {/if}
        </div>
        {#if cacheTrimMessage}
          <p class="metric-detail mono" role="status">{cacheTrimMessage}</p>
        {/if}
        {#if updatesError}
          <p class="error-note" role="alert">{updatesError}</p>
        {:else if reclaimError}
          <p class="error-note" role="alert">{reclaimError}</p>
        {/if}
        {#if reclaimResult}
          <p class="metric-detail mono" role="status">{reclaimResult.message}</p>
          {#if reclaimResult.packages.length > 0}
            <ul class="update-list">
              {#each reclaimResult.packages as outcome (outcome.package)}
                <li class:error-note={!outcome.ok}>
                  <span class="mono">{outcome.package}</span> — {outcome.message}
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
        {#if updatesLoaded && disabledUpdates.length === 0 && !updatesError}
          <p class="metric-detail">No disabled preinstalled apps are carrying updates on /data.</p>
        {:else if disabledUpdates.length > 0}
          <ul class="update-list">
            {#each disabledUpdates as item (item.package)}
              <li class="update-item">
                <div>
                  <strong>{item.name ?? item.package}</strong>
                  {#if item.name}<div class="mono muted-line">{item.package}</div>{/if}
                </div>
                <span class="mono update-size">{formatBytesMb(item.app_bytes)}</span>
              </li>
            {/each}
          </ul>
        {/if}
        <HelpSheet title="About storage cleanup">
          <p>Clear caches trims app cache across the TV and runs fstrim when supported. Scanning finds disabled preinstalled apps still carrying downloaded updates under /data/app/; reclaiming (Android 10+ only) downgrades them back to factory versions — permanently deleting saved app data (logins, settings, and downloads) — and immediately re-disables each app for user 0 (Protected apps are excluded).</p>
        </HelpSheet>
      </section>

      <section class="diagnostic-card" aria-label="Temperature context">
        <div class="card-header thermal-header">
          <span class="card-title inline-title"><span class="msr temp-icon">thermostat</span>{thermal.value == null ? "Temperature" : "Highest reported temperature"}</span>
          {#if thermal.source}<span class="mono card-value">{thermal.source}</span>{/if}
        </div>
        {#if thermal.value != null}
          <div class="temp-readout"><span class="mono temp-value">{formatTemperature(thermal.value, preferences.temperatureUnit)}</span></div>
        {:else}
          <p class="metric-detail">Temperature unavailable</p>
        {/if}
        {#if thermal.value != null}<p class="metric-detail">{thermal.sensor}</p>{/if}
        {#if thermal.cached}<p class="temp-note">No live sensor reading available; showing a cached value.</p>{/if}
        {#if thermal.value != null || thermal.status != null}
        <p class="thermal-status" class:thermal-warning={thermal.status != null && thermal.status >= 2} class:thermal-critical={thermal.status != null && thermal.status >= 4}>
          {thermal.status == null ? thermal.statusLabel : `${thermal.statusScope}: ${thermal.statusLabel}`}
        </p>
        {#if thermal.deviceStatus != null && thermal.sensorStatus != null && thermal.deviceStatus !== thermal.sensorStatus}
          <p class="thermal-status" class:thermal-warning={thermal.sensorStatus >= 2} class:thermal-critical={thermal.sensorStatus >= 4}>{thermal.cached ? "Cached sensor" : "Selected sensor"}: {thermal.sensorStatusLabel}</p>
        {/if}
        {#if statusHelpInline}<p class="temp-note">{thermal.statusHelp}</p>{/if}
        {#if thermal.value != null && thermal.throttle != null}
          <p class="metric-detail">Reported sensor threshold: <strong>{formatTemperature(thermal.throttle, preferences.temperatureUnit)}</strong></p>
          <p class="metric-detail" class:threshold-exceeded={thermal.value != null && thermal.value >= thermal.throttle}>{thermal.comparison}</p>
          <p class="temp-note">{thermal.thresholdHelp}</p>
        {:else if thermal.value != null}
          <p class="metric-detail">Matching sensor threshold not reported</p>
        {/if}
        {#if thermal.shutdown != null}<p class="metric-detail">Reported shutdown point: {formatTemperature(thermal.shutdown, preferences.temperatureUnit)}</p>{/if}
        {#if !statusHelpInline}
          <HelpSheet title="About temperature readings"><p>{thermal.statusHelp}</p></HelpSheet>
        {/if}
        {:else}<p class="temp-note">Temperature and thermal status weren't reported.</p>{/if}
      </section>

      <!-- Display & Audio -->
      <div class="grid2">
        <div class="diagnostic-card">
          <span class="card-sub-label">Display</span>
          <span class="grid-card-value">{displayRes}{displayHz ? ` · ${displayHz}` : ""}</span>
          {#if hdrText}
            <span class="hdr-tag"><span class="msr">hdr_on</span>{hdrText}</span>
          {/if}
        </div>
        <div class="diagnostic-card">
          <span class="card-sub-label">Audio</span>
          <span class="grid-card-value">{audioOutput}</span>
        </div>
      </div>

      <!-- About this TV -->
      <div class="diagnostic-card">
        <div class="card-header">
          <span class="card-title">About this TV</span>
        </div>
        {#if deviceProps}
          <dl class="about-list">
            {#each aboutRows as row (row.label)}
              <dt>{row.label}</dt>
              <dd class="mono">{row.value}</dd>
            {/each}
          </dl>
        {:else}
          <p class="lede empty">
            The TV hasn't reported its details. Reconnect, and if the TV shows
            "Allow debugging?", check Always allow from this computer and select Allow.
          </p>
        {/if}
      </div>

      <!-- Top Memory Consumers -->
      <div class="top-memory-section">
        <span class="section-label">Top memory consumers</span>
        <HelpSheet title="About process suggestions">
          <p class="consumers-note">
            An app's suggestion matches the one in Apps and Optimize — tap it for details. Names we
            can't match to an installed app are processes, not apps, so there's nothing to
            remove.
          </p>
        </HelpSheet>
        {#if installed.status === "failed"}
          <div class="stale-warning" role="alert">
            <span class="msr">warning</span>
            <span>Couldn't read the TV's installed apps, so no row is confirmed as an app.</span>
            <button class="retry-link" onclick={() => ++safetyRetry}>Retry</button>
          </div>
        {:else if safetyFailed}
          <div class="stale-warning" role="alert">
            <span class="msr">warning</span>
            <span>Couldn't check some names against the safety list.</span>
            <button class="retry-link" onclick={() => ++safetyRetry}>Retry</button>
          </div>
        {/if}
        {#if (health.top_memory?.length ?? 0) === 0}
          <p class="lede empty">No process memory data available.</p>
        {:else}
          <div class="consumers-list">
            {#each health.top_memory.slice(0, 8) as consumer, index (`${consumer.process}#${consumer.pid ?? index}`)}
              {@const status = memorySafety[consumer.process]}
              {@const suggestion = memorySuggestion(consumer, installed, catalog, status)}
              {@const shownSuggestion = suggestionDisplay(suggestion)}
              {@const appPkg = suggestion.kind === "recommendation" || suggestion.kind === "verdict" ? suggestion.pkg : null}
              <svelte:element
                this={appPkg ? "button" : "div"}
                class="consumer-row"
                class:tappable={appPkg !== null}
                role={appPkg ? undefined : "group"}
                aria-label={appPkg ? `Details for ${consumer.process}` : undefined}
                onclick={appPkg ? () => openSheet(appPkg) : undefined}
              >
                <span class="consumer-details">
                  <span class="mono consumer-name">{consumer.process}</span>
                  {#if consumer.pid !== null}
                    <span class="consumer-pkg">pid {consumer.pid}</span>
                  {/if}
                  {#if catalogNames[consumer.process]}
                    <span class="consumer-pkg">Looks like {catalogNames[consumer.process]}</span>
                  {/if}
                  {#if suggestion.kind === "recommendation"}
                    <span class="consumer-pkg">Safety: {safetyLabel(status)}</span>
                  {/if}
                  <span class="risk-badge {shownSuggestion.tone}">
                    {shownSuggestion.label}
                  </span>
                </span>
                <span class="mono consumer-mb">{Math.round(consumer.mb)} MB</span>
              </svelte:element>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}

  {#if session.connectedDevice}
    <DiagnosticReports
      {playback}
      {resources}
      {playbackBusy}
      {resourceBusy}
      {playbackError}
      {resourceError}
      serial={session.serial}
      generation={session.generation}
      connected={session.isConnected}
      onReadPlayback={readPlayback}
      onSampleResources={sampleResources}
      onDeviceChanged={() => {
        session.invalidateHealth();
        void session.loadHealth(true);
      }}
      onToast={showToast}
    />
  {/if}

  <ConfirmDialog
    open={reclaimConfirmOpen}
    icon="delete"
    danger
    title="Reclaim disabled app updates?"
    warning="Downgrading updated system apps back to factory versions permanently deletes their saved data (logins, settings, and downloads) and cannot be undone by re-enabling them."
    message={`Requires Android 10+. Removes downloaded /data/app/ updates for ${reclaimTarget?.packages.length ?? disabledUpdates.length} disabled preinstalled app(s) and immediately re-disables each one for user 0 so none come back enabled. Protected apps are excluded.`}
    confirmLabel="Reclaim updates"
    onConfirm={confirmReclaimUpdates}
    onCancel={() => {
      reclaimConfirmOpen = false;
      reclaimTarget = null;
    }}
  />

  <AppSheetHost
    app={sheetApp}
    installSource={sheetApp && installed.status === "ready"
      ? installSource(sheetApp.package, installed.userInstalled ?? null)
      : "unknown"}
    {navigate}
    onClose={() => (sheetApp = null)}
    onChanged={afterSheetChange}
    onToast={showToast}
  />
  <Toast message={toast} type={toastType} />
</div>

<style>
  .topline {
    flex-wrap: wrap;
  }
  .header-left {
    flex: none;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .header-title {
    flex: 1 1 8rem;
    min-width: 0;
    overflow-wrap: anywhere;
    margin: 0;
    font-size: 1.375rem;
    line-height: 1.2;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .live-refresh-btn {
    min-width: 44px;
    min-height: 44px;
    flex-shrink: 0;
    background: transparent;
    border: none;
    font-family: var(--mono);
    font-size: .6875rem;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    margin-left: auto;
    padding: 6px;
  }
  .live-refresh-btn.on {
    color: var(--accent);
  }
  .live-refresh-btn .msr {
    font-size: 15px;
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
    padding: 34px 20px;
    border-radius: 20px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-top: 20px;
  }
  .empty-state .empty-icon {
    font-size: 40px;
    color: var(--dim);
  }
  .empty-state h4 {
    margin: 0;
    font-size: 17px;
    font-weight: 700;
  }
  .empty-state .primary {
    max-width: 240px;
    margin-top: 4px;
  }

  .diagnostics-content {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .stale-warning {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 14px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--amber) 35%, transparent);
    border-radius: 12px;
    background: color-mix(in srgb, var(--amber) 9%, transparent);
    color: var(--amber);
    font-size: 12px;
    line-height: 1.4;
  }
  .stale-warning .msr {
    font-size: 18px;
  }

  .diagnostic-card {
    padding: 16px;
    border-radius: 18px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .card-header {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .card-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-soft);
  }
  .card-title.inline-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }
  .card-title.inline-title .temp-icon {
    font-size: 18px;
    color: var(--teal);
  }
  .card-value {
    font-size: 12px;
    color: var(--muted);
  }

  .progress-track {
    height: 9px;
    border-radius: 5px;
    background: var(--canvas);
    overflow: hidden;
    display: flex;
  }
  .progress-fill {
    height: 100%;
  }
  .thermal-header { flex-direction: column; align-items: flex-start; gap: 4px; }
  .usage-fill { background: var(--text-soft); }
  .metric-detail { margin: 8px 0 0; color: var(--text-soft); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .thermal-status { margin: 12px 0 0; font-size: 13px; color: var(--text-soft); font-weight: 600; }
  .thermal-warning, .threshold-exceeded { color: var(--amber); }
  .thermal-critical { color: var(--danger); }

  .temp-readout {
    display: flex;
    align-items: flex-end;
    gap: 14px;
  }
  .temp-value {
    font-size: 32px;
    font-weight: 600;
    line-height: 0.9;
  }
  .temp-note {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }

  .grid2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }
  .card-sub-label {
    font-size: 11px;
    color: var(--muted);
  }
  .grid-card-value {
    font-size: 14px;
    font-weight: 600;
  }
  .about-list {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 16px;
    margin: 0;
    align-items: baseline;
  }
  .about-list dt {
    font-size: 12px;
    color: var(--muted);
  }
  .about-list dd {
    margin: 0;
    font-size: 12px;
    text-align: right;
    overflow-wrap: anywhere;
  }

  .hdr-tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--teal);
  }
  .hdr-tag .msr {
    font-size: 14px;
  }

  .top-memory-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 2px;
  }
  .consumers-list {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  .consumer-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .consumer-details {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .consumer-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .consumer-pkg {
    font-size: 10px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .consumer-row.tappable {
    width: 100%;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .risk-badge {
    align-self: flex-start;
    margin-top: 4px;
    max-width: 100%;
    box-sizing: border-box;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 8px;
    border-radius: 6px;
    overflow-wrap: anywhere;
  }
  .risk-badge.act {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .risk-badge.warn {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 12%, transparent);
  }
  .risk-badge.safe {
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
  }
  .risk-badge.caution {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 14%, transparent);
  }
  .risk-badge.high-risk {
    color: var(--high-risk);
    background: color-mix(in srgb, var(--high-risk) 14%, transparent);
  }
  .risk-badge.blocked {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .risk-badge.unknown,
  .risk-badge.muted {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 7%, transparent);
  }
  .consumer-mb {
    font-size: 12px;
    color: var(--text-soft);
    flex: none;
  }
  .consumers-note {
    margin: 2px 0 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }
  .retry-link {
    margin-left: auto;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    font-weight: 700;
    cursor: pointer;
  }
  .card-actions {
    margin-top: 12px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .inline-action {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 44px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--accent);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    text-align: left;
  }
  .inline-action .msr {
    font-size: 17px;
  }
  .inline-action.danger-action {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }
  .inline-action:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .error-note {
    margin: 8px 0 0;
    font-size: 12px;
    color: var(--danger);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .update-list {
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 12px;
    line-height: 1.45;
  }
  .update-item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--surface-2);
    overflow-wrap: anywhere;
  }
  .muted-line {
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .update-size {
    flex: none;
    color: var(--text-soft);
  }
</style>
