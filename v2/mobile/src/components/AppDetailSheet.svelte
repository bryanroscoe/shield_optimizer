<script lang="ts">
  import { modal } from "../lib/modal";
  // Bottom-sheet detail for one package (design §8.1). Safety tier + reason come
  // ONLY from the core `safety_info` command via src/lib/safety.ts — never an
  // inline classifier. Memory / usage / storage are passed in from the parent's
  // lazily-loaded maps, each with when it was read. Destructive actions are
  // emitted as callbacks so the parent owns the optimistic-update + Pro-gating
  // logic. Desktop's AppDetailPanel is the reference for the figures.
  import { onDestroy } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { canUseFreeDisable, reasonOf, tierOf, type SafetyStatus } from "../lib/safety";
  import { safetySourceLabel } from "../../../shared/safety";
  import { isStaleUsage } from "../../../shared/usage";
  import { canOfferUninstall, recommendation, uninstallOutcome } from "../lib/recommendation";
  import { router } from "../lib/router.svelte";
  import { formatBytes, hasStorage, measuredAt, type AppMeasurements, type ApkReportMeasurement, type MeasureStatus } from "../lib/app-details";
  import type { AppItem } from "../lib/appsList";
  import type {
    AppStorage,
    AppUsage,
    BackgroundRestrictionLevel,
    BackgroundRestrictionMode,
    BackgroundRestrictionResult,
    BackgroundRestrictionState,
    InstallSource,
    RecentBackgroundApp,
    Safety,
  } from "../lib/types";
  import Unfurl from "./Unfurl.svelte";

  let {
    app,
    memoryMb,
    usage,
    storage,
    measures,
    measurementId = 0,
    onRemeasure,
    busy,
    uninstalled = false,
    installSource = "unknown",
    canReport = false,
    onFireOs = false,
    onClose,
    onToggle,
    onForceStop,
    onUninstall,
    onPlayStore,
    onOpenAppInfo,
    onReinstall,
    onReport,
    onVerdict,
    onResearch,
    startsAtBoot = null,
    recentBackground = null,
    onRestrict,
    onBackgroundState,
  }: {
    app: AppItem | null;
    memoryMb: number | null;
    usage: AppUsage | null;
    storage: AppStorage | null;
    measures: AppMeasurements;
    measurementId?: number;
    onRemeasure?: () => void;
    busy: boolean;
    /// True once the package has been removed for the TV's current user, so
    /// the only meaningful actions left are Reinstall / Play Store.
    uninstalled?: boolean;
    /// Whether this TV's user installed it; picks a review row's suggestion.
    installSource?: InstallSource;
    canReport?: boolean;
    /// Confirmed Fire OS TV (no Google Play Store): hide Play Store links,
    /// downgrade Play-only uninstalls to Disable, and offer native App Info.
    onFireOs?: boolean;
    onClose: () => void;
    onToggle: (app: AppItem) => void;
    onForceStop: (app: AppItem) => void;
    onUninstall: (app: AppItem) => void;
    onPlayStore: (app: AppItem) => void;
    onOpenAppInfo?: (app: AppItem) => void;
    onReinstall?: (app: AppItem) => void;
    onReport?: (app: AppItem, apk?: ApkReportMeasurement) => void;
    onResearch?: (packageId: string) => void;
    /// The verdict this sheet resolved, so a report opened from here carries
    /// the same one the user is looking at.
    onVerdict?: (pkg: string, verdict: Safety | null) => void;
    startsAtBoot?: boolean | null;
    recentBackground?: RecentBackgroundApp | null;
    onRestrict?: (app: AppItem, mode: BackgroundRestrictionMode) => Promise<BackgroundRestrictionResult | null>;
    onBackgroundState?: (pkg: string, state: BackgroundRestrictionState | null) => void;
  } = $props();

  let safety = $state<Safety | null>(null);
  let safetyLoading = $state(false);
  let safetyError = $state(false);
  let safetyRequest = 0;
  let safetyRetry = $state(0);
  let tierOpen = $state(false);
  let sourcesOpen = $state(false);
  let bgHelpOpen = $state(false);
  let bgState = $state<BackgroundRestrictionState | null>(null);
  let bgLoading = $state(false);
  let bgError = $state(false);
  let bgBusy = $state(false);
  let bgStatus = $state<{ ok: boolean; text: string } | null>(null);
  let bgRequest = 0;
  let lastBgSessionKey = "";

  function isValidBgState(raw: unknown): raw is BackgroundRestrictionState {
    if (!raw || typeof raw !== "object") return false;
    const candidate = raw as Record<string, unknown>;
    return typeof candidate.level === "string" && Array.isArray(candidate.ops);
  }

  $effect(() => {
    const pkg = app?.package ?? "";
    const device = session.connectedDevice;
    const liveness = session.liveness;
    const generation = session.generation;
    const present = !!app && !uninstalled && app.state !== "missing";
    const batch = measurementId;
    void batch;
    const sessionKey = `${pkg}|${device?.serial ?? ""}|${generation}`;
    if (sessionKey !== lastBgSessionKey) {
      lastBgSessionKey = sessionKey;
      bgStatus = null;
      bgHelpOpen = false;
      bgBusy = false;
    }
    const request = ++bgRequest;
    bgState = null;
    bgError = false;
    bgLoading = present && device !== null && liveness === "live";
    if (!present || !pkg || !device || liveness !== "live") return;
    const serial = device.serial;
    const current = () =>
      request === bgRequest &&
      app?.package === pkg &&
      session.serial === serial &&
      session.generation === generation &&
      session.isConnected;
    api
      .appBackgroundState(serial, pkg)
      .then((result) => {
        if (!current()) return;
        if (isValidBgState(result)) {
          bgState = result;
          onBackgroundState?.(pkg, result);
        } else {
          bgError = true;
        }
      })
      .catch(() => {
        if (!current()) return;
        bgError = true;
      })
      .finally(() => {
        if (current()) bgLoading = false;
      });
  });

  // Reload safety whenever the selected package changes.
  $effect(() => {
    const pkg = app?.package ?? "";
    const device = session.connectedDevice;
    const liveness = session.liveness;
    const generation = session.generation;
    void safetyRetry;
    const request = ++safetyRequest;
    safety = null;
    safetyError = false;
    tierOpen = false;
    sourcesOpen = false;
    safetyLoading = pkg !== "" && device !== null && liveness === "live";
    if (!pkg) return;
    if (!device || liveness !== "live") {
      safetyError = true;
      return;
    }
    const serial = device.serial;
    const current = () =>
      request === safetyRequest &&
      app?.package === pkg &&
      session.serial === serial &&
      session.generation === generation &&
      session.isConnected;
    api
      .safetyInfo(pkg)
      .then((result) => {
        if (!current()) return;
        safety = result;
        onVerdict?.(pkg, result);
      })
      .catch(() => {
        if (!current()) return;
        safetyError = true;
        onVerdict?.(pkg, null);
      })
      .finally(() => {
        if (current()) safetyLoading = false;
      });
  });

  type ApkRead =
    | { status: "idle" }
    | { status: "loading" }
    | { status: "ready"; at: number; value: AppStorage; package: string; serial: string; generation: number; measurementId: number }
    | { status: "unavailable"; at: number; reason: string };

  /// The fallback for a package diskstats has no row for: its APK files only.
  let apk = $state<ApkRead>({ status: "idle" });
  let apkToken = 0;
  const storageSettled = $derived(
    measures.storage.status === "ready" || measures.storage.status === "unavailable",
  );
  const needsApkFallback = $derived(
    !!app && !uninstalled && app.state !== "missing" && storageSettled && !hasStorage(storage ?? undefined),
  );

  $effect(() => {
    const pkg = app?.package ?? "";
    const device = session.connectedDevice;
    const generation = session.generation;
    const batch = measurementId;
    // Keyed on the batch read it falls back from: a re-measure starts a fresh
    // fallback, and a reply to an older one is dropped.
    void measures.storage;
    const token = ++apkToken;
    if (!needsApkFallback || !pkg || !device || !session.isConnected) {
      apk = { status: "idle" };
      return;
    }
    const serial = device.serial;
    const current = () =>
      token === apkToken && app?.package === pkg && session.isConnected && session.serial === serial && session.generation === generation && measurementId === batch;
    apk = { status: "loading" };
    api.appApkSize(serial, pkg).then(
      (value) => {
        if (!current()) return;
        apk = hasStorage(value)
          ? { status: "ready", at: Date.now(), value, package: pkg, serial, generation, measurementId: batch }
          : { status: "unavailable", at: Date.now(), reason: "no APK size reported" };
      },
      (e) => {
        if (current()) apk = { status: "unavailable", at: Date.now(), reason: String(e) };
      },
    );
  });

  function reportApp() {
    if (!app) return;
    const value = apk;
    const bytes = value.status === "ready" ? value.value.app_bytes : null;
    const fallback = value.status === "ready" && needsApkFallback && session.isConnected
      && value.package === app.package && value.serial === session.serial
      && value.generation === session.generation && value.measurementId === measurementId
      && bytes != null && Number.isFinite(bytes) && bytes >= 0
      ? { package: value.package, serial: value.serial, generation: value.generation,
          measurementId: value.measurementId, appBytes: bytes, at: value.at }
      : undefined;
    onReport?.(app, fallback);
  }

  // "Back up APK" copies this app's APK files into ATV Optimizer's private
  // storage on this phone, the same place the Backups screen lists. Nothing
  // leaves the phone, so the result says where it went and nothing more.
  type BackupRead =
    | { status: "idle" }
    | { status: "saving"; package: string }
    | { status: "saved"; package: string; parts: number }
    | { status: "failed"; package: string; message: string };
  let backup = $state<BackupRead>({ status: "idle" });
  let backupToken = 0;

  // Keyed on primitives: the Apps screen rebuilds its `app` object on every
  // refresh, which must not drop a backup that is still running.
  const backupKey = $derived(`${app?.package ?? ""}|${session.serial}|${session.generation}`);
  $effect(() => {
    // A different app, or a different connection, drops the last result.
    void backupKey;
    ++backupToken;
    backup = { status: "idle" };
  });

  function backupApk() {
    const pkg = app?.package;
    const serial = session.serial;
    const generation = session.generation;
    if (!pkg || !serial || !session.isConnected || backup.status === "saving") return;
    const token = ++backupToken;
    const current = () =>
      token === backupToken && app?.package === pkg && session.serial === serial && session.generation === generation;
    backup = { status: "saving", package: pkg };
    api.backupApk(serial, pkg).then(
      (entry) => {
        if (current()) backup = { status: "saved", package: pkg, parts: entry.apk_count };
      },
      (e) => {
        if (current()) backup = { status: "failed", package: pkg, message: String(e) };
      },
    );
  }

  function openBackups() {
    onClose();
    router.navigate("backups");
  }

  onDestroy(() => {
    ++safetyRequest;
    ++bgRequest;
    ++apkToken;
    ++backupToken;
  });

  const tier = $derived(tierOf(safety));
  const reason = $derived(reasonOf(safety));
  const blocked = $derived(safety?.kind === "never_disable");
  // Fail closed: no verdict yet means no destructive action.
  const safetyUnavailable = $derived(safetyLoading || safetyError || safety === null);
  const stateKnown = $derived(app?.state === "enabled" || app?.state === "disabled");
  const isEnabled = $derived(app?.state === "enabled");
  const disableBlocked = $derived(isEnabled && !uninstalled && (safetyUnavailable || blocked));
  const freeDisableEligible = $derived(
    isEnabled && !uninstalled && !disableBlocked && session.hasFreeDisable && canUseFreeDisable(safety),
  );
  const uninstallBlocked = $derived(safetyUnavailable || blocked || !stateKnown);
  const missing = $derived(app?.state === "missing");
  const recCtx = $derived({ fireOs: onFireOs });
  const offerUninstall = $derived(!!app && (!app.entry || canOfferUninstall(app.entry, recCtx)));
  const offerPlayStore = $derived(!!app && !onFireOs && (!app.entry || app.entry.play_store));
  const outcome = $derived(app ? uninstallOutcome(app.package, app.entry, recCtx) : null);

  const safetyStatus = $derived<SafetyStatus>(
    safety
      ? { status: "ready", verdict: safety }
      : safetyLoading
        ? { status: "checking" }
        : { status: "unavailable", reason: "lookup failed" },
  );
  const rec = $derived(
    app?.entry && !uninstalled
      ? recommendation(app.entry, app.state, safetyStatus, installSource, { inUse: !isStaleUsage(usage ?? undefined) })
      : null,
  );
  const showDescription = $derived(
    !!app?.description && !(reason && reason.includes(app.description.trim())),
  );
  const sources = $derived(app?.entry?.sources ?? []);

  const measuring = $derived(
    measures.memory.status === "loading" ||
      measures.usage.status === "loading" ||
      measures.storage.status === "loading",
  );

  function pending(m: MeasureStatus): string | null {
    if (m.status === "idle") return "Not read yet";
    if (m.status === "loading") return "Reading…";
    return null;
  }

  function sized(bytes: number | null): string {
    return formatBytes(bytes) ?? "unavailable";
  }

  type Figure = { value: string; scope: string; warn?: boolean };

  const memoryFigure = $derived.by((): Figure => {
    const m = measures.memory;
    const p = pending(m);
    if (p) return { value: p, scope: "RAM in use" };
    if (m.status === "unavailable") {
      return { value: "Unavailable", scope: `Couldn't read RAM use at ${measuredAt(m.at)}`, warn: true };
    }
    if (m.status !== "ready") return { value: "", scope: "" };
    if (memoryMb != null && memoryMb > 0) {
      return {
        value: `${memoryMb.toFixed(memoryMb >= 100 ? 0 : 1)} MB`,
        scope: `In use at ${measuredAt(m.at)}. Stopping the app may free less.`,
      };
    }
    return { value: "Not running", scope: `Checked at ${measuredAt(m.at)}` };
  });

  const storageFigure = $derived.by((): Figure => {
    const m = measures.storage;
    if (m.status === "idle" || m.status === "loading") {
      return { value: pending(m) ?? "", scope: "Storage used" };
    }
    if (m.status === "ready" && hasStorage(storage ?? undefined) && storage) {
      const cache = formatBytes(storage.cache_bytes);
      return {
        value: `App ${sized(storage.app_bytes)} · Data ${sized(storage.data_bytes)}${cache ? ` (incl. ${cache} cache)` : ""}`,
        scope: `Storage, not RAM · read at ${measuredAt(m.at)} · Android updates these sizes on its own schedule, so they can be older than that`,
      };
    }
    const why =
      m.status === "unavailable"
        ? `Couldn't read storage size at ${measuredAt(m.at)}`
        : `Storage size not reported at ${measuredAt(m.at)}`;
    if (apk.status === "loading") return { value: "Reading APK size…", scope: why };
    if (apk.status === "ready") {
      return {
        value: `APK ${sized(apk.value.app_bytes)} · data and cache unavailable`,
        scope: `${why}. APK files only, measured at ${measuredAt(apk.at)}`,
      };
    }
    if (apk.status === "unavailable") {
      return { value: "Unavailable", scope: `${why}. The APK size couldn't be read either.`, warn: true };
    }
    return { value: "Unavailable", scope: why, warn: true };
  });

  const usageFigure = $derived.by((): Figure => {
    const m = measures.usage;
    const p = pending(m);
    if (p) return { value: p, scope: "Last used" };
    if (m.status === "unavailable") {
      return { value: "Unavailable", scope: `Couldn't read usage history at ${measuredAt(m.at)}`, warn: true };
    }
    if (m.status !== "ready") return { value: "", scope: "" };
    const history = "Android keeps about a year of history and clears it on a factory reset";
    if (!usage || !usage.last_used) {
      return { value: "No recorded use", scope: `As of ${measuredAt(m.at)} · ${history}, so this is not proof it was never opened` };
    }
    const launches = usage.launch_count === 1 ? "1 launch" : `${usage.launch_count} launches`;
    return { value: `${usage.last_used} · ${launches}`, scope: `Measured at ${measuredAt(m.at)} · ${history}` };
  });

  function fmtLabel(a: AppItem): string {
    return a.name || a.package;
  }

  function iconFor(a: AppItem): string {
    if (a.system) return "system_update";
    const n = (a.name ?? "").toLowerCase();
    return n.includes("video") || n.includes("tv") ? "smart_display" : "apps";
  }

  function stateLabel(a: AppItem): { text: string; off: boolean } {
    if (uninstalled) return { text: "Uninstalled", off: true };
    if (a.state === "enabled") return { text: "Enabled", off: false };
    if (a.state === "disabled") return { text: "Disabled", off: true };
    if (a.state === "missing") return { text: "Not installed", off: true };
    return { text: "State unavailable", off: true };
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

  const bgProtected = $derived(blocked || app?.package === "android" || app?.package === "system");
  const bgUnsupported = $derived(bgState !== null && !bgState.supported);
  const bgReady = $derived(!bgLoading && !bgError && bgState !== null && !bgUnsupported);
  const bgRestrictDisabled = $derived(
    busy || bgBusy || !stateKnown || safetyUnavailable || bgProtected || !bgReady || !onRestrict,
  );
  const bgResetDisabled = $derived(busy || bgBusy || !stateKnown || !bgReady || !onRestrict);
  const bgCueText = $derived.by(() => {
    const parts: string[] = [];
    if (startsAtBoot === true) parts.push("Starts at boot");
    if (recentBackground) parts.push(`Ran recently (${recentBackground.summary})`);
    return parts.join(" · ");
  });

  async function requestBgMode(mode: BackgroundRestrictionMode) {
    if (!app || !onRestrict || bgBusy || busy || !stateKnown) return;
    if (mode !== "reset" && (bgRestrictDisabled || bgProtected)) return;
    const targetApp = app;
    const serial = session.serial;
    const generation = session.generation;
    const request = ++bgRequest;
    bgBusy = true;
    bgStatus = null;
    try {
      const r = await onRestrict(targetApp, mode);
      if (app?.package !== targetApp.package || session.serial !== serial || session.generation !== generation) return;
      if (!r) return;
      if (isValidBgState(r.state)) {
        bgState = r.state;
        bgError = false;
        onBackgroundState?.(targetApp.package, r.state);
      }
      bgStatus = {
        ok: r.ok,
        text: r.message || (r.ok ? "Updated background behavior." : "Couldn't update background behavior."),
      };
    } finally {
      if (request === bgRequest || app?.package === targetApp.package) bgBusy = false;
    }
  }

  function requestToggle(a: AppItem) {
    if (!stateKnown) return;
    if (isEnabled && (safetyUnavailable || blocked)) return;
    onToggle(a);
  }

  function requestUninstall(a: AppItem) {
    if (uninstallBlocked || !offerUninstall) return;
    onUninstall(a);
  }
</script>

{#if app}
  {@const st = stateLabel(app)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="sheet-overlay" use:modal={{ onClose: onClose }} onclick={onClose}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="sheet" role="dialog" aria-modal="true" aria-label={`App details for ${fmtLabel(app)}`} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <div class="sheet-head">
        <div class="avatar"><span class="msr">{iconFor(app)}</span></div>
        <div class="head-body">
          <span class="app-name">{fmtLabel(app)}</span>
          <span class="mono app-pkg">{app.package}</span>
        </div>
        <button class="close" onclick={onClose} aria-label="Close"><span class="msr">close</span></button>
      </div>

      <div class="tags">
        <span class="state-tag" class:off={st.off}>{st.text}</span>
        {#if safetyLoading}
          <span class="tier-tag loading">Checking safety…</span>
        {:else if safetyError}
          <span class="tier-tag unavailable">Safety unavailable</span>
        {:else if tier}
          <span class="tier-tag {tier.cls}">{tier.label}</span>
        {/if}
        {#if app.entry}
          <span class="meta-tag recognised">In catalog</span>
        {/if}
      </div>

      {#if showDescription}
        <p class="description">{app.description}</p>
      {/if}

      {#if tier}
        <div class="reason-block">
          <span class="reason-label">If you remove it</span>
          <span class="reason-text">{reason}</span>
          {#if rec}
            <span class="rec-line" data-rec={rec.label}>
              Suggestion: <strong>{rec.label}</strong>
            </span>
          {/if}
          <button class="tier-toggle" onclick={() => (tierOpen = !tierOpen)} aria-expanded={tierOpen}>
            What does "{tier.label}" mean?
            <span class="msr" class:open={tierOpen}>expand_more</span>
          </button>
          {#if tierOpen}
            <span class="tier-explainer">{tier.description}</span>
          {/if}
        </div>
      {/if}

      <div class="reversible">
        <span class="msr">restore</span>
        <span>
          Disable is reversible with Enable.{#if freeDisableEligible}{" "}Includes 1 free disable on a Safe to remove app.{/if}{#if offerUninstall && outcome && !uninstalled && !missing}{" "}After
            Uninstall: {outcome.short}.{/if}
        </span>
      </div>

      {#if uninstalled || missing}
        <div class="sheet-actions">
          <button class="act-btn wide" disabled={busy || !onReinstall} onclick={() => onReinstall?.(app)}>
            <span class="msr">download</span>Reinstall
          </button>
          {#if offerPlayStore}
            <button class="act-btn wide" disabled={busy} onclick={() => onPlayStore(app)}>
              <span class="msr">shop</span>Play Store
            </button>
          {/if}
        </div>
      {:else}
        <div class="sheet-actions">
          <button class="act-btn" disabled={busy || !stateKnown} onclick={() => onForceStop(app)}>
            <span class="msr">stop_circle</span>Force stop
          </button>
          {#if offerPlayStore}
            <button class="act-btn" disabled={busy} onclick={() => onPlayStore(app)}>
              <span class="msr">shop</span>Play Store
            </button>
          {:else if onFireOs && onOpenAppInfo}
            <button class="act-btn" disabled={busy} onclick={() => onOpenAppInfo(app)}>
              <span class="msr">info</span>App info
            </button>
          {/if}
        </div>
        <div class="sheet-actions">
          <button
            class="act-btn wide"
            class:danger={isEnabled && !disableBlocked}
            disabled={busy || !stateKnown || disableBlocked}
            onclick={() => requestToggle(app)}
          >
            {#if app.state === "disabled"}Enable{:else}Disable{#if !session.isPro}{#if freeDisableEligible}<span class="free-badge">1 FREE</span>{:else}<span class="pro-badge">PRO</span>{/if}{/if}{/if}
          </button>
          {#if offerUninstall}
            <button class="act-btn wide danger" disabled={busy || uninstallBlocked} onclick={() => requestUninstall(app)}>
              Uninstall{#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
            </button>
          {/if}
        </div>
      {/if}

      {#if !stateKnown && !missing && !uninstalled}
        <p class="blocked-note">This app's state couldn't be read. Refresh the list before changing it.</p>
      {:else if blocked}
        <p class="blocked-note">This app is protected and can't be disabled or uninstalled from here.</p>
      {:else if safetyError}
        <p class="blocked-note">
          Couldn't check safety, so Disable and Uninstall aren't available.
          <button class="retry-safety" onclick={() => ++safetyRetry}>Retry safety check</button>
        </p>
      {:else if app.entry && !offerUninstall && !missing && !uninstalled}
        <p class="fine-note">
          {onFireOs
            ? "Can't be uninstalled here: Fire TV has no Play Store. Use Disable instead."
            : "Can't be uninstalled here: the Play Store can't reinstall it. Use Disable instead."}
        </p>
      {/if}
      {#if onResearch}
        <button class="tier-toggle" disabled={busy} onclick={() => app && onResearch?.(app.package)}>Research sources</button>
      {/if}
      {#if safety || app.entry?.reviewed_at || sources.length > 0}
        <div class="provenance">
          {#if safety}
            <span>{safetySourceLabel(safety.source)}</span>
          {/if}
          {#if app.entry?.reviewed_at}
            <span>Reviewed {app.entry.reviewed_at}</span>
          {/if}
          {#if sources.length > 0}
            <button class="tier-toggle" onclick={() => (sourcesOpen = !sourcesOpen)} aria-expanded={sourcesOpen}>
              {sources.length === 1 ? "1 source" : `${sources.length} sources`}
              <span class="msr" class:open={sourcesOpen}>expand_more</span>
            </button>
          {/if}
        </div>
        {#if sourcesOpen}
          <ul class="sources">
            {#each sources as source, i (i)}
              <li class="mono">{source}</li>
            {/each}
          </ul>
        {/if}
      {/if}

      {#if !uninstalled && !missing}
        <dl class="measures" aria-label="Measurements">
          {#each [
            { key: "ram", label: "RAM", f: memoryFigure },
            { key: "storage", label: "Storage", f: storageFigure },
            { key: "usage", label: "Last used", f: usageFigure },
          ] as row (row.key)}
            <div class="measure" data-measure={row.key}>
              <dt>{row.label}</dt>
              <dd>
                <span class="mono measure-value" class:warn={row.f.warn}>{row.f.value}</span>
                {#if row.f.scope}<span class="measure-scope">{row.f.scope}</span>{/if}
              </dd>
            </div>
          {/each}
        </dl>

        {#if onRestrict}
          <section class="bg-box" aria-label="Background restriction">
            <div class="bg-head">
              <span class="reason-label">Background</span>
              <span class="mono bg-state" class:warn={bgUnsupported || bgError}>
                {#if bgLoading}
                  Reading…
                {:else if bgError}
                  Unavailable
                {:else if bgState}
                  {bgLevelLabel(bgState.level)}
                {/if}
              </span>
            </div>
            {#if bgCueText}
              <p class="bg-cues">{bgCueText}</p>
            {/if}
            {#if bgState?.note}
              <p class="fine-note">{bgState.note}</p>
            {/if}
            <div class="sheet-actions">
              <button
                class="act-btn"
                disabled={bgRestrictDisabled || bgState?.level === "keep_asleep"}
                onclick={() => void requestBgMode("keep_asleep")}
              >
                Keep asleep{#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
              </button>
              <button
                class="act-btn"
                disabled={bgRestrictDisabled || bgState?.level === "strict"}
                onclick={() => void requestBgMode("strict")}
              >
                Strict block{#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
              </button>
              <button
                class="act-btn"
                disabled={bgResetDisabled || bgState?.level === "default"}
                onclick={() => void requestBgMode("reset")}
              >
                Wake up{#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
              </button>
            </div>
            {#if bgProtected}
              <p class="blocked-note">Protected app. Keep asleep and Strict block are disabled. Wake up can still reset defaults.</p>
            {/if}
            {#if bgStatus}
              <p class="fine-note" class:bg-err={!bgStatus.ok} role="status">{bgStatus.text}</p>
            {/if}
            <Unfurl
              label="What these restrictions do"
              context={fmtLabel(app)}
              open={bgHelpOpen}
              onToggle={() => (bgHelpOpen = !bgHelpOpen)}
            >
              <p class="bg-help-copy"><strong>Keep asleep</strong> sets <code>RUN_ANY_IN_BACKGROUND</code> to <code>ignore</code> (Android 9+).</p>
              <p class="bg-help-copy"><strong>Strict background block</strong> also sets <code>RUN_IN_BACKGROUND</code>, <code>WAKE_LOCK</code>, and <code>START_FOREGROUND</code> to <code>ignore</code>, then stops background processes with <code>am kill</code>.</p>
              <p class="bg-help-copy"><strong>Wake up</strong> sets those ops back to <code>default</code>.</p>
            </Unfurl>
          </section>
        {/if}
      {/if}

      <div class="tools">
        {#if onRemeasure && !uninstalled && !missing}
          <button class="link-btn" onclick={() => onRemeasure?.()} disabled={measuring}>
            <span class="msr">refresh</span>{measuring ? "Measuring…" : "Re-measure"}
          </button>
        {/if}
        {#if !uninstalled && !missing}
          <button class="link-btn" onclick={backupApk} disabled={backup.status === "saving" || !stateKnown}>
            <span class="msr">backup</span>{backup.status === "saving" ? "Backing up…" : "Back up APK"}
          </button>
        {/if}
        {#if canReport && onReport}
          <button class="link-btn" onclick={reportApp}>
            <span class="msr">warning</span>Report this app
          </button>
        {/if}
      </div>
      {#if backup.status === "saved"}
        <p class="backup-note" role="status">
          Saved {backup.parts} APK part{backup.parts === 1 ? "" : "s"} to ATV Optimizer's private
          storage on this phone.
          <button class="inline-link" onclick={openBackups}>View in Backups</button>
        </p>
      {:else if backup.status === "failed"}
        <p class="backup-note failed" role="status">Backup failed: {backup.message}</p>
      {/if}

    </div>
  </div>
{/if}

<style>
  .sheet-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.6);
    z-index: 300;
    display: flex;
    align-items: flex-end;
  }
  .sheet {
    width: 100%;
    max-height: 90vh;
    overflow-y: auto;
    overscroll-behavior-y: contain;
    background: var(--surface-2);
    border-top: 1px solid var(--line);
    border-radius: 22px 22px 0 0;
    padding: 20px 24px calc(env(safe-area-inset-bottom) + 20px);
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 14px;
    animation: sheetUp 0.25s ease-out;
  }
  .sheet-head {
    display: flex;
    align-items: center;
    gap: 12px;
    position: relative;
  }
  .avatar {
    width: 46px;
    height: 46px;
    border-radius: 13px;
    background: var(--surface);
    display: grid;
    place-items: center;
    flex: none;
  }
  .avatar .msr {
    font-size: 24px;
    color: var(--text-soft);
  }
  .head-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    padding-right: 24px;
  }
  .app-name {
    font-size: 16px;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .app-pkg {
    font-size: 11px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .close {
    position: absolute;
    top: 0;
    right: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .close .msr {
    font-size: 20px;
  }
  .description {
    margin: 0;
    font-size: 13px;
    color: var(--text-soft);
    line-height: 1.45;
  }
  .rec-line {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 4px;
    font-size: 12px;
    color: var(--text-soft);
  }
  .provenance {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    font-size: 11px;
    color: var(--muted);
  }
  .sources {
    margin: -6px 0 0;
    padding-left: 18px;
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .measures {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 14px;
    margin: 0;
    padding: 12px 14px;
    border-radius: 13px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .measure {
    display: contents;
  }
  .measures dt {
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    padding-top: 2px;
  }
  .measures dd {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .measure-value {
    font-size: 12px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .measure-value.warn {
    color: var(--amber);
  }
  .measure-scope {
    font-size: 10px;
    color: var(--muted);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
  }
  .tools:empty {
    display: none;
  }
  .link-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 32px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .link-btn:disabled {
    opacity: 0.5;
  }
  .link-btn .msr {
    font-size: 16px;
  }
  .backup-note {
    margin: 0;
    font-size: 12px;
    color: var(--text-soft);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .backup-note.failed {
    color: var(--danger);
  }
  .inline-link {
    min-height: 32px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .fine-note {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }

  .tags {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    align-items: center;
  }
  .state-tag {
    font-size: 10px;
    font-weight: 700;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
    padding: 4px 9px;
    border-radius: 7px;
  }
  .state-tag.off {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }
  .tier-tag {
    white-space: nowrap;
    font-size: 10px;
    font-weight: 700;
    padding: 4px 9px;
    border-radius: 7px;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .tier-tag.loading {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 6%, transparent);
    text-transform: none;
  }
  .tier-tag.unavailable {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 14%, transparent);
  }
  .tier-tag.unknown {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 7%, transparent);
  }
  .tier-tag.safe {
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
  }
  .tier-tag.caution {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 14%, transparent);
  }
  .tier-tag.high-risk {
    color: var(--high-risk);
    background: color-mix(in srgb, var(--high-risk) 14%, transparent);
  }
  .tier-tag.blocked {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .meta-tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    color: var(--text-soft);
  }
  .meta-tag.recognised {
    font-size: 10px;
    font-weight: 700;
    padding: 4px 9px;
    border-radius: 7px;
    color: var(--text-soft);
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }

  .reason-block {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 13px 14px;
    border-radius: 13px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .reason-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .reason-text {
    font-size: 13px;
    color: var(--text-soft);
    line-height: 1.45;
  }
  .tier-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    align-self: flex-start;
    margin-top: 4px;
    padding: 0;
    background: transparent;
    border: none;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .tier-toggle .msr {
    font-size: 16px;
    transition: transform 0.15s ease;
  }
  .tier-toggle .msr.open {
    transform: rotate(180deg);
  }
  .tier-explainer {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
  }

  .reversible {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }
  .reversible .msr {
    font-size: 16px;
    color: var(--teal);
    flex: none;
  }

  .sheet-actions {
    display: flex;
    gap: 9px;
  }
  .act-btn {
    flex: 1;
    height: 46px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 13px;
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .act-btn:active {
    background: var(--surface-2);
  }
  .act-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .act-btn .msr {
    font-size: 18px;
  }
  .act-btn.danger {
    border-color: rgba(251, 107, 95, 0.3);
    background: rgba(251, 107, 95, 0.1);
    color: var(--danger);
  }
  .pro-badge {
    font-size: 9px;
    font-weight: 700;
    background: var(--accent);
    color: var(--accent-ink);
    padding: 2px 5px;
    border-radius: 5px;
  }
  .free-badge {
    font-size: 9px;
    font-weight: 700;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
    padding: 2px 5px;
    border-radius: 5px;
  }
  .blocked-note {
    margin: 0;
    font-size: 11px;
    color: var(--danger);
    line-height: 1.4;
  }
  .retry-safety {
    margin-left: 6px;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    font-weight: 700;
    text-decoration: underline;
    cursor: pointer;
  }
  .bg-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: 13px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .bg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .bg-state {
    font-size: 12px;
    color: var(--text);
  }
  .bg-state.warn {
    color: var(--amber);
  }
  .bg-cues {
    margin: 0;
    font-size: 11px;
    color: var(--text-soft);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .bg-err {
    color: var(--danger);
  }
  .bg-help-copy {
    margin: 0;
    overflow-wrap: anywhere;
  }
  @keyframes sheetUp {
    from {
      transform: translateY(100%);
    }
    to {
      transform: translateY(0);
    }
  }
</style>
