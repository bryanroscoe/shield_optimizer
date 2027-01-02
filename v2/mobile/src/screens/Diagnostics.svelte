<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onDestroy, untrack } from "svelte";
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
  import type { AppUsage, MemoryEntry, OtherPackage, ResourceSample } from "../lib/types";
  import AppSheetHost from "../components/AppSheetHost.svelte";
  import Toast from "../components/Toast.svelte";
  import DiagnosticReports from "../components/DiagnosticReports.svelte";
  import { type MediaCapabilities } from "../../../shared/media";
  import {
    formatStorageUnit,
    formatTemperature,
    memoryUsage,
    metricNumber,
    storageUsage,
    temperatureContext,
  } from "../lib/healthPresentation";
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
  let usage = $state<Record<string, AppUsage> | null>(null);
  let usageRequest = 0;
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
    void loadUsage();
  }

  /// When each app was last used, so one in use isn't up for review. A failed
  /// re-read keeps the times already shown.
  async function loadUsage() {
    const { serial, generation } = session;
    const request = ++usageRequest;
    const current = () =>
      !destroyed && request === usageRequest && serial === session.serial && generation === session.generation;
    try {
      const map = await api.appUsageMap(serial);
      if (current()) usage = map;
    } catch {
      if (current()) usage ??= {};
    }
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
  let ramTrimError = $state("");
  let cacheTrimBusy = $state(false);
  let reclaimBusy = $state(false);
  let cacheTrimError = $state("");

  $effect(() => {
    void session.serial;
    void session.generation;
    void session.liveness;
    ++usageRequest;
    usage = null;
    ++playbackRequest;
    ++resourceRequest;
    playback = null;
    resources = null;
    playbackError = "";
    resourceError = "";
    playbackBusy = false;
    resourceBusy = false;
    ramTrimBusy = false;
    ramTrimError = "";
    cacheTrimBusy = false;
    cacheTrimError = "";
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
    ramTrimError = "";
    try {
      const res = await api.trimMemory(serial);
      if (!current()) return;
      if (!res.ok) ramTrimError = res.message;
      showToast(res.message, res.ok ? "success" : "error");
      if (res.ok) {
        session.invalidateHealth();
        void session.loadHealth(true);
      }
    } catch (error) {
      if (current()) {
        ramTrimError = String(error);
        showToast(ramTrimError, "error");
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
    cacheTrimError = "";
    try {
      const res = await api.trimCaches(serial);
      if (!current()) return;
      if (!res.ok) cacheTrimError = res.message;
      showToast(res.message, res.ok ? "success" : "error");
      if (res.ok) {
        session.invalidateHealth();
        void session.loadHealth(true);
      }
    } catch (error) {
      if (current()) {
        cacheTrimError = String(error);
        showToast(cacheTrimError, "error");
      }
    } finally {
      if (!destroyed && serial === session.serial && generation === session.generation) cacheTrimBusy = false;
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

  $effect(() => {
    // A reconnect can clear the cache without unmounting Diagnostics. Track
    // only the connection so a failed read waits for Retry.
    void session.generation;
    if (session.isConnected && session.serial) untrack(() => void session.loadHealth());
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

  $effect(() => {
    void session.generation;
    if (session.isConnected && session.serial && topKey) untrack(() => void loadUsage());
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
    ++usageRequest;
    ++playbackRequest;
    ++resourceRequest;
    stopLive();
    clearTimeout(toastTimer);
  });

  async function refresh() {
    void loadUsage();
    await session.loadHealth(true);
  }

  // Both capacity bars represent USED space, with neutral color (not severity).
  const memory = $derived(memoryUsage(health?.ram));
  const storagePercent = $derived(storageUsage(health?.storage));
  const storageUsedText = $derived(formatStorageUnit(health?.storage?.used));
  const storageTotalText = $derived(formatStorageUnit(health?.storage?.total));
  const storageAvailText = $derived(formatStorageUnit(health?.storage?.available));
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
  const displayRes = $derived(health?.display?.resolution ?? "Unavailable");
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
  const aboutSummary = $derived.by(() => {
    if (!deviceProps) return "";
    const parts: string[] = [];
    const model = shown(deviceProps.model);
    if (model !== "—") parts.push(model);
    if (fireOsVersion) {
      parts.push(`Fire OS ${fireOsVersion}`);
    } else {
      const release = shown(deviceProps.android_release);
      if (release !== "—") parts.push(`Android ${release}`);
    }
    return parts.join(" · ");
  });
  const totalRamText = $derived(
    totalRam != null ? `${Math.round(totalRam)} MB` : "—",
  );
  const totalStorageText = $derived(storageTotalText ?? shown(health?.storage?.total));
  const aboutRows = $derived([
    ...(fireOsVersion ? [{ label: "Fire OS", value: fireOsVersion }] : []),
    { label: "Android", value: androidText },
    { label: "Manufacturer", value: shown(deviceProps?.manufacturer || deviceProps?.brand) },
    { label: "Model", value: shown(deviceProps?.model) },
    { label: "Codename", value: shown(deviceProps?.device_codename) },
    { label: "Chipset", value: shown(deviceProps?.board_platform) },
    { label: "Build ID", value: shown(deviceProps?.build_id) },
    { label: "RAM", value: totalRamText },
    { label: "Storage", value: totalStorageText },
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
        type="button"
        class="live-refresh-btn"
        class:on={liveMode}
        onclick={toggleLive}
        aria-pressed={liveMode}
        aria-label="Live updates"
      >
        <span class="live-pill-face">
          <span class="live-dot" class:blink={liveMode && session.healthLoading} aria-hidden="true"></span>
          <span>{liveMode ? "Live on" : "Live off"}</span>
        </span>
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
      <span class="statuspill live"><span class="pdot blink"></span>Reading TV stats…</span>
    </div>
  {:else if session.healthError && !health}
    <p class="error">{session.healthError}</p>
    <button class="primary" onclick={refresh}>Retry</button>
  {:else if health}
    {#if session.healthError}
      <div class="stale-warning" role="alert">
        <span class="msr">cloud_off</span>
        <span>Couldn't refresh. Showing the last readings.</span>
      </div>
    {/if}
    <div class="diagnostics-content">
      <section class="diagnostic-card" aria-label="RAM usage">
        <div class="metric-head">
          <h3 class="card-title">RAM</h3>
          <span class="mono metric-pct">
            {memory ? `${memory.estimated ? "About " : ""}${memory.percent}% used` : "Unavailable"}
          </span>
          <HelpSheet compact title="About RAM use">
            <p>
              Android counts used and available RAM separately, so the numbers can add up to more
              than the total. High RAM use alone doesn't mean the TV is running out. Android can
              reuse memory it keeps for apps.
            </p>
            <p>
              Trim RAM asks background apps to release memory. It skips system apps and the app
              you're using. You may see little or no change.
            </p>
          </HelpSheet>
        </div>
        {#if memory}
          <div
            class="progress-track"
            role="progressbar"
            aria-label="RAM used"
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={memory.percent}
            aria-valuetext={`${memory.estimated ? "About " : ""}${memory.percent}% used`}
          >
            <div class="progress-fill usage-fill" style={`width: ${memory.percent}%`}></div>
          </div>
        {/if}
        <div class="metric-foot">
          <p class="metric-lines mono">
            <span>
              {memory
                ? `${memory.estimated ? "About " : ""}${metricNumber(memory.used)} / ${metricNumber(memory.total)} MB used`
                : "RAM use unavailable"}
            </span>
            <span>
              {memory?.free == null
                ? "Available RAM not reported"
                : `${metricNumber(memory.free)} MB available`}
            </span>
          </p>
          <button
            type="button"
            class="chip-action"
            disabled={ramTrimBusy || !session.isConnected}
            aria-label="Trim RAM on this TV"
            onclick={trimRam}
          >
            <span class="chip-face">
              <span class="msr" aria-hidden="true">sync_alt</span>
              <span>{ramTrimBusy ? "Trimming…" : "Trim RAM"}</span>
            </span>
          </button>
        </div>
        {#if ramTrimError}
          <p class="error-note" role="alert">{ramTrimError}</p>
        {/if}
      </section>

      <section class="diagnostic-card" aria-label="Storage usage">
        <div class="metric-head">
          <h3 class="card-title">Storage</h3>
          <span class="mono metric-pct">{storagePercent == null ? "Unavailable" : `${storagePercent}% used`}</span>
          <HelpSheet compact title="About clearing caches">
            <p>
              Clear caches removes temporary files from apps across the TV. Logins and settings stay
              in place. Anything an app keeps in its cache, which can include downloads, may have to
              be downloaded again.
            </p>
            <p>
              On supported TVs, Android also tells the storage drive which space it can reuse.
            </p>
          </HelpSheet>
        </div>
        {#if storagePercent != null}
          <div
            class="progress-track"
            role="progressbar"
            aria-label="Storage used"
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={storagePercent}
            aria-valuetext={`${storagePercent}% used`}
          >
            <div class="progress-fill usage-fill" style={`width: ${storagePercent}%`}></div>
          </div>
        {/if}
        <div class="metric-foot">
          <p class="metric-lines mono">
            <span>
              {storageUsedText && storageTotalText
                ? `${storageUsedText} / ${storageTotalText} used`
                : "Storage use unavailable"}
            </span>
            <span>
              {storageAvailText ? `${storageAvailText} available` : "Available space not reported"}
            </span>
          </p>
          <button
            type="button"
            class="chip-action"
            disabled={cacheTrimBusy || reclaimBusy || !session.isConnected}
            onclick={trimStorageCaches}
          >
            <span class="chip-face">
              <span class="msr" aria-hidden="true">cleaning_services</span>
              <span>{cacheTrimBusy ? "Clearing…" : "Clear caches"}</span>
            </span>
          </button>
        </div>
        {#if cacheTrimError}
          <p class="error-note" role="alert">{cacheTrimError}</p>
        {/if}
      </section>

      <section class="diagnostic-card" aria-label="Temperature context">
        <div class="metric-head">
          <h3 class="card-title inline-title">
            <span class="msr temp-icon" aria-hidden="true">thermostat</span>Temperature
          </h3>
          {#if thermal.source}<span class="mono metric-pct">{thermal.source}</span>{/if}
          {#if !statusHelpInline && (thermal.value != null || thermal.status != null)}
            <HelpSheet compact title="About temperature readings">
              <p>
                This is the highest reading from the sensors in this report. The TV and the sensor
                can report different levels of throttling. Throttling means the TV slows down to
                reduce heat.
              </p>
              <p>{thermal.statusHelp}</p>
            </HelpSheet>
          {/if}
        </div>
        {#if thermal.value != null}
          <div class="temp-readout">
            <span class="mono temp-value">{formatTemperature(thermal.value, preferences.temperatureUnit)}</span>
            <span class="temp-sensor">{thermal.sensor}</span>
          </div>
        {:else if thermal.status != null}
          <p class="metric-detail">Temperature unavailable</p>
        {/if}
        {#if thermal.cached}
          <p class="temp-note">No live reading. This is the last recorded temperature.</p>
        {/if}
        {#if thermal.value != null || thermal.status != null}
          <div class="thermal-chips">
            <span
              class="thermal-chip"
              class:thermal-warning={thermal.status != null && thermal.status >= 2}
              class:thermal-critical={thermal.status != null && thermal.status >= 4}
            >
              {thermal.status == null ? thermal.statusLabel : `${thermal.statusScope} · ${thermal.statusLabel}`}
            </span>
            {#if thermal.deviceStatus != null && thermal.sensorStatus != null && thermal.deviceStatus !== thermal.sensorStatus}
              <span
                class="thermal-chip"
                class:thermal-warning={thermal.sensorStatus >= 2}
                class:thermal-critical={thermal.sensorStatus >= 4}
              >
                {thermal.cached ? "Cached sensor" : "Sensor"} · {thermal.sensorStatusLabel}
              </span>
            {/if}
          </div>
          {#if statusHelpInline}<p class="temp-note">{thermal.statusHelp}</p>{/if}
          {#if thermal.value != null && thermal.throttle != null}
            <p class="thermal-limits mono">
              <span>Threshold {formatTemperature(thermal.throttle, preferences.temperatureUnit)}</span>
              <span aria-hidden="true">·</span>
              <span class:threshold-exceeded={thermal.value >= thermal.throttle}>{thermal.compactComparison}</span>
              {#if thermal.shutdown != null}
                <span aria-hidden="true">·</span>
                <span>Shutdown {formatTemperature(thermal.shutdown, preferences.temperatureUnit)}</span>
              {/if}
            </p>
            <p class="temp-note">{thermal.thresholdHelp}</p>
          {:else if thermal.value != null}
            <p class="thermal-limits mono">
              <span>No threshold reported for this sensor</span>
              {#if thermal.shutdown != null}
                <span aria-hidden="true">·</span>
                <span>Shutdown {formatTemperature(thermal.shutdown, preferences.temperatureUnit)}</span>
              {/if}
            </p>
          {/if}
        {:else}
          <p class="temp-note">The TV didn't report a temperature or thermal status.</p>
        {/if}
      </section>

      <!-- Display & Audio -->
      <section class="diagnostic-card" aria-label="Display and audio">
        <dl class="av-grid">
          <div class="av-item">
            <dt class="card-sub-label">Display</dt>
            <dd class="grid-card-value">
              {displayRes}{displayHz ? ` · ${displayHz}` : ""}
              {#if hdrText}
                <span class="hdr-tag"><span class="msr" aria-hidden="true">hdr_on</span>{hdrText}</span>
              {/if}
            </dd>
          </div>
          <div class="av-item">
            <dt class="card-sub-label">Audio output</dt>
            <dd class="grid-card-value">{audioOutput}</dd>
          </div>
        </dl>
      </section>

      <!-- About this TV -->
      <details class="diagnostic-card about-disclosure">
        <summary class="about-summary">
          <span class="about-heading">About this TV</span>
          {#if aboutSummary}<span class="about-preview mono">{aboutSummary}</span>{/if}
          <span class="msr about-chevron" aria-hidden="true">expand_more</span>
        </summary>
        <div class="about-body">
          {#if deviceProps}
            <dl class="about-list">
              {#each aboutRows as row (row.label)}
                <dt>{row.label}</dt>
                <dd class="mono">{row.value}</dd>
              {/each}
            </dl>
          {:else}
            <p class="lede empty">
              Couldn't read the TV details. Reconnect to the TV. If it asks to allow debugging,
              select "Always allow from this computer", then "Allow".
            </p>
          {/if}
        </div>
      </details>

      <!-- Top Memory Consumers -->
      <div class="top-memory-section">
        <div class="section-head">
          <span class="section-label nomargin">What's using RAM</span>
          <HelpSheet compact title="About this list">
            <p>
              These processes use the most RAM right now. Tap a confirmed app for details and the
              same recommendation you'll see in Apps and Optimize.
            </p>
            <p>
              Some processes belong to Android or run inside another app. If the TV can't confirm a
              matching app, there's nothing to remove here.
            </p>
          </HelpSheet>
        </div>
        {#if installed.status === "failed"}
          <div class="stale-warning" role="alert">
            <span class="msr">warning</span>
            <span>Couldn't check which apps are installed. App actions are unavailable.</span>
            <button type="button" class="retry-link" onclick={() => ++safetyRetry}>Retry</button>
          </div>
        {:else if safetyFailed}
          <div class="stale-warning" role="alert">
            <span class="msr">warning</span>
            <span>Couldn't check the safety of some entries.</span>
            <button type="button" class="retry-link" onclick={() => ++safetyRetry}>Retry</button>
          </div>
        {/if}
        <div class="consumers-group">
          {#if (health.top_memory?.length ?? 0) === 0}
            <p class="consumers-empty">No RAM readings for individual processes.</p>
          {:else}
            {#each health.top_memory.slice(0, 8) as consumer, index (`${consumer.process}#${consumer.pid ?? index}`)}
              {@const status = memorySafety[consumer.process]}
              {@const suggestion = memorySuggestion(consumer, installed, catalog, status, usage)}
              {@const shownSuggestion = suggestionDisplay(suggestion)}
              {@const appPkg = suggestion.kind === "recommendation" || suggestion.kind === "verdict" ? suggestion.pkg : null}
              {@const catName = catalogNames[consumer.process] ?? ""}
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
                  <span class="consumer-meta">
                    <span class="risk-badge {shownSuggestion.tone}">
                      {shownSuggestion.label}
                    </span>
                    {#if consumer.pid !== null || catName || suggestion.kind === "recommendation"}
                      <span class="consumer-facts">
                        {[
                          consumer.pid !== null ? `PID ${consumer.pid}` : "",
                          catName ? (appPkg ? catName : `Possible match · ${catName}`) : "",
                          suggestion.kind === "recommendation" ? safetyLabel(status) : "",
                        ].filter(Boolean).join(" · ")}
                      </span>
                    {/if}
                  </span>
                </span>
                <span class="mono consumer-mb">{Math.round(consumer.mb)} MB</span>
              </svelte:element>
            {/each}
          {/if}
        </div>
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
      bind:reclaimBusy
    />
  {/if}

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
  /* Sized by its text, which a phone's font setting can enlarge past any rem
     width: when the row is too tight the Live button wraps, not the word. */
  .header-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow-wrap: break-word;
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
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    font-family: var(--sans);
    font-size: 0.75rem;
    cursor: pointer;
    margin-left: auto;
    padding: 0;
  }
  .live-pill-face {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    color: var(--muted);
    font-weight: 600;
    white-space: nowrap;
  }
  .live-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
    flex: none;
  }
  .live-refresh-btn.on .live-pill-face {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    border-color: color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .live-refresh-btn.on .live-dot {
    background: var(--accent);
  }
  .live-refresh-btn:focus-visible {
    outline: none;
  }
  .live-refresh-btn:focus-visible .live-pill-face {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  :global(html.tv-mode) .live-refresh-btn:focus,
  :global(html.tv-mode) .live-refresh-btn:focus-visible {
    outline: none;
    box-shadow: none;
  }
  :global(html.tv-mode) .live-refresh-btn:focus .live-pill-face,
  :global(html.tv-mode) .live-refresh-btn:focus-visible .live-pill-face {
    outline: 3px solid var(--accent);
    outline-offset: 2px;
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
    gap: 10px;
  }
  .stale-warning {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid color-mix(in srgb, var(--amber) 35%, transparent);
    border-radius: 12px;
    background: color-mix(in srgb, var(--amber) 9%, transparent);
    color: var(--amber);
    font-size: 0.75rem;
    line-height: 1.4;
  }
  .stale-warning .msr {
    font-size: 18px;
    flex: none;
  }

  .diagnostic-card {
    padding: 14px 16px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .metric-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    min-height: 24px;
  }
  .card-title {
    margin: 0;
    flex: 1 1 auto;
    min-width: 0;
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-soft);
  }
  .card-title.inline-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .card-title.inline-title .temp-icon {
    font-size: 18px;
    color: var(--teal);
  }
  .metric-pct {
    font-size: 0.75rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .progress-track {
    height: 8px;
    border-radius: 5px;
    background: var(--canvas);
    overflow: hidden;
    display: flex;
  }
  .progress-fill {
    height: 100%;
  }
  .usage-fill {
    background: var(--text-soft);
  }

  .metric-foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
  }
  .metric-lines {
    margin: 0;
    flex: 1 1 9.5rem;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 0.75rem;
    line-height: 1.4;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .metric-lines span + span {
    color: var(--muted);
  }
  .metric-detail {
    margin: 0;
    color: var(--text-soft);
    font-size: 0.75rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .temp-readout {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 10px;
  }
  .temp-value {
    font-size: 2rem;
    font-weight: 600;
    line-height: 1;
  }
  .temp-sensor {
    font-size: 0.75rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .thermal-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .thermal-chip {
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-soft);
    padding: 3px 8px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--text) 7%, transparent);
    overflow-wrap: anywhere;
  }
  .thermal-warning,
  .threshold-exceeded {
    color: var(--amber);
  }
  .thermal-critical {
    color: var(--danger);
  }
  .thermal-limits {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 6px;
    font-size: 0.75rem;
    line-height: 1.4;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .temp-note {
    margin: 0;
    font-size: 0.6875rem;
    color: var(--muted);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .av-grid {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr));
    gap: 8px 16px;
  }
  .av-item {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .card-sub-label {
    font-size: 0.6875rem;
    color: var(--muted);
  }
  .grid-card-value {
    margin: 0;
    font-size: 0.875rem;
    font-weight: 600;
    display: flex;
    flex-direction: column;
    gap: 3px;
    overflow-wrap: anywhere;
  }
  .hdr-tag {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--teal);
  }
  .hdr-tag .msr {
    font-size: 14px;
  }

  .about-disclosure {
    padding: 4px 16px;
    gap: 0;
  }
  .about-summary {
    list-style: none;
    min-height: 44px;
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    padding: 4px 0;
  }
  .about-summary::-webkit-details-marker {
    display: none;
  }
  .about-summary:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 8px;
  }
  .about-heading {
    flex: none;
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--text-soft);
  }
  .about-preview {
    flex: 1 1 auto;
    min-width: 0;
    text-align: right;
    font-size: 0.75rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .about-chevron {
    flex: none;
    font-size: 20px;
    color: var(--muted);
    transition: transform 0.15s ease;
  }
  .about-disclosure[open] .about-chevron {
    transform: rotate(180deg);
  }
  .about-body {
    border-top: 1px solid var(--line);
    padding: 10px 0 10px;
  }
  .about-list {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 16px;
    margin: 0;
    align-items: baseline;
  }
  .about-list dt {
    font-size: 0.75rem;
    color: var(--muted);
  }
  .about-list dd {
    margin: 0;
    font-size: 0.75rem;
    text-align: right;
    overflow-wrap: anywhere;
  }

  .top-memory-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 8px;
  }
  .section-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-inline: 2px;
  }
  .section-label.nomargin {
    margin: 0;
    flex: 1 1 auto;
    min-width: 0;
  }
  .consumers-group {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 16px;
    overflow: hidden;
  }
  .consumers-empty {
    margin: 0;
    padding: 14px 16px;
    font-size: 0.8125rem;
    color: var(--muted);
  }
  .consumer-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 4px 10px;
    padding: 10px 14px;
    min-height: 44px;
    box-sizing: border-box;
    border: 0;
    background: transparent;
  }
  .consumer-row + .consumer-row {
    border-top: 1px solid var(--line);
  }
  .consumer-details {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .consumer-name {
    font-size: 0.8125rem;
    font-weight: 500;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .consumer-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 6px;
    font-size: 0.6875rem;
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
  .consumer-row.tappable:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .consumer-mb {
    font-size: 0.75rem;
    color: var(--text-soft);
    align-self: flex-start;
    padding-top: 1px;
    flex: none;
  }
  .risk-badge {
    max-width: 100%;
    box-sizing: border-box;
    font-size: 0.6875rem;
    font-weight: 600;
    padding: 2px 7px;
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
  .retry-link {
    margin-left: auto;
    min-width: 44px;
    min-height: 44px;
    padding: 0 8px;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    font-weight: 700;
    cursor: pointer;
    flex: none;
  }
  .error-note {
    margin: 0;
    font-size: 0.75rem;
    color: var(--danger);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
</style>
