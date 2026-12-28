<script lang="ts">
  import AbsentSnapshotApps from "../../../../shared/components/AbsentSnapshotApps.svelte";
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import RefusedSettings from "$lib/components/RefusedSettings.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import { tip } from "$lib/tip";
  import { onMount, onDestroy, tick, untrack } from "svelte";
  import { page } from "$app/stores";
  import { goto } from "$app/navigation";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir, openUrl } from "@tauri-apps/plugin-opener";
  import { Channel } from "@tauri-apps/api/core";
  import { api } from "$lib/api";
  import { confirmAction } from "$lib/confirm";
  import { removalConfirmation } from "$lib/run-confirmation";
  import SnapshotNameDialog from "$lib/components/SnapshotNameDialog.svelte";
  import type {
    Device,
    HealthReport,
    LauncherStatus,
    CurrentLauncher,
    FireOsLauncherStatus,
    AppEntry,
    BackgroundRestrictionLevel,
    BackgroundRestrictionState,
    RecentBackgroundApp,
    SnapshotFile,
    SnapshotApplyPlan,
    SnapshotDriftReport,
    SnapshotSaveOutcome,
    ApplyResult,
    RecoveryResult,
    RebootMode,
    OtherPackage,
    ScreenshotResult,
    ResourceSample,
    Safety,
    DeviceType,
    NetworkCheckReport,
    CrashDigest,
    AppCrashSummary,
    DisabledSystemUpdate,
    ReclaimUpdatesResult,
  } from "$lib/types";
  import { deviceTypeLabel } from "$lib/types";
  import {
    formatUptime,
    connectionLabel,
    formatPingSummary,
    formatBytesMb,
  } from "../../../../shared/diagnostics";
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
  import PackageOutcomeList from "$lib/components/PackageOutcomeList.svelte";
  import SnapshotDriftPanel from "$lib/components/SnapshotDriftPanel.svelte";
  import type { MemoryEntry } from "$lib/types";
  import { getKeptPackages, setPackageKept, getShellAcknowledged, setShellAcknowledged, idKey } from "$lib/prefs";
  import Icon from "$lib/components/Icon.svelte";
  import ErrorNotice from "$lib/components/ErrorNotice.svelte";
  import SupportBadge from "$lib/components/SupportBadge.svelte";
  import SupportBanner from "$lib/components/SupportBanner.svelte";
  import { destructiveWarning } from "../../../../shared/support";
  import { metricNumber, temperatureContext } from "../../../../shared/health";
  import { formatDeviceOsLabel, isFireOsProps } from "../../../../shared/fire-os";
  import { classifyError } from "../../../../shared/errors";
  import FireOsToolsPanel from "$lib/components/FireOsToolsPanel.svelte";
  import { onSupportTiersUpdated } from "$lib/support-updates";
  import {
    isBlocked,
    safetyClass,
    safetyLabel,
    safetyReason,
    type SafetyStatus,
  } from "$lib/safety";
  import {
    canOfferStoreUninstall,
    canOfferUninstall,
    installSource,
    isReinstallable,
    recommendation,
    sideloadSource,
    uninstallOutcome,
    type Recommendation,
  } from "$lib/recommendation";
  import { isStaleUsage } from "$lib/usage";
  import AppRow from "$lib/components/AppRow.svelte";
  import RemovalHelp from "$lib/components/RemovalHelp.svelte";
  import AppColumnHelp from "$lib/components/AppColumnHelp.svelte";
  import BreakableId from "$lib/components/BreakableId.svelte";
  import {
    idleMeasurements,
    loadingMeasurements,
    reportLiveState,
    settled,
    type AppDetailInputs,
    type AppMeasurements,
  } from "$lib/app-details";
  import { reportFamily } from "$lib/app-report";
  import FilesTab from "$lib/components/FilesTab.svelte";
  import TweaksTab from "$lib/components/TweaksTab.svelte";
  import SideloadTab from "$lib/components/SideloadTab.svelte";
  import RemoteTab from "$lib/components/RemoteTab.svelte";
  import OptimizeTab from "$lib/components/OptimizeTab.svelte";
  import MediaTab from "$lib/components/MediaTab.svelte";
  import LogsTab from "$lib/components/LogsTab.svelte";
  import ShellTab from "$lib/components/ShellTab.svelte";

  let serial = $derived(decodeURIComponent($page.params.serial ?? ""));

  type Tab = "overview" | "health" | "media" | "launcher" | "apps" | "optimize" | "tweaks" | "remote" | "files" | "snapshot" | "sideload" | "shell" | "logs";
  let activeTab = $state<Tab>("overview");

  // macOS hides an idle scrollbar, so a tab strip that overflows a narrow
  // window looked cut off. Fade whichever edge has more tabs past it.
  let tabsEl = $state<HTMLDivElement>();
  let tabsMoreLeft = $state(false);
  let tabsMoreRight = $state(false);
  function measureTabs() {
    if (!tabsEl) return;
    tabsMoreLeft = tabsEl.scrollLeft > 1;
    tabsMoreRight = tabsEl.scrollLeft + tabsEl.clientWidth < tabsEl.scrollWidth - 1;
  }
  $effect(() => {
    if (!tabsEl) return;
    const observer = new ResizeObserver(measureTabs);
    observer.observe(tabsEl);
    return () => observer.disconnect();
  });
  $effect(() => {
    void activeTab;
    tabsEl?.querySelector(".active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  let device = $state<Device | null>(null);
  let deviceErr = $state<string | null>(null);

  let report = $state<HealthReport | null>(null);
  let reportLoading = $state(false);
  let reportErr = $state<string | null>(null);
  // Set when a device-state change in another tab makes the health report
  // stale, so it re-fetches (in the background, keeping current data on screen)
  // the next time the Health tab is opened.
  let healthStale = $state(false);
  let reportLastRefreshed = $state<Date | null>(null);
  let liveRefresh = $state(false);
  let liveRefreshTimer: ReturnType<typeof setInterval> | null = null;
  const LIVE_REFRESH_INTERVAL_MS = 3000;
  type PackageState = "enabled" | "disabled" | "missing";
  type PageContext = { serial: string; epoch: number };
  /// Keyed by the full process name.
  let memorySafety = $state<Record<string, SafetyStatus>>({});
  /// Installed packages on this device, for confirming a memory row's package.
  let memoryConfirmed = $state<Set<string>>(new Set());
  /// Package whose safety detail is expanded in the App List, or null. One at a
  /// time: the verdict is a single line, and the reasoning behind it is worth
  /// reading properly rather than skimming twelve at once.
  let expandedSafety = $state<string | null>(null);
  let packageSafety = $state<Record<string, SafetyStatus>>({});
  /// Packages the user has decided to keep on THIS device. An opinion, not
  /// device state — it never touches a snapshot, and it is keyed by hardware
  /// id so it cannot leak between two TVs that swapped addresses.
  let keptPackages = $state<Set<string>>(new Set());
  /// Hides rows that are already decided — kept, or already disabled/removed —
  /// so the list works as a shrinking worklist.
  let hideDecided = $state(false);

  /// A placeholder serial (`unknown`, blank) identifies nothing: two such TVs
  /// would share Keep choices and expert-shell consent. The backend treats
  /// the same values as absent.
  function realHardwareId(raw: string | null | undefined): string | null {
    const id = raw?.trim() ?? "";
    if (!id || id.toLowerCase() === "unknown") return null;
    return id;
  }
  const hardwareId = $derived(realHardwareId(device?.properties?.serial_number));

  function toggleKept(pkg: string) {
    keptPackages = new Set(setPackageKept(hardwareId, pkg, !keptPackages.has(pkg)));
  }
  let pageEpoch = $state(0);
  let deviceRequest = 0;
  let healthRequest = 0;
  let appsRequest = 0;
  let otherRequest = 0;
  let enrichmentRequest = 0;
  let mutationRequest = 0;
  let destroyed = false;

  let profileCopied = $state(false);

  /// The whole spec sheet as text, for pasting into a bug report.
  async function copyProfile() {
    const p = device?.properties;
    if (!p) return;
    const lines = [
      `Friendly name: ${shown(p.friendly_name)}`,
      `Brand: ${shown(p.brand)}`,
      `Model: ${shown(p.model)}`,
      `Codename: ${shown(p.device_codename)}`,
      `Manufacturer: ${shown(p.manufacturer)}`,
      `Android version: ${shown(p.android_release)} (SDK ${shown(p.sdk_level)})`,
      `Build ID: ${shown(p.build_id)}`,
      `Board platform: ${shown(p.board_platform)}`,
      `Hardware ID: ${shown(p.serial_number)}`,
    ];
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      profileCopied = true;
      setTimeout(() => (profileCopied = false), 2000);
    } catch {
      /* clipboard unavailable — the values are all on screen anyway */
    }
  }

  /// Safety for one row of the memory report.
  ///
  /// A name the device reports as an installed package gets that package's
  /// verdict — the same one the App List shows, so the two screens cannot
  /// disagree about one app. A name we cannot tie to an installed package
  /// stays a process: catalog-free classification only, and it is shown as
  /// "Not an app" rather than as a verdict. tests/memory-safety.mjs pins that
  /// an unverified name never reads as Safe to remove.
  async function memorySafetyFor(m: MemoryEntry, installed: Set<string>): Promise<Safety> {
    const pkg = confirmedPackage(m, installed);
    return pkg ? api.safetyInfo(pkg) : api.processSafetyInfo(m.process);
  }

  /// The row's package, only once the device has confirmed it is installed.
  /// `com.foo:remote` is com.foo's process; `media.codec` only looks like a
  /// package, and stays a process because nothing by that name is installed.
  function confirmedPackage(m: MemoryEntry, installed: Set<string>): string | null {
    return m.package !== null && installed.has(m.package) ? m.package : null;
  }

  function capturePageContext(): PageContext {
    return { serial, epoch: pageEpoch };
  }

  function pageContextIsCurrent(context: PageContext): boolean {
    return !destroyed && context.serial === serial && context.epoch === pageEpoch;
  }

  let renaming = $state(false);
  let renameValue = $state("");
  let renameBusy = $state(false);

  let screenshotBusy = $state(false);
  let screenshot = $state<ScreenshotResult | null>(null);

  let trimBusy = $state(false);
  let trimMessage = $state("");
  let trimMemBusy = $state(false);
  let trimMemMessage = $state("");

  let netCheck = $state<NetworkCheckReport | null>(null);
  let netCheckLoading = $state(false);
  let netCheckErr = $state<string | null>(null);
  let netCheckRequest = 0;

  let crashDigest = $state<CrashDigest | null>(null);
  let crashLoading = $state(false);
  let crashErr = $state<string | null>(null);
  let crashActionBusy = $state<string | null>(null);
  let crashActionMsg = $state("");
  let crashRequest = 0;

  let disabledUpdates = $state<DisabledSystemUpdate[]>([]);
  let updatesLoaded = $state(false);
  let updatesLoading = $state(false);
  let updatesErr = $state<string | null>(null);
  let updatesRequest = 0;
  let reclaimBusy = $state(false);
  let reclaimResult = $state<ReclaimUpdatesResult | null>(null);
  let reclaimErr = $state<string | null>(null);

  let launchers = $state<LauncherStatus[]>([]);
  // "Loaded" flags track load *attempts* — an empty result is a valid loaded
  // state. Guarding the lazy-load effect on `length === 0` instead re-fetches
  // forever when a list is legitimately empty (e.g. zero snapshots).
  let launchersLoaded = $state(false);
  let launcherLoading = $state(false);
  let currentLauncher = $state<CurrentLauncher | null>(null);
  let fireOsStatus = $state<FireOsLauncherStatus | null>(null);
  let isFireOs = $derived(fireOsStatus?.fire_os === "fire_os");
  let deviceIsFireOs = $derived(isFireOs || isFireOsProps(device?.properties));
  let recCtx = $derived({ fireOs: deviceIsFireOs });
  let isNotFireOs = $derived(fireOsStatus?.fire_os === "not_fire_os");
  let isFireOsUnknown = $derived(
    launchersLoaded && (fireOsStatus === null || fireOsStatus.fire_os === "unknown"),
  );
  // Unread accessibility settings claim nothing: no launcher is current, and
  // only the free Turn off is offered.
  let fireOsReadable = $derived(fireOsStatus?.settings_readable === true);
  // With Home unknown (unread, or the TV named none), any stock row could be
  // the only Home screen, so stock Disable stays off.
  let stockDisableBlocked = $derived(!currentLauncher?.package);
  const STOCK_DISABLE_BLOCKED = "Disable is off until the TV reports its current Home app. Refresh to try again.";
  let channelDisabled = $state<boolean | null>(null);
  let launcherErr = $state<string | null>(null);
  let launcherActionBusy = $state<string | null>(null); // package id currently being acted on
  let launcherActionMessage = $state("");
  let launcherSetResult = $state<{ package: string; message: string } | null>(null);
  let launcherRequest = 0;
  /// Per-stage record from the last failed launcher switch, offered as a copy
  /// button. Kept out of the message itself — it is for a bug report, not for
  /// reading on screen.
  let launcherDiagnostics = $state<string[]>([]);
  let launcherDiagnosticsCopied = $state(false);
  let launcherProgress = $state(""); // live per-step status while a switch is in flight
  /// "Open Play Store on TV" worked; the list re-polls until the app shows up.
  let storeOpened = $state<{ pkg: string; name: string } | null>(null);
  let storePollTimer: ReturnType<typeof setInterval> | null = null;
  /// Advanced "Set another app as Home…": every installed app, not just the
  /// ones that declare a Home screen. Taking over from stock is its own step.
  let homePickerPackages = $state<OtherPackage[]>([]);
  let homePickerLoading = $state(false);
  let homePickerErr = $state<string | null>(null);
  let homePickerChoice = $state("");
  let homePickerActivity = $state("");
  let homePickerBusy = $state<"set" | "save" | "stock" | null>(null);
  let homePickerMessage = $state("");
  let homePickerOk = $state(false);
  let stockConfirmOpen = $state(false);

  let apps = $state<AppEntry[]>([]);
  let appsLoaded = $state(false);
  let appsLoading = $state(false);
  let appsErr = $state<string | null>(null);
  /// Missing or invalid entries stay absent: absence means inventory unavailable.
  let appStates = $state<Record<string, PackageState>>({});
  /// `pm list packages -3`. Null until read, or when the read failed: every
  /// review row then suggests Disable.
  let userInstalled = $state<ReadonlySet<string> | null>(null);
  /// True while appStates is being re-read after a run that changed the
  /// device. The cached states may predate the run, so nothing reports them.
  let appStatesResyncing = $state(false);
  let appStatesResync = 0;
  /// True after a run changed the device while the App List inventory was not
  /// loaded, so there was nothing to re-read. Cleared when it next loads.
  let statesUnreadAfterRun = $state(false);
  /// True after a run changed the device since "Everything else" was read.
  /// Only the catalog is re-read after a run, so those rows' states may
  /// predate it until that list is loaded again.
  let othersStaleAfterRun = $state(false);
  let deviceRuns = 0;

  function noteDeviceRun() {
    deviceRuns++;
    othersStaleAfterRun = true;
  }

  /// True from the moment an Optimize run starts until the page takes over
  /// with its post-run re-read. Packages change one by one during the run, so
  /// no cached state is reported for any of them until then.
  let optimizeRunActive = $state(false);

  function optimizeRunStarted() {
    noteDeviceRun();
    optimizeRunActive = true;
  }

  /// Hand the run's guard to the post-run flags. A run that ended without
  /// its own re-read leaves every state unread until the inventory is.
  function endOptimizeRun(reRead: boolean) {
    if (!optimizeRunActive) return;
    optimizeRunActive = false;
    noteDeviceRun();
    if (!reRead) statesUnreadAfterRun = true;
  }
  let catalogInventoryVersion = 0;
  let appSearch = $state("");
  let packageStateFilter = $state<"all" | "enabled" | "disabled">("all");
  // Default on: the catalog lists ~70 known apps, most not present on any given
  // device, so an unfiltered list is mostly un-actionable "Missing" rows. Start
  // focused on what's installed; unticking reveals the full catalog.
  let hideNotInstalled = $state(true);
  let showSystemOthers = $state(false);
  /// Installed packages not in the curated catalog (sideloaded apps like
  /// SmartTube + system internals). Loaded lazily on the Apps tab.
  let otherPackages = $state<OtherPackage[]>([]);
  let othersLoading = $state(false);
  let othersLoaded = $state(false);
  let othersErr = $state<string | null>(null);
  let otherInventoryVersion = 0;
  /// package → resident RAM (MB) for apps running right now. Lazy-loaded after
  /// the list paints; most apps aren't here (not running), so a value means the
  /// app is actively holding RAM — the cue for "disable this unused app".
  let appMemory = $state<Record<string, number>>({});
  /// package → last-used / launch count, lazy-loaded alongside RAM. Powers the
  /// "remove if unused" signal (never opened / months idle).
  let appUsage = $state<Record<string, import("$lib/types").AppUsage>>({});
  /// package → installed storage (disk, not RAM), from one `dumpsys diskstats`.
  let appStorage = $state<Record<string, import("$lib/types").AppStorage>>({});
  /// Whether each of the three reads above landed, and when. An empty map
  /// beside an unavailable read means "we don't know", never "nothing".
  let appMeasures = $state<AppMeasurements>(idleMeasurements());
  type ActivityFilter = "all" | "boot" | "background";
  let appActivityFilter = $state<ActivityFilter>("all");
  let bootPackages = $state<Set<string> | null>(null);
  let bootReadError = $state(false);
  let recentBgMap = $state<Record<string, RecentBackgroundApp>>({});
  let recentBgReady = $state(false);
  let recentBgError = $state(false);
  let bgLevelMap = $state<Record<string, BackgroundRestrictionLevel>>({});

  function handleBackgroundChanged(pkg: string, state: BackgroundRestrictionState | null) {
    if (!state) return;
    bgLevelMap = { ...bgLevelMap, [pkg]: state.level };
  }

  function matchesActivityFilter(pkg: string): boolean {
    if (appActivityFilter === "boot") return bootPackages?.has(pkg) ?? false;
    if (appActivityFilter === "background") {
      return recentBgReady && Object.prototype.hasOwnProperty.call(recentBgMap, pkg);
    }
    return true;
  }

  function appDetails(pkg: string): AppDetailInputs {
    return {
      serial,
      measures: appMeasures,
      memoryMb: appMemory[pkg],
      usage: appUsage[pkg],
      storage: appStorage[pkg],
      onRemeasure: () => void loadAppMemory(),
      // A catalog package the page has no current state for is unknown, not
      // whatever an older row last said.
      liveState: reportLiveState(
        apps.some((a) => a.package === pkg),
        appStates[pkg],
        appStatesResyncing,
        statesUnreadAfterRun || optimizeRunActive,
        othersStaleAfterRun,
      ),
      report: device
        ? {
            family: reportFamily(device.device_type, device.tv_evidence),
            androidVersion: device.properties?.android_release ?? null,
            // A placeholder ro.serialno ("unknown") identifies nothing, and
            // scrubbing it would eat that word from the user's note.
            redact: [serial, device.serial, idKey(device.properties?.serial_number)].filter(
              (id): id is string => !!idKey(id),
            ),
          }
        : undefined,
    };
  }

  function matchesSearch(name: string, pkg: string): boolean {
    const q = appSearch.trim().toLowerCase();
    if (!q) return true;
    return name.toLowerCase().includes(q) || pkg.toLowerCase().includes(q);
  }

  let visibleApps = $derived(
    apps.filter((a) => {
      if (packageStateFilter !== "all" && appStates[a.package] !== packageStateFilter) return false;
      if (hideNotInstalled && appStates[a.package] === "missing") return false;
      // "Decided" is kept-by-you or already off the device; hiding both turns
      // the list into a worklist that shrinks as you work.
      if (hideDecided) {
        const st = appStates[a.package];
        if (keptPackages.has(a.package) || st === "disabled" || st === "missing") return false;
      }
      if (!matchesActivityFilter(a.package)) return false;
      return matchesSearch(a.name, a.package);
    }),
  );
  let visibleOthers = $derived(
    otherPackages.filter((o) => {
      if (packageStateFilter !== "all" && (o.enabled ? "enabled" : "disabled") !== packageStateFilter) return false;
      if (!showSystemOthers && o.system) return false;
      if (!matchesActivityFilter(o.package)) return false;
      return matchesSearch(o.name ?? o.package, o.package);
    }),
  );
  let appActionBusy = $state<string | null>(null);
  let appActionMessage = $state("");
  /// The last failed app action, shown through ErrorNotice.
  let appActionError = $state<{ action: string; error: string } | null>(null);
  /// A change that landed only in part (stock disabled, its setup helper left
  /// on): shown as a warning, not a failure, while its message is current.
  let appActionWarning = $state<{ heading: string; message: string } | null>(null);

  function showAppActionError(action: string, error: unknown, note = "") {
    appActionMessage = note;
    appActionError = { action, error: String(error) };
  }
  let appMutationInFlight = $state(false);
  /// Package the "Copy to another device" panel is open for, plus targets.
  let clonePkg = $state<string | null>(null);
  let cloneTargets = $state<Device[]>([]);
  let cloneBusy = $state(false);

  let snapshots = $state<SnapshotFile[]>([]);
  let snapshotsLoaded = $state(false);
  let snapshotsErr = $state<string | null>(null);
  let snapshotDeletePath = $state<string | null>(null);
  let snapshotDeleteMsg = $state("");
  let snapshotDeleteErr = $state<string | null>(null);
  let saveBusy = $state(false);
  /// The open "Save snapshot" name dialog, waiting for a name or Cancel.
  let snapshotNameRequest = $state<{
    resolve: (label: string | null) => void;
    returnFocus: HTMLElement | null;
    returnPanel: HTMLElement | null;
  } | null>(null);
  let saveResult = $state<string>("");
  let previewPath = $state<string | null>(null);
  let preview = $state<SnapshotApplyPlan | null>(null);
  let previewSelection = $state<RestoreSelectionDraft | null>(null);
  let previewBusy = $state(false);
  let previewErr = $state<string | null>(null);
  let driftBusyPath = $state<string | null>(null);
  let driftByPath = $state<Record<string, SnapshotDriftReport>>({});
  let driftErrByPath = $state<Record<string, string>>({});

  // Header actions: reboot menu visibility, disconnect/reboot status, recovery.
  let rebootMenuOpen = $state(false);
  let rebootBusy = $state(false);
  let headerActionMsg = $state<string>("");
  let disconnectBusy = $state(false);

  let recoveryBusy = $state(false);
  let recoveryResult = $state<RecoveryResult | null>(null);
  let recoveryErr = $state<string | null>(null);

  // Apply snapshot (confirm step after preview).
  let applyBusy = $state(false);
  let applyResult = $state<ApplyResult | null>(null);
  let applyErr = $state<string | null>(null);

  // OptimizeTab caches a plan keyed on the installed/disabled sets. Bumping
  // this token (after an App List action, snapshot apply, or panic recovery)
  // tells the tab to drop that stale plan and reload fresh next run.
  let optimizeResetToken = $state(0);
  let mediaResetToken = $state(0);
  /// Remembered per TV by hardware id, and only in this page's state for a TV
  /// without one. Resolved once per identity and written back on every change —
  /// never re-read over live state: re-reading it inside a loader such as
  /// `loadApps` would clear the tick whenever the App List or Health refreshes
  /// underneath it (tests/shell-acknowledge.mjs).
  let shellAcknowledged = $state(false);
  let shellAckResolvedFor: string | null = null;
  $effect(() => {
    const identity = hardwareId ?? serial;
    if (identity === shellAckResolvedFor) return;
    shellAckResolvedFor = identity;
    shellAcknowledged = getShellAcknowledged(hardwareId);
    // Optimize reads Keep choices too, and can be opened before the App List
    // or Health ever load; resolve them here so a kept app is never armed.
    keptPackages = getKeptPackages(hardwareId);
  });

  async function loadDevice() {
    const context = capturePageContext();
    const request = ++deviceRequest;
    deviceErr = null;
    try {
      const nextDevice = await api.deviceProfile(context.serial);
      if (!pageContextIsCurrent(context) || request !== deviceRequest) return;
      // The key was a transport alias the device list collapsed into this row
      // (matched on hardware id by the backend). Move to the row's own key so
      // every later command, and the clone-target list, agree on one device.
      if (nextDevice.serial !== context.serial) {
        void goto(`/devices/${encodeURIComponent(nextDevice.serial)}`, { replaceState: true });
        return;
      }
      device = nextDevice;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== deviceRequest) return;
      deviceErr = String(e);
    }
  }

  async function clearCaches() {
    const context = capturePageContext();
    trimBusy = true;
    trimMessage = "";
    try {
      const r = await api.trimCaches(context.serial);
      if (!pageContextIsCurrent(context)) return;
      trimMessage = r.message.trim() || (r.ok ? "App caches cleared." : "Failed to clear caches.");
      if (r.ok) {
        refreshMeasurements();
        await loadHealth();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      trimMessage = String(e);
    } finally {
      trimBusy = false;
    }
  }

  async function trimMemory() {
    const context = capturePageContext();
    trimMemBusy = true;
    trimMemMessage = "";
    try {
      const r = await api.trimMemory(context.serial);
      if (!pageContextIsCurrent(context)) return;
      trimMemMessage = r.message.trim();
      if (r.ok) {
        await loadHealth();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      trimMemMessage = String(e);
    } finally {
      trimMemBusy = false;
    }
  }

  async function runNetworkCheck() {
    const context = capturePageContext();
    const request = ++netCheckRequest;
    netCheckLoading = true;
    netCheckErr = null;
    try {
      const next = await api.networkCheck(context.serial);
      if (!pageContextIsCurrent(context) || request !== netCheckRequest) return;
      netCheck = next;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== netCheckRequest) return;
      netCheckErr = String(e);
    } finally {
      if (pageContextIsCurrent(context) && request === netCheckRequest) {
        netCheckLoading = false;
      }
    }
  }

  async function loadCrashDigest() {
    const context = capturePageContext();
    const request = ++crashRequest;
    crashLoading = true;
    crashErr = null;
    crashActionMsg = "";
    try {
      const next = await api.crashDigest(context.serial);
      if (!pageContextIsCurrent(context) || request !== crashRequest) return;
      crashDigest = next;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== crashRequest) return;
      crashErr = String(e);
    } finally {
      if (pageContextIsCurrent(context) && request === crashRequest) {
        crashLoading = false;
      }
    }
  }

  async function forceStopCrasher(pkg: string) {
    const context = capturePageContext();
    crashActionBusy = pkg;
    crashActionMsg = "";
    try {
      const r = await api.forceStop(context.serial, pkg);
      if (!pageContextIsCurrent(context)) return;
      crashActionMsg = r.message.trim() || (r.ok ? `Force-stopped ${pkg}.` : `Couldn't force-stop ${pkg}.`);
      if (r.ok) {
        await loadHealth();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      crashActionMsg = String(e);
    } finally {
      if (pageContextIsCurrent(context)) {
        crashActionBusy = null;
      }
    }
  }

  async function clearCrasherData(app: AppCrashSummary) {
    // Defense-in-depth: UI only renders Clear Data for confirmed non-system,
    // non-protected apps, and refuses again before confirming.
    if (app.system || app.protected || !app.can_clear_data) return;
    const context = capturePageContext();
    const ok = await confirmAction(
      `Clear app data for ${app.package}?\n\nThis permanently erases logins, settings, and downloaded files for this app. It cannot be undone (the app stays installed).`,
    );
    if (!ok || !pageContextIsCurrent(context)) return;
    crashActionBusy = app.package;
    crashActionMsg = "";
    try {
      const r = await api.clearAppData(context.serial, app.package);
      if (!pageContextIsCurrent(context)) return;
      crashActionMsg = r.message.trim();
      if (r.ok) {
        refreshMeasurements();
        await loadHealth();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      crashActionMsg = String(e);
    } finally {
      if (pageContextIsCurrent(context)) {
        crashActionBusy = null;
      }
    }
  }

  async function scanDisabledUpdates(preserveReclaim = false) {
    const context = capturePageContext();
    const request = ++updatesRequest;
    updatesLoading = true;
    updatesErr = null;
    if (!preserveReclaim) {
      reclaimResult = null;
      reclaimErr = null;
    }
    try {
      const list = await api.listDisabledSystemUpdates(context.serial);
      if (!pageContextIsCurrent(context) || request !== updatesRequest) return;
      disabledUpdates = list;
      updatesLoaded = true;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== updatesRequest) return;
      updatesErr = String(e);
    } finally {
      if (pageContextIsCurrent(context) && request === updatesRequest) {
        updatesLoading = false;
      }
    }
  }

  async function reclaimUpdates() {
    if (disabledUpdates.length === 0) return;
    const context = capturePageContext();
    const packages = disabledUpdates.map((u) => u.package);
    const count = packages.length;
    const ok = await confirmAction(
      `Reclaim downloaded updates for ${count} disabled preinstalled app(s)?\n\n` +
        `Warning: downgrading an updated system app back to its factory version permanently deletes its saved app data (logins, settings, and downloads) and cannot be undone by re-enabling it.\n\n` +
        `Requires Android 10+. Runs pm uninstall-system-updates and immediately re-disables each app for user 0 so none come back enabled; Protected apps are excluded.`,
    );
    if (!ok || !pageContextIsCurrent(context)) return;
    reclaimBusy = true;
    reclaimErr = null;
    reclaimResult = null;
    try {
      const r = await api.reclaimDisabledSystemUpdates(context.serial, packages);
      if (!pageContextIsCurrent(context)) return;
      reclaimResult = r;
      if (r.reclaimed_count > 0 || r.ok) {
        const reclaimedSet = new Set(r.packages.filter((p) => p.ok).map((p) => p.package));
        disabledUpdates = disabledUpdates.filter((u) => !reclaimedSet.has(u.package));
        await scanDisabledUpdates(true);
        refreshMeasurements();
        await loadHealth();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      reclaimErr = String(e);
    } finally {
      if (pageContextIsCurrent(context)) {
        reclaimBusy = false;
      }
    }
  }

  // CPU + network rates, fetched separately from the health report: the
  // sample needs a one-second device-side window, and making every refresh
  // wait for it would make the whole tab feel slow.
  let resource = $state<ResourceSample | null>(null);
  let resourceLoading = $state(false);

  /// Fastest inbound interface in the last sample — the one worth a tile.
  /// Ties and empty samples give null, which the tile renders as a dash.
  const busiest = $derived(
    (resource?.interfaces ?? [])
      .filter((n) => n.rx_bytes_per_s != null)
      .sort((a, b) => (b.rx_bytes_per_s ?? 0) - (a.rx_bytes_per_s ?? 0))[0] ?? null,
  );
  const busiestRate = $derived(busiest?.rx_bytes_per_s ?? null);
  const busiestName = $derived(busiest?.name ?? null);

  /// Shared by the RAM tile and the RAM meter, which live in two separate
  /// cards and must not drift apart.
  const ramPct = $derived(
    report?.ram.total_mb && report.ram.used_mb != null
      ? Math.round((report.ram.used_mb / report.ram.total_mb) * 100)
      : null,
  );
  const ramFreeMb = $derived(
    report?.ram.total_mb != null && report?.ram.used_mb != null
      ? report.ram.total_mb - report.ram.used_mb
      : null,
  );

  let resourceErr = $state<string | null>(null);
  let resourceRequest = 0;

  async function loadResourceSample() {
    if (resourceLoading) return;
    const context = capturePageContext();
    const request = ++resourceRequest;
    resourceLoading = true;
    resourceErr = null;
    try {
      const sample = await api.resourceSample(context.serial);
      if (!pageContextIsCurrent(context) || request !== resourceRequest) return;
      resource = sample;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== resourceRequest) return;
      resource = null;
      resourceErr = String(e);
    } finally {
      if (pageContextIsCurrent(context) && request === resourceRequest) resourceLoading = false;
    }
  }

  /// Colour a usage meter by how full it is.
  function meterTone(percent: number | null): string {
    if (percent == null) return "";
    if (percent >= 90) return "danger";
    if (percent >= 75) return "warn";
    return "ok";
  }

  /// How hard the TV is paging. Only ever a claim when we know what it is a
  /// share OF — a bare "512 MB of swap" says nothing without the total, so an
  /// unknown total colours nothing.
  let swapTone = $derived.by(() => {
    const swap = report?.ram.swap_mb;
    const total = report?.ram.total_mb;
    if (swap == null || total == null || total <= 0) return null;
    const share = (swap / total) * 100;
    if (share >= 50) return "danger";
    if (share >= 25) return "warn";
    return null;
  });

  /// Temperature context from the same reads the phone uses. The figure is
  /// coloured only by what the TV reported about it: Android's thermal status,
  /// or the reading passing its own sensor's throttling threshold. A bare
  /// number with neither claims nothing, so it stays uncoloured.
  let thermal = $derived(temperatureContext(report));
  /// The worse of the device-wide status and the selected sensor's own: a
  /// sensor reporting throttling is never hidden behind a calm device status.
  let worstStatus = $derived.by(() => {
    const { deviceStatus, sensorStatus } = thermal;
    if (deviceStatus == null) return sensorStatus;
    if (sensorStatus == null) return deviceStatus;
    return Math.max(deviceStatus, sensorStatus);
  });
  let tempTone = $derived.by(() => {
    if (thermal.value == null && worstStatus == null) return null;
    if (worstStatus != null && worstStatus >= 4) return "danger";
    if (worstStatus != null && worstStatus >= 2) return "warn";
    if (thermal.value != null && thermal.throttle != null && thermal.value >= thermal.throttle) return "warn";
    return null;
  });
  let tempFoot = $derived.by(() => {
    if (thermal.value == null && thermal.status == null) return "not reported";
    const sensorWorse =
      thermal.sensorStatus != null && thermal.deviceStatus != null && thermal.sensorStatus > thermal.deviceStatus;
    if (sensorWorse) return `${thermal.cached ? "Cached sensor" : "Sensor"}: ${thermal.sensorStatusLabel}`;
    if (thermal.status != null) return thermal.statusLabel;
    return thermal.comparison ?? thermal.statusLabel;
  });

  /// Bytes/s → the largest unit that keeps the number readable.
  function formatRate(bytesPerSecond: number | null): string {
    if (bytesPerSecond == null) return "—";
    if (bytesPerSecond < 1024) return `${bytesPerSecond} B/s`;
    if (bytesPerSecond < 1024 * 1024) return `${(bytesPerSecond / 1024).toFixed(1)} KB/s`;
    return `${(bytesPerSecond / (1024 * 1024)).toFixed(2)} MB/s`;
  }

  function isDisconnectedError(e: unknown): boolean {
    const code = classifyError(e);
    return code === "not_connected" || code === "connection_lost" || code === "device_offline";
  }

  function stopLiveRefresh() {
    if (liveRefreshTimer) {
      clearInterval(liveRefreshTimer);
      liveRefreshTimer = null;
    }
    liveRefresh = false;
  }

  async function loadHealth() {
    const context = capturePageContext();
    const request = ++healthRequest;
    reportLoading = true;
    reportErr = null;
    // Kick the sample off in parallel and let it land on its own.
    void loadResourceSample();
    // Deliberately NOT clearing memorySafety here: Live Refresh ticks every
    // three seconds, and wiping the map would blank the whole Safety column to
    // "Checking" and back on every tick. A process's verdict does not
    // change between ticks; the effect below refetches when the *set* of
    // processes changes.
    try {
      const nextReport = await api.healthReport(context.serial);
      if (!pageContextIsCurrent(context) || request !== healthRequest) return;
      report = nextReport;
      reportLastRefreshed = new Date();
      const rows = [
        ...new Map(nextReport.top_memory.map((m) => [m.process, m])).values(),
      ];
      memorySafety = Object.fromEntries(rows.map((m) => [m.process, { status: "checking" }]));
      // These are process names from `dumpsys meminfo`, and a process can be
      // named anything, so a bare name must not inherit a curated verdict.
      // But a name that matches a package the device reports as installed IS
      // that package — Android names a process after its package by default —
      // and for those the catalog applies legitimately. So: confirm against
      // the installed list first, and only then ask the catalog-aware lookup.
      // Anything we cannot confirm still gets the catalog-free classification.
      let installed: Set<string>;
      try {
        installed = new Set(
          (await api.listInstalledPackagesQuietly(context.serial)).map((p) => p.package),
        );
      } catch (firstErr) {
        if (!pageContextIsCurrent(context) || request !== healthRequest) return;
        console.warn("[health] listInstalledPackages failed; retrying once:", firstErr);
        try {
          installed = new Set(
            (await api.listInstalledPackages(context.serial)).map((p) => p.package),
          );
        } catch (secondErr) {
          if (!pageContextIsCurrent(context) || request !== healthRequest) return;
          console.warn(
            "[health] listInstalledPackages retry failed; treating rows as unverified:",
            secondErr,
          );
          void api
            .logUiEvent("health_pkg_fallback", String(secondErr).slice(0, 120))
            .catch(() => {});
          // No installed list means nothing is confirmed; fall back to treating
          // every row as an unverified process rather than guessing.
          installed = new Set();
        }
      }
      if (!pageContextIsCurrent(context) || request !== healthRequest) return;
      memoryConfirmed = installed;
      const results = await Promise.allSettled(
        rows.map((m) => memorySafetyFor(m, installed)),
      );
      // Deliberately not comparing `report` to `nextReport`: `report` is
      // $state, so assigning an object stores a deep proxy and the identity
      // check is always true, which would bail out here every time and leave
      // every row stuck on "Checking". The request token already proves this
      // load is the current one.
      if (!pageContextIsCurrent(context) || request !== healthRequest) return;
      memorySafety = Object.fromEntries(rows.map((m, index) => {
        const result = results[index];
        return result.status === "fulfilled"
          ? [m.process, { status: "ready", verdict: result.value } satisfies SafetyStatus]
          : [m.process, { status: "unavailable", reason: String(result.reason) } satisfies SafetyStatus];
      }));
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== healthRequest) return;
      if (isDisconnectedError(e)) stopLiveRefresh();
      reportErr = String(e);
    } finally {
      if (pageContextIsCurrent(context) && request === healthRequest) reportLoading = false;
    }
  }

  function toggleLiveRefresh() {
    if (!liveRefresh) {
      liveRefresh = true;
      // Don't double-fire if a manual refresh is in flight; the interval also
      // checks before firing.
      liveRefreshTimer = setInterval(() => {
        if (!reportLoading) loadHealth();
      }, LIVE_REFRESH_INTERVAL_MS);
    } else {
      stopLiveRefresh();
    }
  }

  function relativeRefreshLabel(d: Date | null): string {
    if (!d) return "never";
    const secs = Math.max(0, Math.floor((Date.now() - d.getTime()) / 1000));
    if (secs < 5) return "just now";
    if (secs < 60) return `${secs}s ago`;
    if (secs < 3600) return `${Math.floor(secs / 60)}m ago`;
    return `${Math.floor(secs / 3600)}h ago`;
  }

  // Force the relative-time label to re-render every second when live-refresh
  // is on. The derived value depends on `now` so the template reactively
  // updates without us re-binding anything.
  let now = $state(Date.now());
  let nowTicker: ReturnType<typeof setInterval> | null = null;
  let refreshLabel = $derived.by(() => {
    void now; // touch to register reactivity
    return reportLastRefreshed ? `Updated ${relativeRefreshLabel(reportLastRefreshed)}` : "Not loaded";
  });
  $effect(() => {
    if (liveRefresh && !nowTicker) {
      nowTicker = setInterval(() => (now = Date.now()), 1000);
    } else if (!liveRefresh && nowTicker) {
      clearInterval(nowTicker);
      nowTicker = null;
    }
  });

  onDestroy(() => {
    destroyed = true;
    pageEpoch++;
    deviceRequest++;
    healthRequest++;
    appsRequest++;
    otherRequest++;
    enrichmentRequest++;
    mutationRequest++;
    stopLiveRefresh();
    if (nowTicker) clearInterval(nowTicker);
    stopStorePoll();
    answerSnapshotName(null);
  });

  async function loadLauncher() {
    const context = capturePageContext();
    const request = ++launcherRequest;
    launcherLoading = true;
    launcherErr = null;
    try {
      const [list, cur, chan, fireOs] = await Promise.all([
        api.listLaunchers(context.serial),
        // An unreadable Home app still shows the list, with stock Disable off.
        api.currentLauncher(context.serial).catch(() => null),
        api.channelProviderDisabled(context.serial),
        api.fireOsLauncherStatus(context.serial).catch(() => null),
      ]);
      if (!pageContextIsCurrent(context) || request !== launcherRequest) return false;
      launchers = list;
      currentLauncher = cur;
      channelDisabled = chan;
      fireOsStatus = fireOs;
      return cur !== null;
    } catch (e) {
      if (pageContextIsCurrent(context) && request === launcherRequest) {
        if (isDisconnectedError(e)) stopStorePoll();
        launcherErr = String(e);
      }
      return false;
    } finally {
      if (pageContextIsCurrent(context) && request === launcherRequest) {
        launcherLoading = false;
        launchersLoaded = true;
      }
    }
  }

  /// The type the catalog section was read for; "other" excludes exactly it,
  /// so every package lands in one section.
  let catalogDeviceType: DeviceType = "unknown";

  async function loadApps() {
    if (!device) return;
    const context = capturePageContext();
    const request = ++appsRequest;
    otherRequest++;
    enrichmentRequest++;
    mutationRequest++;
    catalogInventoryVersion++;
    otherInventoryVersion++;
    const deviceType = device.device_type;
    catalogDeviceType = deviceType;
    appsLoading = true;
    appsErr = null;
    appsLoaded = false;
    apps = [];
    appStates = {};
    userInstalled = null;
    packageSafety = {};
    otherPackages = [];
    othersLoaded = false;
    othersLoading = false;
    othersErr = null;
    appMemory = {};
    appUsage = {};
    appStorage = {};
    bootPackages = null;
    bootReadError = false;
    recentBgMap = {};
    recentBgReady = false;
    recentBgError = false;
    bgLevelMap = {};
    appMeasures = idleMeasurements();
    if (appMutationInFlight) appActionBusy = null;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    let appsSucceeded = false;
    try {
      const list = await api.appListForDevice(deviceType);
      if (!pageContextIsCurrent(context) || request !== appsRequest) return;
      apps = list;
      const packages = list.map((a) => a.package);
      // Merge, never replace. "Everything else" writes into this same map from
      // its own async loader, and a whole-object assignment here would drop
      // every verdict that loader had already resolved — leaving those rows
      // with no entry at all, which renders as "Safety unavailable" with
      // nothing to say why, because there was no failure.
      packageSafety = {
        ...packageSafety,
        ...Object.fromEntries(packages.map((pkg) => [pkg, { status: "checking" }])),
      };
      const [stateResult, safetyResults, thirdParty] = await Promise.all([
        api.packageStates(context.serial, packages),
        Promise.allSettled(packages.map((pkg) => api.safetyInfo(pkg))),
        api.userInstalledPackages(context.serial).catch(() => null),
      ]);
      if (!pageContextIsCurrent(context) || request !== appsRequest) return;
      appStates = validatedPackageStates(packages, stateResult);
      userInstalled = thirdParty ? new Set(thirdParty) : null;
      statesUnreadAfterRun = false;
      keptPackages = getKeptPackages(hardwareId);
      catalogInventoryVersion++;
      const unavailableCount = packages.length - Object.keys(appStates).length;
      if (unavailableCount > 0) appsErr = `Couldn't read status for ${unavailableCount} app(s). Refresh before making changes.`;
      packageSafety = {
        ...packageSafety,
        ...Object.fromEntries(packages.map((pkg, index) => {
          const result = safetyResults[index];
          return result.status === "fulfilled"
            ? [pkg, { status: "ready", verdict: result.value } satisfies SafetyStatus]
            : [pkg, { status: "unavailable", reason: String(result.reason) } satisfies SafetyStatus];
        })),
      };
      appsLoaded = true;
      appsSucceeded = true;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== appsRequest) return;
      appsErr = `Couldn't load the app list: ${e}. Refresh to try again.`;
      appsLoaded = true;
    } finally {
      if (pageContextIsCurrent(context) && request === appsRequest) appsLoading = false;
    }
    if (appsSucceeded && pageContextIsCurrent(context) && request === appsRequest) {
      void loadOtherPackages();
      void loadAppMemory();
    }
  }

  /// Health's Refresh re-reads the last-used times too, since its suggestions
  /// depend on them. A failed read keeps the ones already shown.
  async function refreshUsage() {
    const context = capturePageContext();
    const request = enrichmentRequest;
    const [usage] = await Promise.allSettled([api.appUsageMap(context.serial)]);
    if (usage.status !== "fulfilled" || !pageContextIsCurrent(context) || request !== enrichmentRequest) return;
    appUsage = usage.value;
    appMeasures = { ...appMeasures, usage: settled(usage, Date.now()) };
  }

  /// Lazy RAM, last-used and storage annotations: one `dumpsys meminfo`, one
  /// `dumpsys usagestats` and one `dumpsys diskstats`, mapped onto the rows.
  /// Run after the list paints and never block it. Each read records when it
  /// landed or why it failed, so the detail panel can say "unavailable" rather
  /// than let an empty map read as zero.
  async function loadAppMemory() {
    const context = capturePageContext();
    const request = ++enrichmentRequest;
    appMeasures = loadingMeasurements();
    const [mem, usage, storage, boot, recent] = await Promise.allSettled([
      api.appMemoryMap(context.serial),
      api.appUsageMap(context.serial),
      api.appStorageMap(context.serial),
      api.bootPackages(context.serial),
      api.recentBackgroundPackages(context.serial),
    ]);
    if (!pageContextIsCurrent(context) || request !== enrichmentRequest) return;
    const at = Date.now();
    appMemory = mem.status === "fulfilled" ? mem.value : {};
    appUsage = usage.status === "fulfilled" ? usage.value : {};
    appStorage = storage.status === "fulfilled" ? storage.value : {};
    if (boot.status === "fulfilled" && Array.isArray(boot.value)) {
      bootPackages = new Set(boot.value.filter((p): p is string => typeof p === "string"));
      bootReadError = false;
    } else {
      bootPackages = null;
      bootReadError = true;
    }
    if (recent.status === "fulfilled" && Array.isArray(recent.value)) {
      const next: Record<string, RecentBackgroundApp> = {};
      for (const item of recent.value) {
        if (item && typeof item.package === "string" && typeof item.summary === "string") {
          next[item.package] = item;
        }
      }
      recentBgMap = next;
      recentBgReady = true;
      recentBgError = false;
    } else {
      recentBgMap = {};
      recentBgReady = false;
      recentBgError = true;
    }
    appMeasures = {
      memory: settled(mem, at),
      usage: settled(usage, at),
      storage: settled(storage, at),
    };
  }

  // Everything installed that isn't in the curated catalog — sideloaded apps
  // (SmartTube etc.) plus system internals. Loaded after the catalog so the
  // curated list paints first; failures here don't block the main list.
  async function loadOtherPackages() {
    const context = capturePageContext();
    const request = ++otherRequest;
    const runsAtStart = deviceRuns;
    mutationRequest++;
    otherInventoryVersion++;
    if (appMutationInFlight) appActionBusy = null;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    othersLoading = true;
    othersLoaded = false;
    othersErr = null;
    otherPackages = [];
    try {
      const list = await api.listOtherPackages(context.serial, catalogDeviceType);
      if (!pageContextIsCurrent(context) || request !== otherRequest) return;
      otherPackages = list;
      othersLoaded = true;
      if (runsAtStart === deviceRuns) othersStaleAfterRun = false;
      otherInventoryVersion++;
      const packages = list.map((entry) => entry.package);
      const next = { ...packageSafety };
      packages.forEach((pkg) => (next[pkg] = { status: "checking" }));
      packageSafety = next;
      const results = await Promise.allSettled(packages.map((pkg) => api.safetyInfo(pkg)));
      if (!pageContextIsCurrent(context) || request !== otherRequest) return;
      const resolved = { ...packageSafety };
      packages.forEach((pkg, index) => {
        const result = results[index];
        resolved[pkg] = result.status === "fulfilled"
          ? { status: "ready", verdict: result.value }
          : { status: "unavailable", reason: String(result.reason) };
      });
      packageSafety = resolved;
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== otherRequest) return;
      othersErr = `Couldn't load other installed apps: ${e}. Refresh to try again.`;
    } finally {
      if (pageContextIsCurrent(context) && request === otherRequest) othersLoading = false;
    }
  }

  function patchOtherState(pkg: string, enabled: boolean | "removed") {
    if (enabled === "removed") {
      otherPackages = otherPackages.filter((o) => o.package !== pkg);
    } else {
      otherPackages = otherPackages.map((o) => (o.package === pkg ? { ...o, enabled } : o));
    }
    otherInventoryVersion++;
  }

  function catalogStateIsCurrent(pkg: string, state: PackageState, version: number): boolean {
    return version === catalogInventoryVersion
      && apps.some((entry) => entry.package === pkg)
      && appStates[pkg] === state;
  }

  function otherStateIsCurrent(pkg: string, enabled: boolean, version: number): boolean {
    return version === otherInventoryVersion
      && othersLoaded
      && otherPackages.some((entry) => entry.package === pkg && entry.enabled === enabled);
  }

  async function disableOther(pkg: string) {
    await removeInstalledPackage("other", pkg, "disable");
  }

  async function enableOther(pkg: string) {
    if (appActionBusy || appMutationInFlight) return;
    const context = capturePageContext();
    const request = ++mutationRequest;
    const inventoryVersion = otherInventoryVersion;
    if (!otherStateIsCurrent(pkg, false, inventoryVersion)) {
      appActionMessage = `${pkg}: we couldn't read the current disabled state. Refresh to retry.`;
      return;
    }
    appMutationInFlight = true;
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.enablePackage(context.serial, pkg);
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !otherStateIsCurrent(pkg, false, inventoryVersion)) return;
      appActionMessage = `${pkg}: ${r.message.trim() || (r.ok ? "enabled" : "failed")}`;
      if (!r.ok) showAppActionError(`Enable ${pkg}`, r.message.trim() || "failed");
      if (r.ok) {
        appActionBusy = null;
        patchOtherState(pkg, true);
        invalidateDeviceCaches();
      } else {
        // Not-ok can still have landed (stock enabled, its setup helper not).
        invalidateDeviceCaches();
        void resyncAfterBulkChange();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !otherStateIsCurrent(pkg, false, inventoryVersion)) return;
      showAppActionError(`Enable ${pkg}`, e);
    } finally {
      appMutationInFlight = false;
      if (pageContextIsCurrent(context)
        && request === mutationRequest
        && otherStateIsCurrent(pkg, false, inventoryVersion)
        && appActionBusy === pkg) appActionBusy = null;
    }
  }

  async function uninstallOther(pkg: string) {
    await removeInstalledPackage("other", pkg, "uninstall");
  }

  // Real state per package — one batched backend call (pm list packages +
  // pm list packages -d in parallel) so we can show Enabled/Disabled/Missing.
  function validatedPackageStates(packages: string[], value: unknown): Record<string, PackageState> {
    const result: Record<string, PackageState> = {};
    if (!value || typeof value !== "object" || Array.isArray(value)) return result;
    const record = value as Record<string, unknown>;
    for (const pkg of packages) {
      const state = record[pkg];
      if (state === "enabled" || state === "disabled" || state === "missing") result[pkg] = state;
    }
    return result;
  }

  async function fetchAppStates(context: PageContext, packages: string[]): Promise<Record<string, PackageState>> {
    if (packages.length === 0) return {};
    return validatedPackageStates(packages, await api.packageStates(context.serial, packages));
  }

  /// Re-sync the App List's cached states after the Optimize wizard runs —
  /// it cached states before the run.
  function beginStatesResync(): number {
    appStatesResyncing = true;
    return ++appStatesResync;
  }

  function endStatesResync(token: number) {
    if (token === appStatesResync) appStatesResyncing = false;
  }

  async function resyncAppStates() {
    const context = capturePageContext();
    const request = ++appsRequest;
    noteDeviceRun();
    if (apps.length === 0) statesUnreadAfterRun = true;
    const resync = apps.length > 0 ? beginStatesResync() : null;
    optimizeRunActive = false;
    if (resync !== null) {
      try {
        const packages = apps.map((a) => a.package);
        const next = await fetchAppStates(context, packages);
        if (!pageContextIsCurrent(context) || request !== appsRequest) return;
        appStates = next;
        catalogInventoryVersion++;
        appsErr = Object.keys(next).length === packages.length
          ? null
          : "Couldn't read status for some apps. Refresh before making changes.";
      } catch (e) {
        if (!pageContextIsCurrent(context) || request !== appsRequest) return;
        appStates = {};
        appsErr = `Couldn't load the app list: ${e}. Refresh to try again.`;
      } finally {
        endStatesResync(resync);
      }
    }
    // The Optimize wizard can disable launchers and many packages — mark the
    // Launcher and Health caches stale so they reload fresh on next visit.
    invalidateDeviceCaches();
    // Rows from a CleanYourTV list are apps outside the catalog, so a run can
    // change Everything else too: read it again, superseding a read still in
    // flight, rather than offer stale actions.
    if (othersLoaded || othersLoading) void loadOtherPackages();
  }

  type RemovalSource = "catalog" | "other";
  type RemovalAction = "disable" | "uninstall";

  function removalSourceIsCurrent(source: RemovalSource, pkg: string, version: number): boolean {
    if (source === "catalog") {
      return version === catalogInventoryVersion
        && apps.some((entry) => entry.package === pkg)
        && (appStates[pkg] === "enabled" || appStates[pkg] === "disabled");
    }
    return version === otherInventoryVersion
      && othersLoaded
      && otherPackages.some((entry) => entry.package === pkg);
  }

  function removalName(source: RemovalSource, pkg: string): string {
    return source === "catalog"
      ? apps.find((entry) => entry.package === pkg)?.name ?? pkg
      : otherPackages.find((entry) => entry.package === pkg)?.name ?? pkg;
  }

  async function readRemovalEvidence(context: PageContext, pkg: string): Promise<{ state: PackageState; safety: Safety }> {
    const [rawStates, safety] = await Promise.all([
      api.packageStates(context.serial, [pkg]),
      api.safetyInfo(pkg),
    ]);
    const state = validatedPackageStates([pkg], rawStates)[pkg];
    if (state !== "enabled" && state !== "disabled") {
      throw new Error("Couldn't verify whether this app is installed");
    }
    return { state, safety };
  }

  async function removeInstalledPackage(source: RemovalSource, pkg: string, action: RemovalAction) {
    if (appActionBusy || appMutationInFlight) return;
    const displayedSafety = packageSafety[pkg];
    if (displayedSafety?.status !== "ready") {
      appActionMessage = `${pkg}: safety unavailable. Refresh before ${action}.`;
      return;
    }
    if (isBlocked(displayedSafety.verdict)) {
      appActionMessage = `${pkg}: protected — ${displayedSafety.verdict.reason}`;
      return;
    }
    const context = capturePageContext();
    const request = ++mutationRequest;
    const inventoryVersion = source === "catalog" ? catalogInventoryVersion : otherInventoryVersion;
    if (!removalSourceIsCurrent(source, pkg, inventoryVersion)) {
      appActionMessage = `${pkg}: we couldn't read the current package list. Refresh to retry.`;
      return;
    }
    const name = removalName(source, pkg);
    appMutationInFlight = true;
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const before = await readRemovalEvidence(context, pkg);
      if (!pageContextIsCurrent(context)
        || request !== mutationRequest
        || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
      if (isBlocked(before.safety)) {
        appActionMessage = `${pkg}: protected — ${before.safety.reason}`;
        return;
      }
      if (before.safety.kind !== displayedSafety.verdict.kind
        || before.safety.reason !== displayedSafety.verdict.reason) {
        appActionMessage = `${pkg}: safety changed. Refresh and review before ${action}.`;
        return;
      }
      // A sideload the store cannot give back: offer the backup before the
      // uninstall, while there is still something to back up.
      const sideload = action === "uninstall" ? sideloadSource(pkg) : null;
      if (sideload && await confirmAction(
        `Back up ${name}'s APK before uninstalling it?\n\n• Not on the Play Store: to get it back you would reinstall it from ${sideload.url}.\n• A backup keeps this exact version.\n\nOK: choose a folder and back it up first.\nCancel: continue without a backup.`,
      )) {
        const folder = await openDialog({ directory: true, title: `Choose a folder for the ${name} APK backup` });
        if (!folder) {
          appActionMessage = `${pkg}: backup cancelled — nothing was uninstalled.`;
          return;
        }
        const backup = await api.backupApk(context.serial, pkg, folder as string);
        if (!pageContextIsCurrent(context)
          || request !== mutationRequest
          || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
        if (!backup.ok) {
          appActionMessage = `${pkg}: backup failed, so nothing was uninstalled — ${backup.message}`;
          return;
        }
      }
      const entry = apps.find((a) => a.package === pkg) ?? null;
      const approved = await confirmAction(
        removalConfirmation(action, pkg, name, before.safety, entry, destructiveWarning(device?.support), recCtx),
      );
      if (!approved
        || !pageContextIsCurrent(context)
        || request !== mutationRequest
        || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
      const after = await readRemovalEvidence(context, pkg);
      if (!pageContextIsCurrent(context)
        || request !== mutationRequest
        || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
      if (isBlocked(after.safety)
        || after.safety.kind !== before.safety.kind
        || after.safety.reason !== before.safety.reason) {
        appActionMessage = `${pkg}: safety changed after confirmation. No action was taken; refresh and review again.`;
        return;
      }
      const result = action === "disable"
        ? await api.disablePackage(context.serial, pkg)
        : await api.uninstallPackage(context.serial, pkg);
      if (!pageContextIsCurrent(context)
        || request !== mutationRequest
        || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
      appActionMessage = `${pkg}: ${result.message.trim() || (result.ok ? action === "disable" ? "disabled" : "uninstalled" : "failed")}`;
      // A not-ok result can still have landed (stock disabled but its setup
      // helper left on), so re-read the device rather than guess.
      if (!result.ok) {
        if (result.partial) {
          appActionMessage = result.message.trim();
          appActionWarning = {
            heading: `${action === "disable" ? "Disabled" : "Uninstalled"} ${name}, with a warning`,
            message: appActionMessage,
          };
        } else {
          showAppActionError(`${action === "disable" ? "Disable" : "Uninstall"} ${name}`, result.message.trim() || "failed");
        }
        invalidateDeviceCaches();
        void resyncAfterBulkChange();
        return;
      }
      appActionBusy = null;
      if (source === "catalog") setCatalogState(pkg, action === "disable" ? "disabled" : "missing");
      else patchOtherState(pkg, action === "disable" ? false : "removed");
      invalidateDeviceCaches();
    } catch (e) {
      if (!pageContextIsCurrent(context)
        || request !== mutationRequest
        || !removalSourceIsCurrent(source, pkg, inventoryVersion)) return;
      showAppActionError(
        `${action === "disable" ? "Disable" : "Uninstall"} ${name}`,
        e,
        `${pkg}: refresh to retry; nothing was removed without a current reading.`,
      );
    } finally {
      appMutationInFlight = false;
      if (pageContextIsCurrent(context)
        && request === mutationRequest
        && removalSourceIsCurrent(source, pkg, inventoryVersion)
        && appActionBusy === pkg) appActionBusy = null;
    }
  }

  /// Record a curated app's new on-device state and keep the two tabs in
  /// parity: the Optimize plan baked in the old installed/disabled sets, so drop
  /// it — it reloads fresh next time the Optimize tab is opened.
  function setCatalogState(pkg: string, state: "enabled" | "disabled" | "missing") {
    endOptimizeRun(false);
    appStates[pkg] = state;
    catalogInventoryVersion++;
    optimizeResetToken++;
  }

  async function disableApp(pkg: string) {
    await removeInstalledPackage("catalog", pkg, "disable");
  }

  async function enableApp(pkg: string) {
    if (appActionBusy || appMutationInFlight) return;
    const context = capturePageContext();
    const request = ++mutationRequest;
    const inventoryVersion = catalogInventoryVersion;
    if (!catalogStateIsCurrent(pkg, "disabled", inventoryVersion)) {
      appActionMessage = `${pkg}: we couldn't read the current disabled state. Refresh to retry.`;
      return;
    }
    appMutationInFlight = true;
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.enablePackage(context.serial, pkg);
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !catalogStateIsCurrent(pkg, "disabled", inventoryVersion)) return;
      appActionMessage = `${pkg}: ${r.message.trim()}`;
      if (!r.ok) showAppActionError(`Enable ${pkg}`, r.message.trim() || "failed");
      if (r.ok) {
        appActionBusy = null;
        setCatalogState(pkg, "enabled");
        invalidateDeviceCaches();
      } else {
        // Not-ok can still have landed (stock enabled, its setup helper not).
        invalidateDeviceCaches();
        void resyncAfterBulkChange();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !catalogStateIsCurrent(pkg, "disabled", inventoryVersion)) return;
      showAppActionError(`Enable ${pkg}`, e);
    } finally {
      appMutationInFlight = false;
      if (pageContextIsCurrent(context)
        && request === mutationRequest
        && catalogStateIsCurrent(pkg, "disabled", inventoryVersion)
        && appActionBusy === pkg) appActionBusy = null;
    }
  }

  async function uninstallApp(pkg: string) {
    await removeInstalledPackage("catalog", pkg, "uninstall");
  }

  // Best-effort system-app re-install via `cmd package install-existing` —
  // works only for apps still present on /system. For third-party uninstalls
  // we route through the Play Store instead.
  async function reinstallApp(pkg: string) {
    if (appActionBusy || appMutationInFlight) return;
    const context = capturePageContext();
    const request = ++mutationRequest;
    const inventoryVersion = catalogInventoryVersion;
    if (!catalogStateIsCurrent(pkg, "missing", inventoryVersion)) {
      appActionMessage = `${pkg}: couldn't verify whether this app is missing. Refresh to try again.`;
      return;
    }
    appMutationInFlight = true;
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.reinstallExisting(context.serial, pkg);
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !catalogStateIsCurrent(pkg, "missing", inventoryVersion)) return;
      appActionMessage = `${pkg}: ${r.message.trim()}`;
      if (r.ok) {
        appActionBusy = null;
        setCatalogState(pkg, "enabled");
        invalidateDeviceCaches();
      } else {
        // Not-ok is read from pm's output, not from the device, so re-read
        // rather than assume nothing changed.
        invalidateDeviceCaches();
        void resyncAfterBulkChange();
      }
    } catch (e) {
      if (!pageContextIsCurrent(context) || request !== mutationRequest || !catalogStateIsCurrent(pkg, "missing", inventoryVersion)) return;
      appActionMessage = `${pkg}: ${e}`;
    } finally {
      appMutationInFlight = false;
      if (pageContextIsCurrent(context)
        && request === mutationRequest
        && catalogStateIsCurrent(pkg, "missing", inventoryVersion)
        && appActionBusy === pkg) appActionBusy = null;
    }
  }

  /// What Health's Suggestion column says for one memory row. An installed
  /// catalog app gets exactly the App List's recommendation — same function,
  /// same inputs — so the two screens cannot disagree. Another installed
  /// package gets its verdict. A name no installed package carries is a
  /// process, and a process is not something you remove.
  type MemorySuggestion =
    | { kind: "recommendation"; rec: Recommendation }
    | { kind: "verdict"; status: SafetyStatus | undefined }
    | { kind: "process"; status: SafetyStatus | undefined };

  function memorySuggestion(m: MemoryEntry): MemorySuggestion {
    const pkg = confirmedPackage(m, memoryConfirmed);
    if (pkg === null) return { kind: "process", status: memorySafety[m.process] };
    // Until the catalog lands we cannot tell a catalog app from any other
    // package, and a verdict that flips to a recommendation a second later
    // is a column that cannot be trusted at a glance.
    if (!appsLoaded) return { kind: "verdict", status: { status: "checking" } };
    const entry = apps.find((a) => a.package === pkg);
    if (entry) {
      return {
        kind: "recommendation",
        rec: recommendation(entry, appStates[pkg] ?? null, packageSafety[pkg], installSource(pkg, userInstalled), {
          ...recCtx,
          inUse: !isStaleUsage(appUsage[pkg]),
        }),
      };
    }
    return { kind: "verdict", status: memorySafety[m.process] };
  }

  /// Open the App List on exactly this package.
  function openInAppList(pkg: string) {
    appSearch = pkg;
    packageStateFilter = "all";
    appActivityFilter = "all";
    hideNotInstalled = false;
    hideDecided = false;
    showSystemOthers = true;
    expandedSafety = pkg;
    activeTab = "apps";
  }

  function applyRecommendation(pkg: string, action: "disable" | "uninstall") {
    if (action === "disable") return disableApp(pkg);
    return uninstallApp(pkg);
  }

  async function backupApkFor(pkg: string) {
    const folder = await openDialog({ directory: true, title: "Choose a folder for the APK backup" });
    if (!folder) return;
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.backupApk(serial, pkg, folder as string);
      appActionMessage = r.message;
    } catch (e) {
      appActionMessage = `${pkg}: ${e}`;
    } finally {
      appActionBusy = null;
    }
  }

  async function startClone(pkg: string) {
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const all = await api.listDevices();
      cloneTargets = all.filter((d) => d.status === "device" && d.serial !== serial);
    } catch (e) {
      appActionMessage = String(e);
      return;
    }
    if (cloneTargets.length === 0) {
      appActionMessage = "No other connected device to copy to — connect the target device first.";
      return;
    }
    clonePkg = pkg;
  }

  async function cloneTo(target: Device) {
    if (!clonePkg) return;
    const pkg = clonePkg;
    if (cloneBusy) return;
    const context = capturePageContext();
    if (
      !(await confirmAction(
        `Copy ${pkg} to ${target.name} (${target.serial})?\n\n• App data does not transfer.\n• DRM or licensed apps may refuse to run. Install paid apps from the Play Store instead.`,
      ))
      || cloneBusy
      || clonePkg !== pkg
      || !pageContextIsCurrent(context)
    )
      return;
    cloneBusy = true;
    appActionBusy = pkg;
    appActionMessage = `Copying ${pkg} to ${target.serial}… (this pulls the APK and can take a minute)`;
    try {
      const r = await api.cloneApp(context.serial, target.serial, pkg);
      if (!pageContextIsCurrent(context)) return;
      appActionMessage = r.hint ? `${r.message}\n→ ${r.hint}` : r.message;
      if (r.ok) clonePkg = null;
    } catch (e) {
      if (pageContextIsCurrent(context)) appActionMessage = String(e);
    } finally {
      cloneBusy = false;
      if (pageContextIsCurrent(context)) appActionBusy = null;
    }
  }

  async function openInPlayStore(pkg: string) {
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.openPlayStore(serial, pkg);
      appActionMessage = r.ok
        ? `Opened Play Store on device for ${pkg} — confirm install on the TV.`
        : `${pkg}: ${r.message.trim()}`;
    } catch (e) {
      appActionMessage = `${pkg}: ${e}`;
    } finally {
      appActionBusy = null;
    }
  }

  async function openAppDetailsOnTv(pkg: string) {
    appActionBusy = pkg;
    appActionMessage = "";
    appActionError = null; appActionWarning = null;
    try {
      const r = await api.openAppDetails(serial, pkg);
      appActionMessage = r.ok
        ? r.message
        : `${pkg}: ${r.message.trim()}`;
    } catch (e) {
      appActionMessage = `${pkg}: ${e}`;
    } finally {
      appActionBusy = null;
    }
  }

  const ISSUES_URL = "https://github.com/bryanroscoe/shield_optimizer/issues/new";

  /// The launcher-request form, with the package prefilled when the Advanced
  /// picker holds an app the list doesn't know as a launcher.
  function launcherRequestUrl(): string {
    const url = new URL(ISSUES_URL);
    url.searchParams.set("template", "launcher_request.yml");
    const picked = homePickerPackages.find((p) => p.package === homePickerChoice);
    if (picked && !launchers.some((l) => l.entry.package === picked.package)) {
      url.searchParams.set("package", picked.package);
      if (picked.name) url.searchParams.set("launcher-name", picked.name);
    }
    return url.toString();
  }

  /// Open a page in the desktop browser. Nothing is downloaded or installed —
  /// the launcher catalog's "Get" links and the issue tracker both land here.
  async function openInBrowser(url: string) {
    try {
      await openUrl(url);
    } catch (e) {
      launcherActionMessage = `Couldn't open ${url}: ${e}`;
    }
  }

  /// The host a launcher's extra source page is labelled with, or null when
  /// the catalog value isn't an https page (no button is offered for it).
  function sourcePageHost(url: string): string | null {
    try {
      const parsed = new URL(url);
      return parsed.protocol === "https:" ? parsed.host.replace(/^www\./, "") || null : null;
    } catch {
      return null;
    }
  }

  async function installLauncherFromStore(pkg: string) {
    launcherSetResult = null;
    launcherActionBusy = pkg;
    launcherActionMessage = "";
    stopStorePoll();
    storeOpened = null;
    try {
      const r = await api.openPlayStore(serial, pkg);
      if (r.ok) {
        storeOpened = { pkg, name: launchers.find((l) => l.entry.package === pkg)?.entry.name ?? pkg };
        startStorePoll(pkg);
      } else {
        launcherActionMessage = `${pkg}: ${r.message.trim()}`;
      }
    } catch (e) {
      launcherActionMessage = String(e);
    } finally {
      launcherActionBusy = null;
    }
  }

  function stopStorePoll() {
    if (storePollTimer) clearInterval(storePollTimer);
    storePollTimer = null;
  }

  /// The install happens on the TV, out of our sight, so look again every 5 s
  /// for a minute and stop as soon as the app shows up.
  function startStorePoll(pkg: string) {
    const deadline = Date.now() + 60_000;
    storePollTimer = setInterval(async () => {
      if (Date.now() > deadline) return stopStorePoll();
      if (launcherLoading || launcherActionBusy !== null) return;
      await loadLauncher();
      if (launchers.some((l) => l.entry.package === pkg && l.installed)) {
        stopStorePoll();
        storeOpened = null;
        launcherActionMessage = `${launchers.find((l) => l.entry.package === pkg)?.entry.name ?? pkg} is installed.`;
      }
    }, 5_000);
  }

  async function loadHomePicker() {
    if (homePickerLoading || homePickerPackages.length > 0) return;
    const context = capturePageContext();
    homePickerLoading = true;
    homePickerErr = null;
    try {
      const list = await api.listInstalledPackages(context.serial);
      if (!pageContextIsCurrent(context)) return;
      const unique = new Map(list.map((p) => [p.package, p]));
      homePickerPackages = [...unique.values()].sort((a, b) =>
        (a.name ?? a.package).localeCompare(b.name ?? b.package),
      );
    } catch (e) {
      if (pageContextIsCurrent(context)) homePickerErr = String(e);
    } finally {
      if (pageContextIsCurrent(context)) homePickerLoading = false;
    }
  }

  /// Last `set_home_any` said the stock launcher is what's in the way.
  let stockHoldsHomeFor = $state<string | null>(null);

  async function setHomeFromPicker() {
    if (homePickerBusy !== null) return;
    launcherSetResult = null;
    const pkg = homePickerChoice;
    if (!pkg) return;
    const context = capturePageContext();
    homePickerBusy = "set";
    homePickerMessage = "";
    stockConfirmOpen = false;
    try {
      const r = await api.setHomeAny(context.serial, pkg, homePickerActivity.trim() || null);
      if (!pageContextIsCurrent(context)) return;
      homePickerOk = r.ok;
      homePickerMessage = r.message;
      stockHoldsHomeFor = r.stock_holds_home ? pkg : null;
      launcherDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
      await loadLauncher();
      if (!pageContextIsCurrent(context)) return;
      invalidateDeviceCaches();
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      homePickerOk = false;
      homePickerMessage = String(e);
    } finally {
      if (pageContextIsCurrent(context)) homePickerBusy = null;
    }
  }

  async function disableStockFromPicker(saveFirst: boolean) {
    if (homePickerBusy !== null) return;
    launcherSetResult = null;
    const pkg = homePickerChoice;
    if (!pkg) return;
    const context = capturePageContext();
    stockConfirmOpen = false;
    if (saveFirst) {
      // Hold the picker while naming and saving, so the takeover can't be
      // started a second time from the confirm it just closed.
      homePickerBusy = "save";
      // Read this save's own outcome: a cancelled name dialog leaves an
      // earlier save's "Saved" message in place.
      const saved = await saveSnapshot();
      if (!pageContextIsCurrent(context)) return;
      if (saved.kind !== "saved") {
        homePickerBusy = null;
        homePickerOk = false;
        homePickerMessage = "The snapshot wasn't saved, so the stock launcher wasn't changed.";
        return;
      }
    }
    homePickerBusy = "stock";
    homePickerMessage = "";
    try {
      const expectWraithOff = takeoverTurnsOffSetupHelper;
      const r = await api.disableStockLauncher(context.serial, pkg);
      if (!pageContextIsCurrent(context)) return;
      // A successful takeover carries `last_error` only as a follow-up note,
      // such as a setup helper it had to leave on.
      const wraithNote = r.last_error
        ? ` ${r.last_error}`
        : expectWraithOff
          ? " Google TV's setup helper (Setup Wraith) was disabled too."
          : "";
      homePickerOk = r.ok;
      homePickerMessage = r.ok
        ? `The stock launcher is disabled and ${pkg} is now Home.${wraithNote} Re-enable the stock launcher from the list above anytime.`
        : (r.last_error ?? "The stock launcher wasn't changed.");
      launcherDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
      stockHoldsHomeFor = null;
      await loadLauncher();
      if (!pageContextIsCurrent(context)) return;
      invalidateDeviceCaches();
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      homePickerOk = false;
      homePickerMessage = String(e);
    } finally {
      if (pageContextIsCurrent(context)) homePickerBusy = null;
    }
  }

  async function enableLauncher(pkg: string) {
    launcherSetResult = null;
    const name = launchers.find((l) => l.entry.package === pkg)?.entry.name ?? pkg;
    const prevDefault = currentLauncher?.package ?? null;
    const prevName = prevDefault
      ? (launchers.find((l) => l.entry.package === prevDefault)?.entry.name ?? prevDefault)
      : null;
    launcherActionBusy = pkg;
    launcherActionMessage = "";
    launcherProgress = "Enabling this launcher";
    try {
      const r = await api.enablePackage(serial, pkg);
      if (!r.ok) {
        launcherActionMessage = `Couldn't fully enable ${name}: ${r.message.trim() || "failed"}`;
        // Not-ok can still have landed (stock enabled, its setup helper not).
        await loadLauncher();
        invalidateDeviceCaches();
        return;
      }
      // Re-enabling a stock launcher undoes its takeover, which also turned
      // off the setup helpers it is paired with (#122).
      const pairedOff = (launchers.find((l) => l.entry.package === pkg && l.stock)?.entry.disable_with ?? []).filter(
        (h) => launchers.some((l) => l.entry.package === h && l.installed && !l.enabled),
      );
      const helperFailures: string[] = [];
      for (const helper of pairedOff) {
        launcherProgress = "Re-enabling Google TV's setup helper";
        const hr = await api.enablePackage(serial, helper);
        if (!hr.ok) helperFailures.push(`${helper}: ${hr.message.trim() || "failed"}`);
      }
      refreshMeasurements();
      launcherProgress = "Refreshing the launcher list";
      await loadLauncher();
      // Android clears its preferred-HOME record when a launcher package's
      // state changes, so a freshly re-enabled launcher (especially stock)
      // can steal the active-launcher slot. Enabling ≠ switching — put the
      // user's previous default back.
      if (prevDefault && prevDefault !== pkg && currentLauncher?.package === pkg) {
        launcherProgress = `Restoring ${prevName} as default`;
        const back = await api.setDefaultLauncher(serial, prevDefault);
        await loadLauncher();
        launcherActionMessage = back.ok
          ? `Enabled ${name}.\nAndroid made it the active launcher, so ${prevName} was set as your default again.`
          : back.stock_takeover_available
            ? `Enabled ${name}.\nIt also took over Home, and this TV can't hand Home back without disabling it again. Use "Set as default" on ${prevName} if you want it back.`
            : `Enabled ${name}.\nAndroid made it the active launcher, and setting ${prevName} back failed` +
              `${back.last_error ? `: ${back.last_error}` : ""}. Use "Set as default" on your preferred launcher.`;
      } else {
        launcherActionMessage = `${name} enabled.`;
      }
      if (helperFailures.length > 0) {
        launcherActionMessage += `\nCouldn't re-enable Google TV's setup helper (${helperFailures.join("; ")}). Use Re-enable Setup Wraith to retry.`;
      }
      // A launcher's enabled state changed — the Health tab's report is now stale.
      invalidateDeviceCaches();
    } catch (e) {
      launcherActionMessage = String(e);
    } finally {
      launcherActionBusy = null;
      launcherProgress = "";
    }
  }

  async function installFireOsLauncherApk(entry: LauncherStatus["entry"]) {
    const context = capturePageContext();
    launcherSetResult = null;
    launcherActionMessage = "";
    launcherDiagnostics = [];
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: "Android Package", extensions: ["apk"] }],
      title: `Select official ${entry.name} APK`,
    });
    if (!picked || typeof picked !== "string" || !pageContextIsCurrent(context)) return;

    launcherActionBusy = entry.package;
    launcherProgress = "Verifying APK signature and installing";
    try {
      const r = await api.installVerifiedLauncherApk(context.serial, entry.package, picked);
      if (!pageContextIsCurrent(context)) return;
      if (r.ok) {
        launcherSetResult = {
          package: entry.package,
          message: `${entry.name} verified and installed. Use Turn on when you're ready to turn on its accessibility service.`,
        };
        await loadLauncher();
        invalidateDeviceCaches();
      } else {
        launcherSetResult = {
          package: entry.package,
          message: r.hint ? `${r.hint} (${r.message})` : r.message,
        };
      }
    } catch (e) {
      if (pageContextIsCurrent(context)) {
        launcherSetResult = { package: entry.package, message: String(e) };
      }
    } finally {
      if (pageContextIsCurrent(context)) {
        launcherActionBusy = null;
        launcherProgress = "";
      }
    }
  }

  async function enableFireOsLauncher(entry: LauncherStatus["entry"]) {
    const context = capturePageContext();
    const tierWarning = destructiveWarning(device?.support);
    const question =
      `Turn on ${entry.name}'s accessibility service on this Fire TV?\n\n` +
      `An accessibility service can see what's on the TV screen and respond to your remote's buttons. ${entry.name} uses it so it may open whenever Amazon's home screen appears. Amazon's launcher stays enabled and untouched.\n\n` +
      `Turn this off here anytime.`;
    if (
      !(await confirmAction(tierWarning ? `${question}\n\n${tierWarning}` : question)) ||
      !pageContextIsCurrent(context)
    ) {
      return;
    }

    launcherActionBusy = entry.package;
    launcherSetResult = null;
    launcherActionMessage = "";
    launcherDiagnostics = [];
    launcherDiagnosticsCopied = false;
    launcherProgress = "Enabling accessibility service";
    try {
      const r = await api.enableFireOsLauncher(context.serial, entry.package);
      if (!pageContextIsCurrent(context)) return;
      launcherSetResult = { package: entry.package, message: r.message };
      launcherDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
      await loadLauncher();
      invalidateDeviceCaches();
    } catch (e) {
      if (pageContextIsCurrent(context)) {
        launcherSetResult = { package: entry.package, message: String(e) };
      }
    } finally {
      if (pageContextIsCurrent(context)) {
        launcherActionBusy = null;
        launcherProgress = "";
      }
    }
  }

  async function turnOffFireOsLauncher(entry: LauncherStatus["entry"]) {
    const context = capturePageContext();
    launcherActionBusy = entry.package;
    launcherSetResult = null;
    launcherActionMessage = "";
    launcherDiagnostics = [];
    launcherDiagnosticsCopied = false;
    launcherProgress = "Turning off accessibility service";
    try {
      const r = await api.disableFireOsLauncher(context.serial, entry.package);
      if (!pageContextIsCurrent(context)) return;
      launcherSetResult = { package: entry.package, message: r.message };
      launcherDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
      await loadLauncher();
      invalidateDeviceCaches();
    } catch (e) {
      if (pageContextIsCurrent(context)) {
        launcherSetResult = { package: entry.package, message: String(e) };
      }
    } finally {
      if (pageContextIsCurrent(context)) {
        launcherActionBusy = null;
        launcherProgress = "";
      }
    }
  }

  /// Google TV's setup helper (Setup Wraith), whenever it is installed. A
  /// disabled one no longer answers the HOME query, so the backend reads it
  /// from the package lists and it stays a row either way.
  const setupHelper = $derived(launchers.find((l) => l.setup_helper && l.installed) ?? null);
  const stockEnabled = $derived(launchers.some((l) => l.stock && l.enabled));
  /// "off": disabled. "on": enabled, with something else holding or able to
  /// hold Home. "risk": enabled while stock is off. The role can still name a
  /// custom launcher while the helper's higher priority wins Home, so the
  /// role-derived current launcher does not clear it.
  const setupHelperState = $derived<"off" | "on" | "risk" | null>(
    !setupHelper
      ? null
      : !setupHelper.enabled
        ? "off"
        : stockEnabled
          ? "on"
          : "risk",
  );
  /// A takeover will also turn the setup helper off: it is enabled and an
  /// enabled stock launcher names it in the catalog.
  const takeoverTurnsOffSetupHelper = $derived(
    !!setupHelper?.enabled &&
      launchers.some(
        (l) => l.stock && l.enabled && (l.entry.disable_with ?? []).includes(setupHelper.entry.package),
      ),
  );

  async function turnOffSetupHelper() {
    launcherSetResult = null;
    const row = setupHelper;
    if (!row) return;
    const pkg = row.entry.package;
    launcherActionBusy = pkg;
    launcherActionMessage = "";
    launcherProgress = "Disabling Google TV's setup helper";
    try {
      const r = await api.disableSetupHelper(serial, pkg);
      launcherActionMessage = r.ok
        ? "Setup Wraith is disabled. Press Home on the TV to confirm your launcher opens."
        : `Couldn't disable Setup Wraith: ${r.message.trim() || "failed"}`;
      await loadLauncher();
      invalidateDeviceCaches();
    } catch (e) {
      launcherActionMessage = String(e);
    } finally {
      launcherActionBusy = null;
      launcherProgress = "";
    }
  }

  async function disableLauncher(pkg: string) {
    launcherSetResult = null;
    const row = launchers.find((l) => l.entry.package === pkg);
    if (row?.stock && stockDisableBlocked) {
      launcherActionMessage = STOCK_DISABLE_BLOCKED;
      return;
    }
    const name = row?.entry.name ?? pkg;
    const advice = row?.other
      ? "\n\nSave a snapshot first (Snapshot tab) to record today's setup."
      : "";
    // Setup Wraith is Google TV's setup wizard. Custom-launcher guides do
    // disable it, but it is also where Home lands when no launcher is left,
    // and it runs first-time setup after a factory reset.
    const question = row?.setup_helper
      ? `Disable Setup Wraith?\n\nAndroid TV needs it for first-time setup. Re-enable it here before a factory reset.`
      : `Disable ${name}?\n\nYou can't use it as Home until you re-enable it.${advice}`;
    const tierWarning = destructiveWarning(device?.support);
    if (launcherActionBusy !== null) return;
    const context = capturePageContext();
    if (!(await confirmAction(tierWarning ? `${question}\n\n${tierWarning}` : question))
      || launcherActionBusy !== null
      || !pageContextIsCurrent(context)) return;
    launcherActionBusy = pkg;
    launcherActionMessage = "";
    launcherProgress = "Disabling this launcher";
    try {
      const r = await api.disableLauncher(context.serial, pkg);
      if (r.ok) {
        launcherProgress = "Refreshing the launcher list";
        await loadLauncher();
        invalidateDeviceCaches();
        launcherActionMessage = `${name} disabled.`;
      } else {
        launcherActionMessage = `Couldn't fully disable ${name}: ${r.message.trim() || "failed"}`;
        // Not-ok can still have landed (stock disabled, its setup helper left on).
        await loadLauncher();
        invalidateDeviceCaches();
      }
    } catch (e) {
      launcherActionMessage = String(e);
    } finally {
      launcherActionBusy = null;
      launcherProgress = "";
    }
  }

  async function copyLauncherDiagnostics() {
    const report = launcherDiagnostics.join("\n");
    try {
      await navigator.clipboard.writeText(report);
      launcherDiagnosticsCopied = true;
    } catch {
      // Clipboard can be refused; show the text so it can still be selected.
      launcherActionMessage = report;
    }
  }

  async function setDefaultLauncher(pkg: string) {
    if (launcherActionBusy !== null) return;
    const context = capturePageContext();
    const name = launchers.find((l) => l.entry.package === pkg)?.entry.name ?? pkg;
    launcherActionBusy = pkg;
    launcherActionMessage = "";
    launcherSetResult = null;
    launcherDiagnostics = [];
    launcherDiagnosticsCopied = false;
    launcherProgress = "Setting the Home app";
    // The backend works through several strategies (enable → role → set-home-
    // activity → verify) that can take a few seconds; narrate each step so the
    // user knows it's working rather than hung.
    const onProgress = new Channel<string>();
    onProgress.onmessage = (step) => {
      if (pageContextIsCurrent(context) && launcherActionBusy === pkg) launcherProgress = step;
    };
    try {
      let r = await api.setDefaultLauncher(context.serial, pkg, false, onProgress);
      if (!pageContextIsCurrent(context)) return;
      if (!r.ok && r.stock_takeover_available) {
        // The only working method on this build disables the stock launcher.
        // Never do that silently — ask, then retry with the opt-in flag.
        launcherProgress = "";
        const proceed = await confirmAction(
          [
            `Disable the stock launcher and switch to ${name}?`,
            r.last_error ?? "This TV ignores the standard launcher-switch commands.",
            "Re-enable the stock launcher from this list anytime.",
            destructiveWarning(device?.support) ?? "",
          ].filter(Boolean).join("\n\n"),
        );
        if (proceed && pageContextIsCurrent(context)) r = await api.setDefaultLauncher(context.serial, pkg, true, onProgress);
      }
      if (!pageContextIsCurrent(context)) return;
      let message: string;
      if (r.ok) {
        message =
          r.strategy === "disable_stock_takeover"
            ? `${name} is now your Home app.\nThe stock launcher was disabled to hand over Home. Re-enable it from this list anytime.`
            : `${name} is now your Home app.`;
        // A successful switch only carries `last_error` as a follow-up note
        // (e.g. the setup helper couldn't be re-enabled).
        if (r.last_error) message += `\n${r.last_error}`;
      } else {
        // Backend messages are full sentences (including the "device accepted
        // the change — press Home" case) — render them verbatim rather than
        // prefixing "Failed:".
        message =
          r.last_error ?? `Android didn't confirm ${name} as the Home app, so it may not have changed.`;
        // Only on failure: this is the record a reporter can paste back, and
        // it is the only thing that distinguishes "the device refused the
        // command" from "the device accepted it and ignored it".
        launcherDiagnostics = r.diagnostics ?? [];
      }
      // Always re-read state: the switch can land a beat after the backend's
      // own poll window, and the takeover path flips enabled/disabled badges —
      // so the list should redraw without the user hitting Refresh. This reload
      // is itself a few ADB queries, so keep the row's status line alive for it
      // rather than leaving the spinner frozen on the last backend step.
      if (launcherActionBusy === pkg) launcherProgress = "Refreshing the launcher list";
      launcherSetResult = { package: pkg, message };
      const refreshed = await loadLauncher();
      if (!pageContextIsCurrent(context)) return;
      if (!refreshed) {
        launcherSetResult = { package: pkg, message: `${message}\nLauncher status could not be refreshed; the displayed state may be stale. ${launcherErr ?? "Refresh to retry."}` };
      }
      // The takeover may have disabled stock; either way launcher state changed,
      // so the Health tab's report is stale.
      invalidateDeviceCaches();
    } catch (e) {
      if (pageContextIsCurrent(context)) {
        launcherSetResult = { package: pkg, message: `Couldn't confirm whether ${name} is now the Home app: ${e}. Refresh the launcher list to check.` };
      }
    } finally {
      if (pageContextIsCurrent(context)) {
        launcherActionBusy = null;
        launcherProgress = "";
      }
    }
  }

  function snapTimestamp(iso: string): string {
    return iso.replace("T", " ").replace("Z", " UTC");
  }

  async function loadSnapshots() {
    snapshotsErr = null;
    try {
      snapshots = await api.listSnapshots();
    } catch (e) {
      snapshotsErr = String(e);
    } finally {
      snapshotsLoaded = true;
    }
  }

  async function saveSnapshot(): Promise<SnapshotSaveOutcome> {
    if (!device) return { kind: "busy", message: "Not saved: the TV isn't connected." };
    if (saveBusy) return { kind: "busy", message: "Not saved: another snapshot is still being saved." };
    if (snapshotDeletePath) return { kind: "busy", message: "Not saved: a snapshot is being deleted. Try again when it finishes." };
    if (snapshotNameRequest) return { kind: "busy", message: "Not saved: the snapshot name dialog is already open." };
    const context = capturePageContext();
    const answer = await askSnapshotName();
    // Cancel means no snapshot, not one without a name.
    if (answer === null || !pageContextIsCurrent(context)) return { kind: "cancelled", message: "" };
    if (!device) return { kind: "busy", message: "Not saved: the TV isn't connected." };
    if (saveBusy) return { kind: "busy", message: "Not saved: another snapshot is still being saved." };
    if (snapshotDeletePath) return { kind: "busy", message: "Not saved: a snapshot is being deleted. Try again when it finishes." };
    const label = answer.trim();
    saveBusy = true;
    saveResult = "";
    try {
      const result = await api.saveSnapshot(context.serial, device.name, label || null);
      saveResult = `Saved ${result.label ?? result.filename} (${result.disabled_count} disabled apps).`;
      await loadSnapshots();
      return { kind: "saved", message: saveResult };
    } catch (e) {
      saveResult = `Failed: ${e}`;
      return { kind: "failed", message: saveResult };
    } finally {
      saveBusy = false;
    }
  }

  function askSnapshotName(): Promise<string | null> {
    return new Promise((resolve) => {
      const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      snapshotNameRequest = {
        resolve,
        returnFocus: active,
        returnPanel: active?.closest<HTMLElement>('[role="tabpanel"]') ?? null,
      };
    });
  }

  function answerSnapshotName(label: string | null) {
    const request = snapshotNameRequest;
    if (!request) return;
    snapshotNameRequest = null;
    request.resolve(label);
    // The opener can be disabled while the save runs ("Saving…", "Snapshot
    // saved") or gone (the launcher confirm closes); land on its tab instead.
    const { returnFocus: opener, returnPanel: panel } = request;
    void tick().then(() => requestAnimationFrame(() => {
      if (opener?.isConnected && !opener.matches(":disabled")) opener.focus();
      else if (panel?.isConnected) panel.focus();
    }));
  }

  function snapshotMatchesThisHardware(snap: SnapshotFile): boolean {
    const devHw = idKey(device?.properties?.serial_number);
    const snapHw = idKey(snap.hardware_id);
    return !!devHw && !!snapHw && devHw === snapHw;
  }

  async function checkSnapshotDrift(snap: SnapshotFile) {
    if (saveBusy || previewBusy || applyBusy || snapshotDeletePath || driftBusyPath) return;
    const context = capturePageContext();
    driftBusyPath = snap.path;
    const nextErr = { ...driftErrByPath };
    delete nextErr[snap.path];
    driftErrByPath = nextErr;
    try {
      const report = await api.checkSnapshotDrift(context.serial, snap.path);
      if (!pageContextIsCurrent(context)) return;
      driftByPath = { ...driftByPath, [snap.path]: report };
    } catch (e) {
      if (!pageContextIsCurrent(context)) return;
      const nextReports = { ...driftByPath };
      delete nextReports[snap.path];
      driftByPath = nextReports;
      driftErrByPath = { ...driftErrByPath, [snap.path]: String(e) };
    } finally {
      if (pageContextIsCurrent(context)) driftBusyPath = null;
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

  function togglePreviewPkg(pkg: string) {
    if (!previewSelection || applyBusy || applyResult !== null) return;
    const next = new Set(previewSelection.packages);
    if (next.has(pkg)) next.delete(pkg);
    else next.add(pkg);
    previewSelection = { ...previewSelection, packages: next };
  }

  function togglePreviewLauncher() {
    if (!previewSelection || applyBusy || applyResult !== null) return;
    previewSelection = { ...previewSelection, launcher: !previewSelection.launcher };
  }

  function togglePreviewWrite(key: string) {
    if (!previewSelection || applyBusy || applyResult !== null) return;
    const next = new Set(previewSelection.writes);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    previewSelection = { ...previewSelection, writes: next };
  }

  function togglePreviewDelete(key: string) {
    if (!previewSelection || applyBusy || applyResult !== null) return;
    const next = new Set(previewSelection.deletes);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    previewSelection = { ...previewSelection, deletes: next };
  }

  function setAllPreviewSelected(select: boolean) {
    if (!preview || applyBusy || applyResult !== null) return;
    previewSelection = select
      ? initialRestoreSelection(preview)
      : { packages: new Set(), launcher: false, writes: new Set(), deletes: new Set() };
  }

  async function previewSnapshot(path: string) {
    if (saveBusy || previewBusy || applyBusy || snapshotDeletePath || driftBusyPath) return;
    const context = capturePageContext();
    previewBusy = true;
    previewErr = null;
    preview = null;
    previewSelection = null;
    previewPath = path;
    // Clear any previous apply result when switching snapshots.
    applyResult = null;
    applyErr = null;
    try {
      const plan = await api.previewApply(context.serial, path);
      if (!pageContextIsCurrent(context)) return;
      preview = plan;
      previewSelection = initialRestoreSelection(plan);
    } catch (e) {
      if (pageContextIsCurrent(context)) previewErr = String(e);
    } finally {
      if (pageContextIsCurrent(context)) previewBusy = false;
    }
  }

  async function deleteSnapshot(snap: SnapshotFile) {
    if (saveBusy || previewBusy || applyBusy || snapshotDeletePath || driftBusyPath) return;
    if (!(await confirmAction(`Delete snapshot "${snap.label ?? snap.device_name}"?\n\n${snap.filename}\n\nThis permanently deletes the saved file from this computer. It does not change the TV.`))
      || saveBusy || previewBusy || applyBusy || snapshotDeletePath || driftBusyPath) return;
    const context = capturePageContext();
    snapshotDeletePath = snap.path;
    snapshotDeleteMsg = "";
    snapshotDeleteErr = null;
    try {
      await api.deleteSnapshot(snap.path);
      if (!pageContextIsCurrent(context)) return;
      snapshots = snapshots.filter((s) => s.path !== snap.path);
      dismissDrift(snap.path);
      if (previewPath === snap.path) {
        previewPath = null;
        preview = null;
        previewSelection = null;
        previewErr = null;
        applyResult = null;
        applyErr = null;
      }
      snapshotDeleteMsg = `Deleted ${snap.label ?? snap.filename}.`;
    } catch (e) {
      if (pageContextIsCurrent(context)) snapshotDeleteErr = `Delete failed: ${e}`;
    } finally {
      if (pageContextIsCurrent(context)) snapshotDeletePath = null;
    }
  }

  /// Bulk mutations (snapshot apply, panic recovery) change package and
  /// launcher state behind the App List / Optimize / Launcher caches — re-sync
  /// them the same way executeOptimize does after a run. A partial failure
  /// still changed state, so callers resync unconditionally.
  async function resyncAfterBulkChange() {
    optimizeResetToken++;
    launchersLoaded = false;
    healthStale = true;
    refreshMeasurements();
    endOptimizeRun(true);
    noteDeviceRun();
    if (apps.length === 0) {
      statesUnreadAfterRun = true;
      return;
    }
    const context = capturePageContext();
    const resync = beginStatesResync();
    try {
      appStates = await fetchAppStates(context, apps.map((a) => a.package));
      if (!pageContextIsCurrent(context)) return;
      catalogInventoryVersion++;
    } catch {
      if (!pageContextIsCurrent(context)) return;
      appStates = {};
      appsLoaded = false; // fall back to the lazy reload next tab visit
    } finally {
      endStatesResync(resync);
    }
  }

  async function applySnapshot() {
    if (!previewPath || !preview || !previewSelection || applyBusy || snapshotDeletePath || driftBusyPath) return;
    const total = countSelectedActions(preview, previewSelection);
    if (total === 0) return;
    const selection = toRestoreSelection(preview, previewSelection);
    const tierWarning = destructiveWarning(device?.support);
    const path = previewPath;
    const plan = preview;
    if (!(await confirmAction(`Restore this snapshot?\n\n${total} change(s) will be applied to this device. Disabled apps can be re-enabled later with Emergency recovery.${tierWarning ? `\n\n${tierWarning}` : ""}`))
      || previewPath !== path || preview !== plan || applyBusy || snapshotDeletePath) return;
    applyBusy = true;
    applyErr = null;
    applyResult = null;
    try {
      applyResult = await api.applySnapshot(serial, path, selection);
    } catch (e) {
      applyErr = String(e);
    } finally {
      applyBusy = false;
    }
    await resyncAfterBulkChange();
  }

  async function runRecovery() {
    if (recoveryBusy) return;
    const context = capturePageContext();
    if (!(await confirmAction("Re-enable every disabled app on this TV? This includes apps disabled on purpose or outside ATV Optimizer. You can run Optimize again afterward."))
      || recoveryBusy
      || !pageContextIsCurrent(context)) return;
    recoveryBusy = true;
    recoveryResult = null;
    recoveryErr = null;
    try {
      recoveryResult = await api.panicRecovery(context.serial);
    } catch (e) {
      recoveryErr = String(e);
    } finally {
      recoveryBusy = false;
    }
    await resyncAfterBulkChange();
  }

  async function rebootDevice(mode: RebootMode) {
    const label = mode === "normal" ? "" : ` into ${mode}`;
    if (rebootBusy) return;
    const context = capturePageContext();
    if (!(await confirmAction(`Reboot this TV${label}? The connection drops until it restarts.`))
      || rebootBusy
      || !pageContextIsCurrent(context)) return;
    rebootMenuOpen = false;
    rebootBusy = true;
    headerActionMsg = "";
    try {
      const r = await api.rebootDevice(context.serial, mode);
      headerActionMsg = r.message;
    } catch (e) {
      headerActionMsg = String(e);
    } finally {
      rebootBusy = false;
    }
  }

  function startRename() {
    renameValue = device?.properties?.friendly_name ?? device?.name ?? "";
    renaming = true;
  }

  async function saveRename() {
    if (!renameValue.trim()) return;
    renameBusy = true;
    headerActionMsg = "";
    try {
      const r = await api.renameDevice(serial, renameValue.trim());
      headerActionMsg = r.message;
      if (r.ok) {
        renaming = false;
        await loadDevice();
      }
    } catch (e) {
      headerActionMsg = String(e);
    } finally {
      renameBusy = false;
    }
  }

  async function takeScreenshot() {
    screenshotBusy = true;
    headerActionMsg = "";
    try {
      screenshot = await api.takeScreenshot(serial);
    } catch (e) {
      headerActionMsg = `Screenshot failed: ${e}`;
    } finally {
      screenshotBusy = false;
    }
  }

  async function revealScreenshot() {
    if (!screenshot) return;
    try {
      await revealItemInDir(screenshot.path);
    } catch (e) {
      headerActionMsg = `Open folder failed: ${e}`;
    }
  }

  async function disconnectAndLeave() {
    if (disconnectBusy) return;
    const context = capturePageContext();
    if (device?.connection === "usb") {
      if (!(await confirmAction("This is a USB device. Disconnect only forgets it from the ADB server until you replug it. Continue?"))
        || disconnectBusy
        || !pageContextIsCurrent(context)) return;
    }
    disconnectBusy = true;
    headerActionMsg = "";
    try {
      const r = await api.disconnectDevice(context.serial);
      if (r.ok) {
        pageEpoch++;
        mutationRequest++;
        goto("/");
      } else {
        headerActionMsg = `Disconnect failed: ${r.message}`;
      }
    } catch (e) {
      headerActionMsg = String(e);
    } finally {
      disconnectBusy = false;
    }
  }

  // Extracted tabs (Files, …) mount once on first visit and stay mounted
  // (hidden while inactive) so their state and fetched data survive tab
  // switches — they load their own data in onMount. `visited` gates that
  // first mount; clearing it (on a serial change) unmounts them.
  let visited = $state<Record<string, boolean>>({});

  // Lazy-load each non-extracted tab the first time it's opened. Extracted
  // tabs (tweaks/files/sideload/…) load their own data in onMount.
  $effect(() => {
    visited[activeTab] = true;
    if (activeTab === "health") {
      // A failed first load leaves `report` null; without the reportErr check
      // this would retry forever. Refresh (or a stale mark) retries explicitly.
      if (((report === null && reportErr === null) || healthStale) && !reportLoading) {
        healthStale = false;
        untrack(() => loadHealth());
      }
      // Preload the app tab so its own inventory is ready when visited.
      if (!appsLoaded && !appsLoading) loadApps();
    }
    if (activeTab === "launcher" && !launchersLoaded && !launcherLoading) loadLauncher();
    if (activeTab === "apps" && !appsLoaded && !appsLoading) loadApps();
    if (activeTab === "snapshot" && !snapshotsLoaded) loadSnapshots();
  });

  // A device-state change (enable/disable/uninstall/launcher switch) in one tab
  // leaves the other tabs' cached snapshots stale — e.g. disabling a launcher
  // from the Health tab must show up on the Launcher tab. Mark the *other*
  // data tabs for a fresh load on their next visit; the tab the action happened
  // on refreshes itself inline. Existing data stays on screen until each reload
  // finishes, so there's no flash of empty state.
  function invalidateDeviceCaches() {
    if (activeTab !== "launcher") launchersLoaded = false;
    if (activeTab !== "health") healthStale = true;
    mediaResetToken++;
    refreshMeasurements();
  }

  /// RAM, storage and last-used figures read before a change on the device
  /// no longer describe it, so a mutation re-reads them rather than leaving an
  /// open panel reporting a removed app's footprint as current.
  function refreshMeasurements() {
    if (appMeasures.memory.status !== "idle") void loadAppMemory();
  }

  function shellExecuted() {
    endOptimizeRun(false);
    invalidateDeviceCaches();
    appsRequest++;
    otherRequest++;
    enrichmentRequest++;
    appMemory = {};
    appUsage = {};
    appStorage = {};
    bootPackages = null;
    bootReadError = false;
    recentBgMap = {};
    recentBgReady = false;
    recentBgError = false;
    bgLevelMap = {};
    appMeasures = idleMeasurements();
    appsLoaded = false;
    appsLoading = false;
    othersLoaded = false;
    othersLoading = false;
    preview = null;
    previewSelection = null;
    previewPath = null;
    driftByPath = {};
    driftErrByPath = {};
    driftBusyPath = null;
    optimizeResetToken++;
    visited.tweaks = false;
    void loadDevice();
  }

  /// Wipe all per-device state when the route's serial changes under a live
  /// component (loadDevice moves a collapsed transport alias to the row's own
  /// key), so no device's data or in-flight timer can leak onto another.
  function resetDeviceState() {
    answerSnapshotName(null);
    pageEpoch++;
    deviceRequest++;
    healthRequest++;
    resourceRequest++;
    resource = null;
    resourceLoading = false;
    resourceErr = null;
    // Resolved again by the $effect above once the new device's id lands.
    shellAckResolvedFor = null;
    shellAcknowledged = false;
    appsRequest++;
    otherRequest++;
    enrichmentRequest++;
    mutationRequest++;
    stopLiveRefresh();
    activeTab = "overview";
    // Unmount the extracted tab components — their state dies with them.
    visited = {};
    device = null; deviceErr = null;
    report = null; reportErr = null; reportLoading = false; reportLastRefreshed = null; memorySafety = {};
    memoryConfirmed = new Set();
    launchers = []; launchersLoaded = false; currentLauncher = null; fireOsStatus = null; channelDisabled = null;
    launcherErr = null; launcherActionMessage = ""; launcherSetResult = null;
    launcherActionBusy = null; launcherProgress = ""; launcherLoading = false; launcherDiagnostics = [];
    stopStorePoll(); storeOpened = null;
    homePickerPackages = []; homePickerLoading = false; homePickerBusy = null; homePickerErr = null; homePickerChoice = ""; homePickerActivity = "";
    homePickerMessage = ""; homePickerOk = false; stockConfirmOpen = false; stockHoldsHomeFor = null;
    appStatesResync++; appStatesResyncing = false; statesUnreadAfterRun = false; othersStaleAfterRun = false; optimizeRunActive = false;
    apps = []; appsLoaded = false; appsErr = null; appStates = {}; packageSafety = {}; appActionBusy = null; appActionMessage = ""; appActionError = null; appActionWarning = null;
    otherPackages = []; othersLoaded = false; othersErr = null; appMemory = {}; appUsage = {}; appStorage = {}; appMeasures = idleMeasurements(); appSearch = ""; packageStateFilter = "all"; appActivityFilter = "all"; bootPackages = null; bootReadError = false; recentBgMap = {}; recentBgReady = false; recentBgError = false; bgLevelMap = {}; hideNotInstalled = true; showSystemOthers = false;
    clonePkg = null; cloneTargets = [];
    snapshots = []; snapshotsLoaded = false; snapshotsErr = null; preview = null; previewSelection = null; previewPath = null; previewErr = null; saveResult = "";
    driftBusyPath = null; driftByPath = {}; driftErrByPath = {};
    snapshotDeletePath = null; snapshotDeleteMsg = ""; snapshotDeleteErr = null;
    headerActionMsg = ""; recoveryResult = null; recoveryErr = null; screenshot = null;
    renaming = false; renameValue = "";
    trimMessage = "";
    trimBusy = false;
    trimMemBusy = false;
    trimMemMessage = "";
    netCheckRequest++;
    netCheck = null;
    netCheckLoading = false;
    netCheckErr = null;
    crashRequest++;
    crashDigest = null;
    crashLoading = false;
    crashErr = null;
    crashActionBusy = null;
    crashActionMsg = "";
    updatesRequest++;
    disabledUpdates = [];
    updatesLoaded = false;
    updatesLoading = false;
    updatesErr = null;
    reclaimBusy = false;
    reclaimResult = null;
    reclaimErr = null;
    applyResult = null; applyErr = null;
  }

  // Track the serial so a *change* (not the initial mount) resets and reloads.
  // onMount handles the first load; this only fires if serial changes live.
  let loadedSerial: string | null = null;
  $effect(() => {
    const s = serial;
    if (loadedSerial !== null && loadedSerial !== s) {
      resetDeviceState();
      loadDevice();
    }
    loadedSerial = s;
  });

  /// A property the device never answered arrives as an empty string. Show an
  /// em dash rather than a blank cell, so "unreported" reads differently from
  /// "reported as empty".
  function shown(value: string | null | undefined): string {
    const trimmed = value?.trim() ?? "";
    return trimmed === "" || trimmed === "unknown" ? "—" : trimmed;
  }

  onMount(() => {
    void loadDevice();
    // Fetched support tiers landed after this TV was profiled: re-read it so
    // the badge and banner aren't stale.
    return onSupportTiersUpdated(() => void loadDevice());
  });
</script>

<div class="back-row">
  <button class="back-btn" onclick={() => goto("/")}>
    <Icon name="arrow_back" size={16} /> Back to devices
  </button>
</div>

{#if deviceErr}
  <div class="error">{deviceErr}</div>
{:else if !device}
  <div class="muted">Loading device…</div>
{:else}
  <header class="device-header">
    <div class="device-title-row">
      <div>
        {#if renaming}
          <div class="rename-row">
            <input
              bind:value={renameValue}
              maxlength={64}
              onkeydown={(e) => {
                if (e.key === "Enter") saveRename();
                if (e.key === "Escape") renaming = false;
              }}
            />
            <button class="primary small-action" onclick={saveRename} disabled={renameBusy || !renameValue.trim()}>
              {renameBusy ? "Saving…" : "Save"}
            </button>
            <button class="small-action subtle" onclick={() => (renaming = false)} disabled={renameBusy}>
              Cancel
            </button>
          </div>
        {:else}
          <h1>
            {device.name}
            <button
              class="small-action subtle rename-button"
              onclick={startRename}
              title="Rename this TV (the name Cast and Google Home show)"
            >
              Rename
            </button>
          </h1>
        {/if}
      </div>
      <div class="device-header-actions">
        <div class="reboot-wrap">
          <button
            class="reboot-btn"
            onclick={() => (rebootMenuOpen = !rebootMenuOpen)}
            disabled={rebootBusy}
            aria-haspopup="menu"
            aria-expanded={rebootMenuOpen}
          >
            {rebootBusy ? "Rebooting…" : "Reboot"}{#if !rebootBusy}<Icon name="expand_more" size={16} />{/if}
          </button>
          {#if rebootMenuOpen}
            <div class="reboot-menu" role="menu">
              <button role="menuitem" onclick={() => rebootDevice("normal")}>Normal</button>
              <button role="menuitem" onclick={() => rebootDevice("recovery")}>Recovery</button>
              <button role="menuitem" onclick={() => rebootDevice("bootloader")}>Bootloader</button>
            </div>
          {/if}
        </div>
        <button
          onclick={takeScreenshot}
          disabled={screenshotBusy}
          title="Take a screenshot of the TV and save it as a PNG on this computer"
        >
          {screenshotBusy ? "Capturing…" : "Screenshot"}
        </button>
        <button
          class="small-action subtle"
          onclick={disconnectAndLeave}
          disabled={disconnectBusy}
          title="Drop the ADB connection to this device. Useful for network devices you don't want auto-reconnecting on Refresh."
        >
          {disconnectBusy ? "Disconnecting…" : "Disconnect"}
        </button>
      </div>
    </div>
    <div class="device-meta">
      <span>{deviceTypeLabel(device.device_type)}</span>
      {#if device.model}<span>· {device.model}</span>{/if}
      <span class="serial">· {device.serial}</span>
      {#if formatDeviceOsLabel(device.properties)}
        <span>· {formatDeviceOsLabel(device.properties)}</span>
      {/if}
      {#if device.properties}
        <SupportBadge support={device.support} />
      {/if}
    </div>
    {#if device.properties}
      {#if device.support?.tier === "not_supported"}
        <SupportBanner support={device.support} />
      {:else}
        <SupportBadge support={device.support} mode="line" />
      {/if}
    {/if}
    {#if headerActionMsg}
      <p class="muted small mono action-message">{headerActionMsg}</p>
    {/if}
    {#if screenshot}
      <div class="screenshot-preview">
        <img src={`data:image/png;base64,${screenshot.base64}`} alt="TV screenshot" />
        <div class="screenshot-meta">
          <span class="muted small mono">{screenshot.path}</span>
          <button class="small-action" onclick={revealScreenshot}>Open folder</button>
          <button class="small-action subtle" onclick={() => (screenshot = null)}>Dismiss</button>
        </div>
      </div>
    {/if}
  </header>

  <div
    class="tabs"
    class:more-left={tabsMoreLeft}
    class:more-right={tabsMoreRight}
    role="tablist"
    aria-label="Device sections"
    bind:this={tabsEl}
    onscroll={measureTabs}
  >
    <!-- Health sits second, right after Overview: "how is this TV doing" is
         the ordinary reason to open a device, not a power-user afterthought.
         The rest follow the shape of the job — the tabs you act in, in roughly
         the order a debloat happens, then the ones you only read, then Shell
         pushed to the far edge, since it is the documented opt-in exception to
         the safety story and should not sit shoulder to shoulder with the
         curated actions. That gap carries the grouping on its own; hairline
         separators between tabs read as rendering artifacts. -->
    {#each [
      { id: "overview", label: "Overview", far: false },
      { id: "health", label: "Health", far: false },
      { id: "optimize", label: "Optimize", far: false },
      { id: "apps", label: "App List", far: false },
      { id: "launcher", label: "Launcher", far: false },
      { id: "tweaks", label: "Tweaks", far: false },
      { id: "snapshot", label: "Snapshot", far: false },
      { id: "sideload", label: "Install APK", far: false },
      { id: "remote", label: "Remote", far: false },
      { id: "files", label: "Files", far: false },
      { id: "media", label: "Playback", far: false },
      { id: "logs", label: "Logs", far: false },
      { id: "shell", label: "Shell", far: true },
    ] as t (t.id)}
      <button
        role="tab"
        aria-selected={activeTab === t.id}
        aria-controls={`tabpanel-${t.id}`}
        id={`tab-${t.id}`}
        class:active={activeTab === t.id}
        class:far={t.far}
        onclick={() => (activeTab = t.id as Tab)}
      >
        {t.label}{#if t.id === "snapshot"}<span class="beta-tag">Beta</span>{/if}
      </button>
    {/each}
  </div>

  {#if activeTab === "overview"}
    <div class="profile-layout" role="tabpanel" tabindex={0} id="tabpanel-overview" aria-labelledby="tab-overview">
      <div class="card">
        <div class="card-header">
          <h2><Icon name="tv" size={20} /> Profile</h2>
          <div class="header-actions">
            <button class="small-action" onclick={copyProfile} disabled={!device.properties}>
              <Icon name="content_copy" size={14} /> {profileCopied ? "Copied" : "Copy all"}
            </button>
          </div>
        </div>
        {#if device.properties}
          <h3>Device properties</h3>
          <div class="prop-table">
            <div class="prop-row">
              <span class="prop-label">Friendly name</span>
              <span class="prop-value">{shown(device.properties.friendly_name)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Brand</span>
              <span class="prop-value mono">{shown(device.properties.brand)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Model</span>
              <span class="prop-value mono">{shown(device.properties.model)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Codename</span>
              <span class="prop-value mono">{shown(device.properties.device_codename)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Manufacturer</span>
              <span class="prop-value mono">{shown(device.properties.manufacturer)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Build ID</span>
              <span class="prop-value mono">{shown(device.properties.build_id)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Board platform</span>
              <span class="prop-value mono">{shown(device.properties.board_platform)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">Hardware ID</span>
              <span class="prop-value mono">{shown(device.properties.serial_number)}</span>
            </div>
            <div class="prop-row">
              <span class="prop-label">{deviceIsFireOs ? "OS version" : "Android version"}</span>
              <span class="prop-value mono">
                {formatDeviceOsLabel(device.properties) || shown(device.properties.android_release)} · SDK {shown(device.properties.sdk_level)}
              </span>
            </div>
          </div>
          <HelpDetails label="Device details help">
            <p class="muted small prop-note">
              Read-only details reported by the device. The friendly name is the only
              one this app can change, with Rename above.
            </p>
          </HelpDetails>
        {:else}
          <p class="muted small">
            No details yet. It's probably waiting for you to allow debugging on the
            TV (some TVs say "Allow USB debugging?" even over the network).
          </p>
        {/if}
      </div>

      <aside class="profile-side">
        <h3 class="side-label">Emergency recovery</h3>
        <div class="card danger-card">
          <h2><Icon name="restore" size={20} /> Re-enable everything</h2>
          <!-- The copy says "everything currently disabled" rather than "what
               this app disabled", because that is what the command does:
               panic_recovery runs `pm enable` over `pm list packages -d`. There
               is no per-app change log, so a package you disabled by hand
               elsewhere is re-enabled too. -->
          <p class="muted small">
            Re-enables every disabled app on this TV, including ones disabled
            outside ATV Optimizer. Use it if the TV boots to a black screen, the
            launcher is gone, or an app you need has vanished.
          </p>
          <button
            class="danger-button recovery-run"
            onclick={runRecovery}
            disabled={recoveryBusy}
            title="Re-enable every disabled app on this TV"
          >
            {recoveryBusy ? "Restoring…" : "Run Emergency recovery"}
          </button>
          <p class="muted recovery-caption">Asks for confirmation · cannot be undone from here</p>
          {#if recoveryErr}
            <div class="error">{recoveryErr}</div>
          {/if}
          {#if recoveryResult}
            <div class="recovery-result">
              <p><strong>{recoveryResult.message}</strong></p>
              {#if recoveryResult.failed.length > 0}
                <details>
                  <summary>{recoveryResult.failed.length} app(s) failed</summary>
                  <ul class="mono small">
                    {#each recoveryResult.failed as f}
                      <li>{f.package}: {f.error}</li>
                    {/each}
                  </ul>
                </details>
              {/if}
            </div>
          {/if}
        </div>
      </aside>
    </div>
  {:else if activeTab === "health"}
    <div class="health-stack" role="tabpanel" tabindex={0} id="tabpanel-health" aria-labelledby="tab-health">
      <div class="health-head">
        <div class="header-title">
          <h2><Icon name="monitor_heart" size={20} /> Health</h2>
          <p class="muted small mono header-sub" data-tip={reportLastRefreshed?.toISOString() ?? undefined}>
            {refreshLabel}
          </p>
        </div>
        <div class="header-actions">
          <!-- Two controls. Refresh already re-runs the resource sample
               (loadHealth kicks it off), so the sample needs no button of its
               own. -->
          <span class="live-pill" class:on={liveRefresh}>
            <span class="live-dot" aria-hidden="true"></span>
            {liveRefresh ? "live" : "paused"}
          </span>
          <button
            onclick={toggleLiveRefresh}
            data-tip={liveRefresh
              ? "Stop re-reading the report every few seconds"
              : "Re-read the report every few seconds"}
          >
            {liveRefresh ? "Pause" : "Go live"}
          </button>
          <button onclick={() => { void loadHealth(); void refreshUsage(); }} disabled={reportLoading}>
            {reportLoading ? "Loading…" : "Refresh"}
          </button>
        </div>
      </div>
      <div class="health-vitals">
        {#if reportErr}
          <div class="error">{reportErr}</div>
        {:else if !report}
          <div class="muted">{reportLoading ? "Querying…" : "—"}</div>
        {:else}
        <!-- Board 11.2's five cards: a title, the figure, the bar, and the
             one sub-line that says what the figure is measured against. -->
        <div class="stat-tiles">
          <div class="stat-card">
            <div class="stat-head">
              <span class="stat-title">RAM</span>
              {#if report.ram.total_mb != null}
                <span class="stat-figure mono">{report.ram.used_mb ?? "?"} / {report.ram.total_mb} MB</span>
              {/if}
            </div>
            {#if ramPct != null}
              <div class="meter" role="presentation">
                <div class="meter-fill {meterTone(ramPct)}" style="width: {Math.min(100, ramPct)}%"></div>
              </div>
            {/if}
            <div class="stat-foot mono">
              <span>{ramFreeMb != null ? `${ramFreeMb} MB available` : "—"}</span>
              <button
                class="small-action subtle"
                onclick={trimMemory}
                disabled={trimMemBusy}
                data-tip="Asks background non-system apps to trim memory without closing the foreground app"
                data-tip-align="end"
              >{trimMemBusy ? "Trimming…" : "Trim RAM"}</button>
            </div>
          </div>

          <div class="stat-card">
            <div class="stat-head">
              <span class="stat-title">Storage</span>
              {#if report.storage.total}
                <span class="stat-figure mono">{report.storage.used ?? "?"} / {report.storage.total}</span>
              {/if}
            </div>
            {#if report.storage.used_percent != null}
              <div class="meter" role="presentation">
                <div
                  class="meter-fill {meterTone(report.storage.used_percent)}"
                  style="width: {Math.min(100, report.storage.used_percent)}%"
                ></div>
              </div>
            {/if}
            <div class="stat-foot mono">
              <span>/data</span>
              <!-- A device mutation that moves exactly this number, so it sits
                   with it rather than in the header among the view controls. -->
              <button
                class="small-action subtle"
                onclick={clearCaches}
                disabled={trimBusy}
                data-tip="Clears every app's cache; they rebuild on next launch"
                data-tip-align="end"
              >{trimBusy ? "Clearing…" : "Clear caches"}</button>
            </div>
          </div>

          <!-- Swap reads like CPU and Temperature because it is the same kind
               of figure: one number with a unit, not a used/total pair. -->
          <div class="stat-card">
            <div class="stat-head">
              <span class="stat-title">Swap</span>
            </div>
            <div class="stat-big mono" class:warn={swapTone === "warn"} class:danger={swapTone === "danger"}>
              {#if report.ram.swap_mb != null}
                {report.ram.swap_mb}<span class="stat-unit">MB</span>
              {:else}<span class="stat-pending">—</span>{/if}
            </div>
            <div class="stat-foot mono">
              {#if report.ram.swap_mb != null}
                <span
                  class="tip-wrap"
                  data-tip="RAM ran out and the TV is paging to storage. A little is normal; hundreds of MB means something is hogging memory"
                >in use</span>
              {:else}
                <span>not reported</span>
              {/if}
            </div>
          </div>

          <div class="stat-card">
            <div class="stat-head">
              <span class="stat-title">CPU</span>
            </div>
            <div class="stat-big mono">
              {#if resource?.cpu_percent != null}
                {resource.cpu_percent.toFixed(0)}<span class="stat-unit">%</span>
              {:else}<span class="stat-pending">{resourceLoading ? "…" : "—"}</span>{/if}
            </div>
            <!-- A bar, like RAM and Storage: a percentage with no track beside
                 it is a figure you have to know the scale of. -->
            {#if resource?.cpu_percent != null}
              <div class="meter" role="presentation">
                <div
                  class="meter-fill {meterTone(resource.cpu_percent)}"
                  style="width: {Math.min(100, resource.cpu_percent)}%"
                ></div>
              </div>
            {/if}
            <div class="stat-foot mono">
              <span>
                {#if resource?.interval_ms != null}
                  sampled over {(resource.interval_ms / 1000).toFixed(2)}s
                {:else}
                  from top
                {/if}
              </span>
            </div>
          </div>

          <div class="stat-card">
            <div class="stat-head">
              <span class="stat-title">
                <HelpTip label="Temperature">
                  {#if thermal.value != null}
                    <p>Highest reported temperature: <strong>{metricNumber(thermal.value)} °C</strong></p>
                    <p>Sensor: {thermal.sensor}{thermal.source ? ` · Source: ${thermal.source}` : ""}</p>
                    {#if thermal.cached}<p>No live sensor reading available; showing the last cached value.</p>{/if}
                  {:else}
                    <p>Temperature unavailable.</p>
                  {/if}
                  {#if thermal.value != null || thermal.status != null}
                    <p>{thermal.status == null ? thermal.statusLabel : `${thermal.statusScope}: ${thermal.statusLabel}`}</p>
                    {#if thermal.deviceStatus != null && thermal.sensorStatus != null && thermal.deviceStatus !== thermal.sensorStatus}
                      <p>{thermal.cached ? "Cached sensor" : "Sensor"}: {thermal.sensorStatusLabel}</p>
                    {/if}
                    <p>{thermal.statusHelp}</p>
                    {#if thermal.value != null && thermal.throttle != null}
                      <p>Reported sensor threshold: <strong>{metricNumber(thermal.throttle)} °C</strong> · {thermal.comparison}</p>
                      <p>{thermal.thresholdHelp}</p>
                    {:else if thermal.value != null}
                      <p>Matching sensor threshold not reported.</p>
                    {/if}
                    {#if thermal.shutdown != null}<p>Reported shutdown point: {metricNumber(thermal.shutdown)} °C</p>{/if}
                  {:else}
                    <p>This TV didn't report temperature or thermal status.</p>
                  {/if}
                </HelpTip>
              </span>
            </div>
            <div class="stat-big mono" class:warn={tempTone === "warn"} class:danger={tempTone === "danger"}>
              {#if thermal.value != null}
                {metricNumber(thermal.value)}<span class="stat-unit">°C</span>
              {:else}<span class="stat-pending">—</span>{/if}
            </div>
            <div class="stat-foot mono">
              <span>{tempFoot}</span>
            </div>
          </div>
        </div>
        {#if trimMemMessage || trimMessage}
          <div class="diag-feedback mono small" role="status">
            {#if trimMemMessage}<span>{trimMemMessage}</span>{/if}
            {#if trimMessage}<span>{trimMessage}</span>{/if}
          </div>
        {/if}
        {/if}
      </div>

      {#if report && !reportErr}
      <div class="health-grid">
        <div class="health-col">
          <div class="card">
            <h2><Icon name="speed" size={20} /> Network · per interface</h2>
            {#if resourceErr}<p class="error">Resource sample: {resourceErr}</p>{/if}
            <!-- Every interface as its own row, as the board has it. -->
            {#if resource?.interfaces.length}
              <table class="net-table">
                <thead>
                  <tr><th>Interface</th><th class="right">RX</th><th class="right">TX</th></tr>
                </thead>
                <tbody>
                  {#each resource.interfaces as network, i (i)}
                    <tr>
                      <td class="mono">{network.name}</td>
                      <td class="right mono">{formatRate(network.rx_bytes_per_s)}</td>
                      <td class="right mono">{formatRate(network.tx_bytes_per_s)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {:else}
              <p class="muted">{resourceLoading ? "Sampling…" : "The device reported no interfaces."}</p>
            {/if}
          </div>

          <div class="card">
            <h2><Icon name="tv" size={20} /> Display &amp; Audio</h2>
            <!-- One card, two blocks. The board draws two cards, but the audio
                 side is a single string and a whole card for one value reads
                 as empty. The chips are facts, not verdicts, so they take no
                 status colour. -->
            <div class="av-grid">
              <div class="av-block">
                <h3>Display</h3>
                <div class="av-primary">{report.display.resolution ?? "—"}</div>
                <div class="av-chips">
                  {#if report.display.refresh_hz}
                    <span class="av-chip">{report.display.refresh_hz} Hz</span>
                  {/if}
                  {#if report.display.hdr_types.length}
                    {#each [...new Set(report.display.hdr_types)] as hdr (hdr)}
                      <span class="av-chip">{hdr}</span>
                    {/each}
                  {:else}
                    <span class="av-chip muted">SDR only</span>
                  {/if}
                </div>
              </div>
              <span class="av-rule" aria-hidden="true"></span>
              <div class="av-block">
                <h3>Audio out</h3>
                <!-- Printed whole. We cannot reliably split "Dolby Atmos" from
                     "over HDMI (eARC)", and guessing would be inventing data. -->
                <div class="av-primary av-audio">{report.audio_device ?? "—"}</div>
              </div>
            </div>
          </div>
        </div>

        <div class="card health-memory">
          <h2><Icon name="memory" size={20} /> Top memory users</h2>
        <HelpDetails label="Memory report help">
          <p class="muted small consumers-note">
            Each app's suggestion matches the App List — click a row to open it
            there. Names we can't tie to an installed app are processes, not
            apps, so there's nothing to remove.
          </p>
        </HelpDetails>
        {#if report.top_memory.length === 0}
          <p class="muted">No process data.</p>
        {:else}
          <table class="mem-table">
            <thead>
              <tr><th>Memory</th><th>Process</th><th class="center">Suggestion</th></tr>
            </thead>
            <tbody>
              {#each report.top_memory as m}
                {@const suggestion = memorySuggestion(m)}
                {@const appPkg = suggestion.kind === "process" ? null : m.package}
                {@const lookup = suggestion.kind === "recommendation" ? (appPkg ? packageSafety[appPkg] : undefined) : suggestion.status}
                <!-- The package name is the keyboard target; the row click is a
                     larger mouse target for the same thing. -->
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                <tr
                  class:mem-row-link={appPkg !== null}
                  data-process={m.process}
                  data-package={appPkg ?? ""}
                  onclick={appPkg ? () => openInAppList(appPkg) : undefined}
                >
                  <td
                    class="num"
                    class:warn={m.mb >= 200}
                    class:caution={m.mb >= 100 && m.mb < 200}
                  >
                    {m.mb.toFixed(1)} MB
                  </td>
                  <td class="pkg">
                    <div class="mem-name">
                      {#if appPkg}
                        <button
                          class="mem-open"
                          onclick={(e) => { e.stopPropagation(); openInAppList(appPkg); }}
                          data-tip={appPkg === m.process ? "Open in the App List" : `Open ${appPkg} in the App List`}
                        ><BreakableId text={m.process} /></button>
                      {:else}
                        <span class="mem-unnamed">
                          <!-- Wrapped so tests/layout-clipping.mjs can measure the name alone. -->
                          <span class="mem-process"><BreakableId text={m.process} /></span>
                          <span
                            class="unconfirmed"
                            use:tip={"No installed app has this name, so this is a process we can't tie to an app. The catalog isn't applied to unverified names."}
                          >not a package</span>
                        </span>
                      {/if}
                      {#if m.pid !== null}
                        <span class="mem-pid">pid {m.pid}</span>
                      {/if}
                    </div>
                  </td>
                  <td
                    class="center suggestion-cell"
                    data-suggestion={suggestion.kind}
                    data-verdict={lookup?.status === "ready" ? lookup.verdict.kind : (lookup?.status ?? "unavailable")}
                    title={safetyReason(lookup)}
                  >
                    {#if suggestion.kind === "recommendation"}
                      {@const kept = appPkg !== null && keptPackages.has(appPkg) && suggestion.rec.kind !== "restore"}
                      <span class={`suggestion suggestion--${kept ? "keep" : suggestion.rec.kind}`}>{kept ? "Kept" : suggestion.rec.label}</span>
                    {:else if suggestion.kind === "process"}
                      <span class="suggestion suggestion--keep">Not an app</span>
                    {:else}
                      <span class={safetyClass(lookup)}>{safetyLabel(lookup)}</span>
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if appActionError}
            <ErrorNotice
              error={appActionError.error}
              action={appActionError.action}
              support={device?.support}
              device={device?.properties?.model ?? device?.model ?? ""}
            />
          {/if}
          {#if appActionWarning && appActionWarning.message === appActionMessage}
            <div class="warning action-warning" role="alert">
              <strong>{appActionWarning.heading}.</strong> {appActionMessage}
              <button class="dismiss" onclick={() => { appActionMessage = ""; appActionWarning = null; }} title="Dismiss" aria-label="Dismiss"><Icon name="close" size={16} /></button>
            </div>
          {:else if appActionMessage && !appActionError}
            <p class="muted small mono">
              {appActionMessage}
              <button class="dismiss" onclick={() => (appActionMessage = "")} title="Dismiss" aria-label="Dismiss"><Icon name="close" size={16} /></button>
            </p>
          {:else if appActionMessage}
            <p class="muted small">{appActionMessage}</p>
          {/if}
        {/if}
        </div>
      </div>

      <div class="diag-cards">
        <div class="card diag-card">
          <div class="card-header">
            <h2><Icon name="speed" size={20} /> Why is it buffering?</h2>
            <button onclick={runNetworkCheck} disabled={netCheckLoading}>
              {netCheckLoading ? "Checking…" : netCheck ? "Run again" : "Run check"}
            </button>
          </div>
          <HelpDetails label="How the network check works">
            <p class="muted small">
              Runs one read-only probe batch over ADB: Wi-Fi link stats, default route,
              5x ping to your router and 1.1.1.1, a DNS lookup, and Private DNS settings.
              Pinpoints one primary bottleneck without leaving anything running on the TV.
            </p>
          </HelpDetails>
          {#if netCheckErr}
            <p class="error">{netCheckErr}</p>
          {:else if netCheck}
            <div class="diag-verdict diag-verdict--{netCheck.verdict.severity}" role="status">
              <span class="diag-verdict-icon" aria-hidden="true">
                <Icon
                  name={netCheck.verdict.severity === "ok" ? "check_circle" : netCheck.verdict.severity === "unknown" ? "info" : "warning"}
                  size={20}
                />
              </span>
              <div class="diag-verdict-body">
                <strong>{netCheck.verdict.headline}</strong>
                <p class="small">{netCheck.verdict.detail}</p>
              </div>
            </div>
            <dl class="diag-metrics mono small">
              <div class="diag-metric">
                <dt>Connection</dt>
                <dd>{connectionLabel(netCheck.connection, netCheck.interface)}</dd>
              </div>
              {#if netCheck.wifi}
                <div class="diag-metric">
                  <dt>Wi-Fi link</dt>
                  <dd>
                    {netCheck.wifi.rssi_dbm} dBm{#if netCheck.wifi.link_speed_mbps != null} · {netCheck.wifi.link_speed_mbps} Mbps{/if}{#if netCheck.wifi.band} · {netCheck.wifi.band}{/if}
                  </dd>
                </div>
              {/if}
              <div class="diag-metric">
                <dt>Router{netCheck.gateway_ip ? ` (${netCheck.gateway_ip})` : ""}</dt>
                <dd>{formatPingSummary(netCheck.gateway_ping)}</dd>
              </div>
              <div class="diag-metric">
                <dt>Internet (1.1.1.1)</dt>
                <dd>{formatPingSummary(netCheck.internet_ping)}</dd>
              </div>
              <div class="diag-metric">
                <dt>DNS ({netCheck.dns.host})</dt>
                <dd>{netCheck.dns.resolved ? `Resolved${netCheck.dns.resolved_ip ? ` (${netCheck.dns.resolved_ip})` : ""}` : (netCheck.dns.error ?? "Failed")}</dd>
              </div>
              <div class="diag-metric">
                <dt>Private DNS</dt>
                <dd>{netCheck.private_dns_mode ?? "default"}{netCheck.private_dns_specifier ? ` (${netCheck.private_dns_specifier})` : ""}</dd>
              </div>
            </dl>
          {/if}
        </div>

        <div class="card diag-card">
          <div class="card-header">
            <h2><Icon name="bug_report" size={20} /> Crashes &amp; freezes</h2>
            <button onclick={loadCrashDigest} disabled={crashLoading}>
              {crashLoading ? "Scanning…" : crashDigest ? "Rescan" : "Scan crashes"}
            </button>
          </div>
          <HelpDetails label="About crashes, freezes, and Clear Data">
            <p class="muted small">
              Summarizes Android dropbox crash and ANR (freeze) records alongside TV uptime.
              Force Stop closes a misbehaving app right now; Clear Data is shown only for
              confirmed non-system, non-protected apps and asks for confirmation before erasing
              app logins and cache.
            </p>
          </HelpDetails>
          {#if crashErr}
            <p class="error">{crashErr}</p>
          {:else if crashDigest}
            <div class="diag-uptime-row small">
              <span>
                Uptime: <strong class="mono">{formatUptime(crashDigest.uptime_seconds)}</strong>
              </span>
              {#if crashDigest.oldest_dropbox_date}
                <span class="muted">Records since <span class="mono">{crashDigest.oldest_dropbox_date}</span></span>
              {/if}
            </div>
            {#if crashDigest.uptime_long}
              <div class="diag-verdict diag-verdict--warn" role="status">
                <span class="diag-verdict-icon" aria-hidden="true"><Icon name="info" size={18} /></span>
                <div class="diag-verdict-body small">
                  This TV has been running for {crashDigest.uptime_days ?? 14}+ days without a restart. A quick reboot from the header often clears lingering sluggishness or freezes.
                </div>
              </div>
            {/if}
            {#if !crashDigest.dropbox_available}
              <p class="muted small">Dropbox crash history is unavailable on this TV (restricted permission or disabled service).</p>
            {:else if crashDigest.apps.length === 0}
              <p class="muted small">No recent app crashes or freezes recorded.</p>
            {:else}
              <div class="diag-crash-list">
                {#each crashDigest.apps as app (app.package)}
                  <div class="diag-crash-row">
                    <div class="diag-crash-info">
                      <span class="mono diag-pkg"><BreakableId text={app.package} /></span>
                      <span class="muted small diag-counts">
                        {app.crashes} crash{app.crashes === 1 ? "" : "es"} · {app.anrs} freeze{app.anrs === 1 ? "" : "s"}
                        {#if app.system} · system{/if}
                        {#if app.protected} · protected{/if}
                        {#if app.last_seen} · <span class="mono">{app.last_seen}</span>{/if}
                      </span>
                    </div>
                    <div class="diag-crash-actions">
                      <button
                        class="small-action"
                        onclick={() => forceStopCrasher(app.package)}
                        disabled={crashActionBusy !== null}
                      >{crashActionBusy === app.package ? "Working…" : "Force Stop"}</button>
                      {#if app.can_clear_data && !app.system && !app.protected}
                        <button
                          class="small-action danger"
                          onclick={() => clearCrasherData(app)}
                          disabled={crashActionBusy !== null}
                        >Clear Data</button>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
            {#if crashActionMsg}
              <p class="muted small mono diag-status" role="status">{crashActionMsg}</p>
            {/if}
          {/if}
        </div>

        <div class="card diag-card">
          <div class="card-header">
            <h2><Icon name="storage" size={20} /> Reclaim disabled app updates</h2>
            <div class="diag-header-actions">
              <button onclick={() => scanDisabledUpdates()} disabled={updatesLoading || reclaimBusy}>
                {updatesLoading ? "Scanning…" : updatesLoaded ? "Rescan" : "Scan updates"}
              </button>
              {#if disabledUpdates.length > 0}
                <button class="danger-button small-action" onclick={reclaimUpdates} disabled={reclaimBusy || updatesLoading}>
                  {reclaimBusy ? "Reclaiming…" : `Reclaim (${disabledUpdates.length})`}
                </button>
              {/if}
            </div>
          </div>
          <HelpDetails label="How reclaiming disabled updates works">
            <p class="muted small">
              Preinstalled apps disabled after updating can keep a large Play Store APK under
              <code>/data/app/</code>. Reclaiming (Android 10+ only) downgrades each app back to its
              factory version with <code>pm uninstall-system-updates</code> — which permanently deletes
              its saved data (logins, settings, and downloads) — and immediately re-disables it for
              user 0. Protected packages are never touched.
            </p>
          </HelpDetails>
          {#if updatesErr}
            <p class="error">{updatesErr}</p>
          {:else if reclaimErr}
            <p class="error">{reclaimErr}</p>
          {/if}
          {#if reclaimResult}
            <p class="small mono diag-status" role="status">{reclaimResult.message}</p>
            {#if reclaimResult.packages.length > 0}
              <ul class="diag-outcome-list small">
                {#each reclaimResult.packages as outcome (outcome.package)}
                  <li class:error-text={!outcome.ok}>
                    <span class="mono"><BreakableId text={outcome.package} /></span> — {outcome.message}
                  </li>
                {/each}
              </ul>
            {/if}
          {/if}
          {#if updatesLoaded && disabledUpdates.length === 0 && !updatesErr}
            <p class="muted small">No updates found for disabled preinstalled apps.</p>
          {:else if disabledUpdates.length > 0}
            <div class="diag-crash-list">
              {#each disabledUpdates as item (item.package)}
                <div class="diag-crash-row">
                  <div class="diag-crash-info">
                    <span>
                      <strong>{item.name ?? item.package}</strong>
                      {#if item.name}
                        <span class="muted small mono"> (<BreakableId text={item.package} />)</span>
                      {/if}
                    </span>
                    <span class="muted small mono diag-path"><BreakableId text={item.apk_path} /></span>
                  </div>
                  <span class="mono small diag-size">{formatBytesMb(item.app_bytes)}</span>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>

      {/if}
    </div>
  {:else if activeTab === "launcher"}
    <div class="card" role="tabpanel" tabindex={0} id="tabpanel-launcher" aria-labelledby="tab-launcher">
      <div class="card-header">
        <div class="header-title">
          <h2><Icon name="home" size={20} /> Launcher</h2>
          <p class="muted small header-sub launcher-sub">
            <span class="mono">{launchers.length} known launcher{launchers.length === 1 ? "" : "s"}</span>
            <button class="link-button" onclick={() => openInBrowser(launcherRequestUrl())}>
              Want another launcher listed? Open an issue
            </button>
          </p>
        </div>
        <button onclick={loadLauncher} disabled={launcherLoading}>
          {launcherLoading ? "Loading…" : "Refresh"}
        </button>
      </div>
      {#if launcherSetResult && (launcherErr || !launchers.some((l) => l.entry.package === launcherSetResult?.package))}
        <p class="small action-message launcher-set-result" role="status">{launcherSetResult.message}</p>
      {/if}
      {#if launcherDiagnostics.length > 0}
        <p class="muted small action-message">
          <button class="link-button" onclick={copyLauncherDiagnostics}>
            {launcherDiagnosticsCopied ? "Copied" : "Copy diagnostic details"}
          </button>

        </p>
      {/if}
      {#if launcherActionMessage}
        <p class="muted small mono action-message launcher-action-message" role="status">{launcherActionMessage}</p>
      {/if}
      {#if launcherErr}
        <div class="error">{launcherErr}</div>
      {:else}
        {#if channelDisabled}
          <div class="warning">
            <Icon name="warning" size={16} /> <code>com.android.providers.tv</code> is disabled on this TV. Watch Next and Continue
            Watching rows (Apple TV, Netflix, Disney+ and others) stay empty until you re-enable it.
          </div>
        {/if}
        {#if isFireOs}
          <div class="callout launcher-fire-os-callout" role="status">
            <Icon name="info" size={16} />
            <span>
              Fire OS keeps Amazon's launcher enabled. Supported launchers use an accessibility
              service instead.
            </span>
            <HelpTip label="How Fire OS launcher switching works">
              <p>
                Fire OS has no Play Store and blocks disabling Amazon's launcher, so ATV Optimizer
                leaves Amazon's launcher untouched.
              </p>
              <p>
                Download the official APK from the developer's release page, then install it here.
                The app checks the APK's package name and signing certificate before installing and
                never downloads APKs itself.
              </p>
              <p>
                Turning on the launcher's accessibility service lets it open whenever Amazon's home
                screen appears. This flow hasn't been tested on Fire TV hardware, and Snapshots
                don't capture accessibility settings.
              </p>
            </HelpTip>
          </div>
          {#if !fireOsReadable && !launcherLoading}
            <div class="callout callout-warn launcher-fire-os-unreadable" role="alert">
              <Icon name="warning" size={16} />
              <span>Couldn't read this TV's accessibility settings, so the active launcher is unknown.</span>
              <button class="callout-link" onclick={() => loadLauncher()}>Retry</button>
            </div>
          {/if}
        {:else if isFireOsUnknown}
          <div class="callout callout-warn launcher-fire-os-unknown" role="alert">
            <Icon name="warning" size={16} />
            <span>Couldn't check whether this TV runs Fire OS, so launcher switching is paused.</span>
            <button class="callout-link" disabled={launcherLoading} onclick={() => loadLauncher()}>
              {launcherLoading ? "Checking…" : "Retry"}
            </button>
          </div>
        {/if}
        {#if launchers.length === 0 && !launcherLoading}
          <p class="muted">No launchers loaded.</p>
        {:else}
          <div class="launcher-head">
            <span>Launcher</span><span>State</span><span class="right">Action</span>
          </div>
          <ul class="launcher-list">
            {#each launchers as l}
              {@const isFireOsActive = isFireOs && fireOsReadable && fireOsStatus?.active_launcher === l.entry.package}
              {@const isFireOsRegistered = isFireOs && (fireOsStatus?.registered_launchers ?? []).includes(l.entry.package)}
              {@const isFireOsRestorePending = isFireOs && (fireOsStatus?.restore_pending_launchers ?? []).includes(l.entry.package)}
              {@const isCurrent = isFireOs
                ? fireOsReadable && (isFireOsActive || (l.stock && !fireOsStatus?.active_launcher))
                : isNotFireOs && currentLauncher?.package === l.entry.package}
              {@const busy = launcherActionBusy === l.entry.package}
              {@const stockBlocked = isNotFireOs && l.stock && l.installed && l.enabled && !isCurrent && stockDisableBlocked}
              <li class:is-current={isCurrent}>
                <div class="launcher-ident">
                  <span class="launcher-icon" aria-hidden="true"><Icon name="home" size={18} /></span>
                  <div class="launcher-text">
                    <div class="launcher-name">{l.entry.name}</div>
                    <div class="muted small mono launcher-pkg">{l.entry.package}</div>
                    {#if isFireOs && fireOsReadable && isFireOsRegistered && !isFireOsActive}
                      <p class="small muted">Service registered · not active</p>
                    {:else if isFireOs && fireOsReadable && isFireOsRestorePending}
                      <p class="small muted">Accessibility is still on from an earlier enable</p>
                    {/if}
                    {#if stockBlocked && !busy}
                      <p class="small launcher-blocked" id={`stock-blocked-${l.entry.package}`}>{STOCK_DISABLE_BLOCKED}</p>
                    {/if}
                    {#if launcherSetResult?.package === l.entry.package}
                      <p class="small action-message launcher-set-result" role="status">{launcherSetResult.message}</p>
                    {/if}
                    {#if busy && launcherProgress}
                      <div class="launcher-progress" role="status" aria-live="polite">
                        <span class="spinner" aria-hidden="true"></span>{launcherProgress}…
                      </div>
                    {/if}
                  </div>
                </div>
                <div class="tags">
                  {#if l.stock}
                    <span class="tag stock">STOCK</span>
                  {:else if l.setup_helper}
                    <span class="tag stock">SETUP</span>
                  {:else if l.other}
                    <span class="tag stock">HOME APP</span>
                  {/if}
                  {#if isCurrent}
                    <span class="tag installed">ACTIVE</span>
                  {/if}
                  {#if l.installed}
                    {#if !l.stock && !l.other}<span class="tag installed">INSTALLED</span>{/if}
                    {#if !l.enabled}<span class="tag disabled">DISABLED</span>{/if}
                  {:else}
                    <span class="tag missing">MISSING</span>
                  {/if}
                </div>
                <div class="row-actions">
                  {#if isFireOs}
                    {#if l.stock}
                      <span
                        class="current-default"
                        title="Fire OS keeps Amazon's launcher enabled; ATV Optimizer never disables or replaces it."
                      >Kept enabled</span>
                    {:else if l.entry.fire_os}
                      {#if !fireOsReadable}
                        {#if isFireOsRegistered || l.installed}
                          <button
                            class="small-action subtle"
                            onclick={() => turnOffFireOsLauncher(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Remove only this launcher's accessibility service and leave other services as they are"
                          >{busy ? "Turning off…" : "Turn off"}</button>
                        {:else if isFireOsRestorePending}
                          <button
                            class="small-action subtle"
                            onclick={() => turnOffFireOsLauncher(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Finish restoring accessibility_enabled to off if nothing else needs it"
                          >{busy ? "Finishing undo…" : "Finish undo"}</button>
                        {/if}
                        {#if !l.installed}
                          <button
                            class="small-action subtle"
                            onclick={() => openInBrowser(l.entry.fire_os?.release_url ?? "")}
                            data-tip="Opens the developer's official release page in your browser. Nothing is downloaded by this app."
                            data-tip-align="end"
                          ><Icon name="open_in_new" size={14} /> <span>Get APK</span></button>
                          <button
                            class="small-action"
                            onclick={() => installFireOsLauncherApk(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Pick the downloaded APK to verify its signing certificate and install it over ADB"
                          >{busy ? "Installing…" : "Install APK…"}</button>
                        {/if}
                      {:else if isFireOsActive}
                        <button
                          class="small-action subtle"
                          onclick={() => turnOffFireOsLauncher(l.entry)}
                          disabled={launcherActionBusy !== null}
                          title="Remove only this launcher's accessibility service and leave other services as they are"
                        >{busy ? "Turning off…" : "Turn off"}</button>
                      {:else if isFireOsRegistered}
                        <button
                          class="small-action subtle"
                          onclick={() => turnOffFireOsLauncher(l.entry)}
                          disabled={launcherActionBusy !== null}
                          title="Remove this registered accessibility service"
                        >{busy ? "Turning off…" : "Turn off"}</button>
                        {#if l.installed}
                          <button
                            class="small-action"
                            onclick={() => enableFireOsLauncher(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Turn on this launcher's accessibility service so it may open whenever Amazon's home screen appears"
                          >{busy ? "Turning on…" : "Turn on"}</button>
                        {:else}
                          <button
                            class="small-action subtle"
                            onclick={() => openInBrowser(l.entry.fire_os?.release_url ?? "")}
                            data-tip="Opens the developer's official release page in your browser. Nothing is downloaded by this app."
                            data-tip-align="end"
                          ><Icon name="open_in_new" size={14} /> <span>Get APK</span></button>
                          <button
                            class="small-action"
                            onclick={() => installFireOsLauncherApk(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Pick the downloaded APK to verify its signing certificate and install it over ADB"
                          >{busy ? "Installing…" : "Install APK…"}</button>
                        {/if}
                      {:else if isFireOsRestorePending}
                        <button
                          class="small-action subtle"
                          onclick={() => turnOffFireOsLauncher(l.entry)}
                          disabled={launcherActionBusy !== null}
                          title="Finish restoring accessibility_enabled to off if nothing else needs it"
                        >{busy ? "Finishing undo…" : "Finish undo"}</button>
                        {#if l.installed}
                          <button
                            class="small-action"
                            onclick={() => enableFireOsLauncher(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Turn on this launcher's accessibility service so it may open whenever Amazon's home screen appears"
                          >{busy ? "Turning on…" : "Turn on"}</button>
                        {:else}
                          <button
                            class="small-action subtle"
                            onclick={() => openInBrowser(l.entry.fire_os?.release_url ?? "")}
                            data-tip="Opens the developer's official release page in your browser. Nothing is downloaded by this app."
                            data-tip-align="end"
                          ><Icon name="open_in_new" size={14} /> <span>Get APK</span></button>
                          <button
                            class="small-action"
                            onclick={() => installFireOsLauncherApk(l.entry)}
                            disabled={launcherActionBusy !== null}
                            title="Pick the downloaded APK to verify its signing certificate and install it over ADB"
                          >{busy ? "Installing…" : "Install APK…"}</button>
                        {/if}
                      {:else if !l.installed}
                        <button
                          class="small-action subtle"
                          onclick={() => openInBrowser(l.entry.fire_os?.release_url ?? "")}
                          data-tip="Opens the developer's official release page in your browser. Nothing is downloaded by this app."
                          data-tip-align="end"
                        ><Icon name="open_in_new" size={14} /> <span>Get APK</span></button>
                        <button
                          class="small-action"
                          onclick={() => installFireOsLauncherApk(l.entry)}
                          disabled={launcherActionBusy !== null}
                          title="Pick the downloaded APK to verify its signing certificate and install it over ADB"
                        >{busy ? "Installing…" : "Install APK…"}</button>
                      {:else}
                        {#if !l.enabled}
                          <button
                            class="small-action subtle"
                            onclick={() => enableLauncher(l.entry.package)}
                            disabled={launcherActionBusy !== null}
                            title="pm enable {l.entry.package}"
                          >{busy ? "Enabling…" : "Enable"}</button>
                        {/if}
                        <button
                          class="small-action"
                          onclick={() => enableFireOsLauncher(l.entry)}
                          disabled={launcherActionBusy !== null}
                          title="Turn on this launcher's accessibility service so it may open whenever Amazon's home screen appears"
                        >{busy ? "Turning on…" : "Turn on"}</button>
                      {/if}
                    {:else}
                      <span class="muted small">No Fire OS profile</span>
                    {/if}
                  {:else if !isNotFireOs}
                    <span class="muted small">{launcherLoading ? "Checking…" : "Retry check above"}</span>
                  {:else if !l.installed}
                    <button
                      class="small-action"
                      onclick={() => installLauncherFromStore(l.entry.package)}
                      disabled={launcherActionBusy !== null}
                      title="Opens {l.entry.name}'s Play Store page on the TV; you confirm the install there"
                    >
                      {busy ? "Opening…" : "Open Play Store on TV"}
                    </button>
                  {:else}
                    {#if !l.enabled}
                      <button
                        class="small-action"
                        onclick={() => enableLauncher(l.entry.package)}
                        disabled={launcherActionBusy !== null}
                        title="pm enable {l.entry.package}"
                      >
                        {busy ? "Enabling…" : "Enable"}
                      </button>
                    {/if}
                    {#if !isCurrent && !l.setup_helper}
                      <button
                        class="small-action"
                        onclick={() => setDefaultLauncher(l.entry.package)}
                        disabled={launcherActionBusy !== null}
                        title={l.enabled
                          ? "Set this as the Home app"
                          : "Enable this launcher, then set it as the Home app"}
                      >
                        {busy ? "Setting…" : l.enabled ? "Set as default" : "Enable & set default"}
                      </button>
                    {/if}
                    {#if !isCurrent && l.enabled}
                      <button
                        class="small-action subtle"
                        class:danger={l.stock || l.setup_helper}
                        onclick={() => disableLauncher(l.entry.package)}
                        disabled={launcherActionBusy !== null || stockBlocked}
                        aria-describedby={stockBlocked ? `stock-blocked-${l.entry.package}` : undefined}
                        title={l.stock
                          ? `pm disable-user --user 0 ${l.entry.package} (the TV's stock Home app)`
                          : `pm disable-user --user 0 ${l.entry.package}`}
                      >{busy ? "Disabling…" : "Disable"}</button>
                    {:else if isCurrent}
                      <!-- The reason it cannot be disabled is the callout under
                           this table, so the row states the fact and the page
                           states the why — once, rather than on every row. -->
                      <span
                        class="current-default"
                        title="Disabling the launcher you're currently using would leave the TV with no home screen. Set another launcher as default first."
                      >Current default</span>
                    {/if}
                  {/if}
                  {#if isNotFireOs && l.entry.source_url}
                    <button
                      class="small-action subtle launcher-get"
                      onclick={() => openInBrowser(l.entry.source_url ?? "")}
                      data-tip="Opens the developer's page in your browser. Nothing is downloaded, uninstalled, or changed on the TV."
                      data-tip-align="end"
                      aria-label="Open the developer's page for {l.entry.name} in your browser"
                    ><Icon name="open_in_new" size={14} /> <span>Source site</span></button>
                  {/if}
                  {#if isNotFireOs}
                    {#each l.entry.other_sources ?? [] as url (url)}
                      {@const host = sourcePageHost(url)}
                      {#if host}
                        <button
                          class="small-action subtle launcher-get"
                          onclick={() => openInBrowser(url)}
                          data-tip="Another official page for {l.entry.name}. Opens in your browser; nothing is downloaded, uninstalled, or changed on the TV."
                          data-tip-align="end"
                          aria-label="Open {l.entry.name}'s page on {host} in your browser"
                        ><Icon name="open_in_new" size={14} /> <span>{host}</span></button>
                      {/if}
                    {/each}
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
          {#if isNotFireOs && setupHelper && setupHelperState}
            <div
              class="callout setup-helper-callout"
              class:callout-warn={setupHelperState === "risk"}
              data-setup-helper={setupHelperState}
            >
              <Icon name={setupHelperState === "risk" ? "warning" : "info"} size={16} />
              <span role="status">
                {#if setupHelperState === "off"}
                  Setup Wraith is disabled. Re-enable it briefly if Google asks you to sign in again
                  or you need to pair a remote, then disable it again.
                {:else if setupHelperState === "on"}
                  Google TV's setup helper (Setup Wraith) is on and can take the Home button back
                  after you switch launchers. Disable stock launcher disables it too.
                {:else}
                  Google TV's setup helper (Setup Wraith) is on while the stock launcher is
                  disabled. It will likely take the Home button.
                {/if}
              </span>
              <span class="setup-helper-help">
                <HelpTip label="Setup Wraith">
                  <p>
                    Setup Wraith is Google TV's setup wizard, not a launcher. You don't need to
                    disable it: this app already shows your real launcher as current.
                  </p>
                  <p>
                    Disabling it only helps if the Home button keeps landing on a setup screen. It
                    stays disabled until you re-enable it here, and Android TV needs it for
                    first-time setup, so re-enable it before a factory reset.
                  </p>
                </HelpTip>
              </span>
              {#if setupHelperState === "off"}
                <button
                  class="small-action"
                  onclick={() => enableLauncher(setupHelper.entry.package)}
                  disabled={launcherActionBusy !== null}
                  title="pm enable {setupHelper.entry.package}"
                >Re-enable Setup Wraith</button>
              {:else if setupHelperState === "risk"}
                <button
                  class="small-action"
                  onclick={turnOffSetupHelper}
                  disabled={launcherActionBusy !== null}
                  title="Disables it only if a real launcher is still enabled, then checks Home still lands there"
                >Disable Setup Wraith</button>
              {/if}
            </div>
          {/if}
          {#if isNotFireOs}
            <!-- The board also promises an automatic snapshot here. This app does
                 not take one, so the callout says what is true and points at the
                 tab that does it. -->
            <div class="callout callout-warn launcher-callout">
              <Icon name="warning" size={16} />
              <span>
                Disabling the current Home app without setting a replacement first leaves the
                TV with no home screen. Save a snapshot before you change this.
              </span>
              <button class="callout-link" onclick={() => (activeTab = "snapshot")}>
                Open snapshots
              </button>
            </div>
          {/if}
          <div class="launcher-foot">
            {#if isFireOs}
              <div class="foot-card" data-tip="Catalog launcher active via Fire OS accessibility service">
                <span class="foot-label">Active launcher (accessibility)</span>
                <span class="mono foot-value">
                  {fireOsReadable
                    ? (fireOsStatus?.active_launcher
                        ? (launchers.find((l) => l.entry.package === fireOsStatus?.active_launcher)?.entry.name ?? fireOsStatus.active_launcher)
                        : "Amazon TV Launcher (stock)")
                    : "Couldn't read"}
                </span>
              </div>
            {:else}
              <div class="foot-card" data-tip="What the TV launches when you press Home" title={currentLauncher?.note ?? undefined}>
                <span class="foot-label">Current Home app</span>
                <!-- The device reports a `package/activity` component and the
                     command splits it; the activity alone (".MainActivity")
                     names nothing, so put it back together. -->
                <span class="mono foot-value">
                  {currentLauncher?.package
                    ? currentLauncher.activity
                      ? `${currentLauncher.package}/${currentLauncher.activity}`
                      : currentLauncher.package
                    : "—"}
                </span>
              </div>
            {/if}
          </div>
          {#if isFireOs}
            <FireOsToolsPanel {serial} />
          {/if}
          {#if storeOpened}
            <div class="callout callout-ok launcher-store-callout" role="status">
              <Icon name="check_circle" size={16} />
              <span>
                Opened the Play Store on the TV. Confirm the install there.
                <span class="muted">Checking for {storeOpened.name} every few seconds.</span>
              </span>
              <button class="callout-link" onclick={() => { stopStorePoll(); storeOpened = null; }}>
                Dismiss
              </button>
            </div>
          {/if}
          {#if isNotFireOs}
          {@const pickedStock = launchers.some((l) => l.stock && l.entry.package === homePickerChoice)}
          {@const enabledStock = launchers.some((l) => l.stock && l.enabled)}
          {@const pickedIsHome = homePickerChoice !== "" && currentLauncher?.package === homePickerChoice}
          {@const stockBlocks = homePickerChoice !== "" && stockHoldsHomeFor === homePickerChoice}
          {@const canDisableStock =
            homePickerChoice !== "" && !pickedStock && enabledStock && (pickedIsHome || stockBlocks)}
          {@const stockOffReason = canDisableStock
            ? null
            : homePickerChoice === ""
              ? "Disable stock launcher: pick an app to set as Home first."
              : !enabledStock
              ? "Disable stock launcher: no enabled stock launcher on this TV."
              : pickedStock
                ? "Disable stock launcher: pick the app that should take over, not the stock launcher."
                : "Disable stock launcher becomes available once the app is Home, or if Android says the stock launcher is in the way."}
          <details
            class="home-picker"
            ontoggle={(e) => { if ((e.currentTarget as HTMLDetailsElement).open) void loadHomePicker(); }}
          >
            <summary>Advanced: set another app as Home…</summary>
            <div class="home-picker-body">
              <p class="muted small">
                Try any installed app as Home. Android only accepts apps built to act as a
                home screen, and you'll see a message if it refuses. Setting a Home app never
                disables anything; disabling the stock launcher is a separate step below.
              </p>
              {#if homePickerErr}
                <div class="error">{homePickerErr}</div>
              {/if}
              <div class="home-picker-row">
                <label class="home-picker-field">
                  <span class="foot-label">App</span>
                  <select
                    bind:value={homePickerChoice}
                    disabled={homePickerLoading || homePickerBusy !== null}
                    aria-label="App to set as Home"
                    onchange={() => { homePickerMessage = ""; stockConfirmOpen = false; }}
                  >
                    <option value="">{homePickerLoading ? "Loading apps…" : "Choose an installed app"}</option>
                    {#each homePickerPackages as p (p.package)}
                      <option value={p.package}>{p.name ? `${p.name} — ${p.package}` : p.package}</option>
                    {/each}
                  </select>
                </label>
                <label class="home-picker-field home-picker-activity">
                  <span class="foot-label">Activity (optional)</span>
                  <input
                    class="mono"
                    placeholder=".MainActivity"
                    bind:value={homePickerActivity}
                    disabled={homePickerBusy !== null}
                    aria-label="Activity to register as Home (optional)"
                  />
                </label>
                <button
                  class="small-action"
                  onclick={setHomeFromPicker}
                  disabled={homePickerChoice === "" || homePickerBusy !== null || launcherActionBusy !== null}
                >{homePickerBusy === "set" ? "Setting…" : "Set as Home"}</button>
                <button
                  class="small-action subtle danger"
                  onclick={() => (stockConfirmOpen = true)}
                  disabled={!canDisableStock || homePickerBusy !== null || launcherActionBusy !== null}
                  aria-describedby={stockOffReason ? "stock-off-reason" : undefined}
                  title={canDisableStock ? "Disable the stock launcher so Home goes to the app you picked" : undefined}
                >{homePickerBusy === "stock" ? "Disabling…" : homePickerBusy === "save" ? "Saving snapshot…" : "Disable stock launcher"}</button>
              </div>
              {#if stockOffReason}
                <!-- A disabled button can't be hovered or focused, so the
                     reason it is off is stated beside it. -->
                <p class="muted small home-picker-off" id="stock-off-reason">{stockOffReason}</p>
              {/if}
              {#if stockConfirmOpen}
                <div class="callout callout-warn home-picker-confirm" role="alertdialog" aria-label="Confirm disabling the stock launcher">
                  <Icon name="warning" size={16} />
                  <div class="home-picker-confirm-text">
                    <p class="home-picker-confirm-question">
                      Disable the stock launcher and hand Home to <span class="mono">{homePickerChoice}</span>?
                    </p>
                    <ul>
                      <li>If Home doesn't open it, the stock launcher is re-enabled right away.</li>
                      <li>Re-enable it from the list above anytime.</li>
                      {#if takeoverTurnsOffSetupHelper}
                        <li>
                          Also disables Google TV's setup helper (Setup Wraith), or it takes the Home
                          button back. You may need to re-enable it briefly to sign in to Google again
                          or pair a remote.
                        </li>
                      {/if}
                    </ul>
                    {#if destructiveWarning(device?.support)}
                      <p><strong class="tier-warning">{destructiveWarning(device?.support)}</strong></p>
                    {/if}
                  </div>
                  <span class="home-picker-confirm-actions">
                    <button class="small-action" onclick={() => disableStockFromPicker(true)}>Save snapshot first</button>
                    <button class="small-action subtle danger" onclick={() => disableStockFromPicker(false)}>Disable stock launcher</button>
                    <button class="small-action subtle" onclick={() => (stockConfirmOpen = false)}>Cancel</button>
                  </span>
                </div>
              {/if}
              {#if homePickerMessage}
                <p class="small action-message home-picker-result" class:ok={homePickerOk} role="status">
                  {homePickerMessage}
                </p>
              {/if}
            </div>
          </details>
          {/if}
        {/if}
      {/if}
    </div>
  {:else if activeTab === "apps"}
    <div class="card" role="tabpanel" tabindex={0} id="tabpanel-apps" aria-labelledby="tab-apps">
      <div class="card-header">
        <h2><Icon name="apps" size={20} /> App List for {deviceTypeLabel(device.device_type)}</h2>
        <div class="header-actions">
          <span class="muted">{visibleApps.length} of {apps.length} catalog · {visibleOthers.length} of {otherPackages.length} other</span>
          <button onclick={loadApps} disabled={appsLoading}>
            {appsLoading ? "Loading…" : "Refresh"}
          </button>
        </div>
      </div>
      <div class="app-toolbar">
        <input
          class="app-search"
          placeholder="Search apps by name or package…"
          bind:value={appSearch}
        />
        <label class="app-state-filter">
          Status
          <select bind:value={packageStateFilter}>
            <option value="all">All states</option>
            <option value="enabled">Enabled only</option>
            <option value="disabled">Disabled only</option>
          </select>
        </label>
        <label class="app-state-filter">
          Activity
          <select aria-label="Background activity" bind:value={appActivityFilter}>
            <option value="all">All activity</option>
            <option value="boot">Starts at boot</option>
            <option value="background">Ran in background</option>
          </select>
        </label>
        <label class="inline-check">
          <input type="checkbox" bind:checked={hideNotInstalled} />
          Hide not installed
        </label>
        <label class="inline-check">
          <input type="checkbox" bind:checked={hideDecided} />
          Hide decided
        </label>
        <label class="inline-check">
          <input type="checkbox" bind:checked={showSystemOthers} />
          Show system apps
        </label>
        <RemovalHelp />
      </div>
      {#if appActivityFilter === "boot" && bootReadError}
        <p class="muted small">Couldn't read boot receivers from this TV, so "Starts at boot" is unavailable.</p>
      {:else if appActivityFilter === "background" && recentBgError}
        <p class="muted small">Couldn't read recent background process stats from this TV.</p>
      {/if}
      {#if appsErr}
        <div class="error">{appsErr}</div>
      {/if}
      {#if appsLoading && apps.length === 0}
        <div class="muted">Loading…</div>
      {:else}
        {#if appActionWarning && appActionWarning.message === appActionMessage}
          <div class="warning action-warning" role="alert">
            <strong>{appActionWarning.heading}.</strong> {appActionMessage}
            <button class="dismiss" onclick={() => { appActionMessage = ""; appActionWarning = null; }} data-tip="Dismiss" data-tip-align="end" aria-label="Dismiss"><Icon name="close" size={16} /></button>
          </div>
        {:else if appActionMessage}
          <p class="muted small mono action-message">
            {appActionMessage}
            <button class="dismiss" onclick={() => (appActionMessage = "")} data-tip="Dismiss" data-tip-align="end" aria-label="Dismiss"><Icon name="close" size={16} /></button>
          </p>
        {/if}
        {#if appMutationInFlight && !appActionBusy}
          <p class="muted small mono action-message">Finishing the previous app action…</p>
        {/if}
        {#if clonePkg}
          <div class="clone-panel">
            <span>Copy <code>{clonePkg}</code> to:</span>
            {#each cloneTargets as t (t.serial)}
              <button class="small-action" onclick={() => cloneTo(t)} disabled={cloneBusy}>
                {cloneBusy ? "Copying…" : `${t.name} (${t.serial})`}
              </button>
            {/each}
            <button class="small-action subtle" onclick={() => (clonePkg = null)} disabled={cloneBusy}>
              Cancel
            </button>
          </div>
        {/if}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users need to scroll this table.) -->
        <div class="app-table-scroll" role="region" aria-label="Catalog apps" tabindex="0">
        <table class="app-table">
          <thead>
            <tr>
              <th><span class="sr-only">Details</span></th>
              <th><AppColumnHelp column="app" /></th>
              <!-- A whole paragraph, so it stays a `title`: `data-tip` paints
                   one nowrap line and a paragraph in one line is a page-wide
                   strip. The short version rides alongside it. -->
              <th
                title="Our safety verdict on removing it, and which list it came from — click a row's verdict for the full reason. Anything we can't vouch for needs your explicit confirmation before it can be removed."
                data-tip="Click a row to read the full reason"
              >Safety</th>
              <th class="right"><AppColumnHelp column="ram" /></th>
              <th class="right"><AppColumnHelp column="usage" /></th>
              <th class="controls-start">Actions</th>
            </tr>
          </thead>
          <tbody>
            {#each visibleApps as a (a.package)}
              {@const state = appStates[a.package] ?? null}
              {@const safety = packageSafety[a.package]}
              {@const inUse = !isStaleUsage(appUsage[a.package])}
              {@const ifUnused = recommendation(a, state, safety, installSource(a.package, userInstalled), recCtx)}
              {@const rec = inUse ? recommendation(a, state, safety, installSource(a.package, userInstalled), { ...recCtx, inUse }) : ifUnused}
              {@const kept = keptPackages.has(a.package) && rec.kind !== "restore"}
              {@const canRemove = (state === "enabled" || state === "disabled") && safety?.status === "ready" && !isBlocked(safety.verdict)}
              <AppRow
                name={a.name}
                description={a.optimize_description}
                package={a.package}
                review={a.review && !inUse}
                reviewedAt={a.reviewed_at}
                {state}
                mb={appMemory[a.package]}
                usage={appUsage[a.package]}
                showUsage={state !== "missing"}
                safety={safety?.status === "ready" ? safety.verdict : null}
                safetyStatus={safety?.status ?? "unavailable"}
                safetyUnavailableReason={safety?.status === "unavailable" ? safety.reason : undefined}
                rowClass={rec.kind === "review" && !kept ? "review-flag" : undefined}
                detailOpen={expandedSafety === a.package}
                onToggleDetail={() =>
                  (expandedSafety = expandedSafety === a.package ? null : a.package)}
                details={appDetails(a.package)}
                startsAtBoot={bootPackages?.has(a.package) ?? false}
                recentBackground={recentBgMap[a.package] ?? null}
                backgroundLevel={bgLevelMap[a.package] ?? null}
                onBackgroundChanged={handleBackgroundChanged}
              >
                {#snippet actions()}
                <td class="rec-cell controls-start">
                  <div class="actions-cell">
                    <div class="row-verbs">
                  {#if kept}
                    <!-- The user's own decision, shown exactly like "already
                         disabled": grey, because a decided row should recede.
                         Never teal or lime — those mean verdict and action. -->
                    <span class="muted small done" data-rec="Kept"><Icon name="check" size={14} /> Kept</span>
                    <button
                      class="small-action subtle change-keep"
                      onclick={() => toggleKept(a.package)}
                      data-tip="Undo keeping this app"
                      aria-describedby={`undo-keep-${a.package}`}
                    >Change</button>
                    <span id={`undo-keep-${a.package}`} hidden>Undo keeping {a.name ?? a.package}</span>
                  {:else if rec.kind === "act"}
                    <button
                      class="small-action recommended"
                      class:danger={rec.action === "uninstall"}
                      onclick={() => applyRecommendation(a.package, rec.action)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      title={a.optimize_description}
                      data-rec={rec.label}
                    >
                      {appActionBusy === a.package ? "…" : rec.label}
                    </button>
                  {:else if rec.kind === "review"}
                    <button
                      class="small-action review-action"
                      class:danger={rec.action === "uninstall"}
                      onclick={() => applyRecommendation(a.package, rec.action)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      data-tip="Check the last-used cue, then act if you don't use it"
                      data-rec={rec.label}
                    >
                      {appActionBusy === a.package ? "…" : rec.label}
                    </button>
                  {:else if rec.kind === "restore"}
                    <button
                      class="small-action recommended"
                      onclick={() => reinstallApp(a.package)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      data-tip="Reinstalls a system app still present on /system"
                      data-rec={rec.label}
                    >
                      {appActionBusy === a.package ? "…" : rec.label}
                    </button>
                  {:else if rec.kind === "done"}
                    <span class="muted small done" data-rec={rec.label}><Icon name="check" size={14} /> {rec.label}</span>
                  {:else if rec.kind === "unavailable"}
                    <span class="muted small" data-rec={rec.label}>{rec.label} — refresh to retry</span>
                  {:else}
                    <!-- No recommendation. Not "Keep", which would collide with
                         the Keep button one column over: the same word would
                         mean both "we suggest keeping it" and "I have decided
                         to keep it". -->
                    <span class="muted small" data-rec={rec.label}>{rec.label}</span>
                  {/if}

                  <!-- Still offered for an app in use: it is what lets the
                       person settle the row before the 30 days run out. -->
                  {#if !keptPackages.has(a.package) && state === "enabled" && (rec.kind === "act" || ifUnused.kind === "review")}
                    <button
                      class="small-action subtle"
                      onclick={() => toggleKept(a.package)}
                      data-tip="Mark as one you use — stops being recommended"
                    >Keep</button>
                  {/if}
                  {#if state === "enabled" && canRemove && rec.kind !== "act" && !(rec.kind === "review" && rec.action === "disable")}
                    <button
                      class="small-action subtle"
                      onclick={() => disableApp(a.package)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      data-tip="pm disable-user --user 0"
                    >Disable</button>
                  {/if}
                  <!-- Ordinary store apps (not once Kept), apps the catalog
                       recommends uninstalling (the default is still Disable),
                       and the named sideload recovery path. Defunct alone is
                       not evidence of a working store route. -->
                  {#if canRemove && (((canOfferStoreUninstall(a, recCtx) || (a.uninstall_recommended && isReinstallable(a, recCtx))) && !keptPackages.has(a.package)) || (!isReinstallable(a, recCtx) && canOfferUninstall(a, recCtx))) && !((rec.kind === "act" || rec.kind === "review") && rec.action === "uninstall")}
                    <button
                      class="small-action subtle danger"
                      onclick={() => uninstallApp(a.package)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      data-tip={uninstallOutcome(a.package, a, recCtx).short}
                    >Uninstall</button>
                  {/if}
                  {#if state === "disabled"}
                    <button
                      class="small-action subtle"
                      onclick={() => enableApp(a.package)}
                      disabled={appActionBusy === a.package || appMutationInFlight}
                      data-tip="pm enable"
                    >Enable</button>
                  {/if}
                    </div>
                  <!-- One Actions column, split by a hairline: the decision on
                       the left, the always-available tools on the right as
                       icons. Spelled out in words, the three tools take more
                       width than the package ids and push the App column into
                       truncating them. The legend under the table names them.

                       The tools sit in a fixed three-slot grid, and a tool a
                       row does not have leaves its slot empty rather than
                       shifting the others — so every icon is in the same place
                       on every row and you can travel down the column. -->
                  <span class="tool-sep" aria-hidden="true"></span>
                  <div class="row-tools">
                  {#if state === "missing"}
                    <span class="tool-slot-empty" aria-hidden="true"></span>
                    <span class="tool-slot-empty" aria-hidden="true"></span>
                  {/if}
                  {#if state !== "missing"}
                    <button
                      class="tool-btn"
                      onclick={() => backupApkFor(a.package)}
                      disabled={appActionBusy === a.package}
                      data-tip="Back up this app's APKs to this computer"
                      data-tip-align="end"
                      aria-label={`Back up the APK for ${a.name}`}
                    ><Icon name="download" size={16} /></button>
                    <button
                      class="tool-btn"
                      onclick={() => startClone(a.package)}
                      disabled={appActionBusy === a.package}
                      data-tip="Copy to another TV — app data does not transfer"
                      data-tip-align="end"
                      aria-label={`Copy ${a.name} to another TV`}
                    ><Icon name="swap_horiz" size={16} /></button>
                  {/if}
                  {#if deviceIsFireOs && state !== "missing"}
                    <button
                      class="tool-btn"
                      onclick={() => openAppDetailsOnTv(a.package)}
                      disabled={appActionBusy === a.package}
                      data-tip="Open App Info on the TV (clear cache, permissions, or Amazon Uninstall)"
                      data-tip-align="end"
                      aria-label={`Open App Info for ${a.name} on the TV`}
                    ><Icon name="info" size={16} /></button>
                  {:else if !deviceIsFireOs && a.play_store}
                    <button
                      class="tool-btn"
                      onclick={() => openInPlayStore(a.package)}
                      disabled={appActionBusy === a.package}
                      data-tip="Open on the Play Store on the TV"
                      data-tip-align="end"
                      aria-label={`Open ${a.name} on the Play Store`}
                    ><Icon name="shop" size={16} /></button>
                  {:else}
                    <span class="tool-slot-empty" aria-hidden="true"></span>
                  {/if}
                  </div>
                  </div>
                </td>
                {/snippet}
              </AppRow>
            {/each}
            {#if visibleApps.length === 0}
              <tr><td colspan="6" class="muted">No catalog apps match your filters.</td></tr>
            {/if}
          </tbody>
        </table>
        </div>
        <!-- The board puts the tool legend here rather than in a column head:
             three icons repeated down hundreds of rows only need naming once. -->
        <HelpDetails label="App tools">
          <p class="tool-legend">
            <span><Icon name="download" size={14} /> back up APK</span>
            <span><Icon name="swap_horiz" size={14} /> copy to TV</span>
            <span><Icon name="shop" size={14} /> Play Store</span>
          </p>
        </HelpDetails>

        <div class="other-apps">
          <h3>Everything else {othersLoaded ? `(${visibleOthers.length})` : ""}</h3>
          <HelpDetails label="Other apps help">
            <p class="muted small">
              Installed apps that aren't in the catalog — sideloaded apps (SmartTube etc.)
              get the same <strong>Backup</strong> and <strong>Copy to…</strong> tools.
              Removals here still go through the same safety checks as catalog apps.
              {showSystemOthers ? "Showing system apps too." : "System apps are hidden; check \"Show system apps\" to include them."}
            </p>
          </HelpDetails>
          {#if othersErr}
            <div class="error">
              {othersErr}
              <button class="small-action" onclick={loadOtherPackages} disabled={othersLoading}>Retry other apps</button>
            </div>
          {:else if othersLoading}
            <div class="muted">Loading installed apps…</div>
          {:else if !othersLoaded}
            <p class="muted">Couldn't load other installed apps. Retry to load them.</p>
          {:else if visibleOthers.length === 0}
            <p class="muted">{otherPackages.length === 0 ? "No other apps found." : "Nothing matches your filters."}</p>
          {:else}
            <!-- Same shape as the curated table above it. These are the same
                 kind of row about the same kind of thing, so a reader should
                 not have to learn two layouts on one screen. Type rides with
                 the name as a tag, the way the state pill does. -->
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users need to scroll this table.) -->
            <div class="app-table-scroll" role="region" aria-label="Other apps" tabindex="0">
            <table class="app-table">
              <thead>
                <tr>
                  <th><span class="sr-only">Details</span></th>
                  <th>App</th>
                  <th>Safety</th>
                  <th class="right"><AppColumnHelp column="ram" /></th>
                  <th class="right"><AppColumnHelp column="usage" /></th>
                  <th class="controls-start">Actions</th>
                </tr>
              </thead>
              <tbody>
                {#each visibleOthers as o (o.package)}
                  {@const safety = packageSafety[o.package]}
                  {@const canRemove = othersLoaded && safety?.status === "ready" && !isBlocked(safety.verdict)}
                  {@const removeTip = safety?.status === "ready" && isBlocked(safety.verdict)
                    ? `Protected — ${safety.verdict.reason}`
                    : canRemove ? undefined : "Needs a completed safety check and a current package list"}
                  <AppRow
                    name={o.name ?? o.package}
                    description={o.description ?? undefined}
                    package={o.package}
                    state={o.enabled ? "enabled" : "disabled"}
                    mb={appMemory[o.package]}
                    usage={appUsage[o.package]}
                    safety={safety?.status === "ready" ? safety.verdict : null}
                    safetyStatus={safety?.status ?? "unavailable"}
                    safetyUnavailableReason={safety?.status === "unavailable" ? safety.reason : undefined}
                    extraTag={o.system ? "SYSTEM" : "3RD-PARTY"}
                    extraTagKind={o.system ? "neutral" : "ok"}
                    userInstalled={!o.system}
                    detailOpen={expandedSafety === o.package}
                    onToggleDetail={() =>
                      (expandedSafety = expandedSafety === o.package ? null : o.package)}
                    details={appDetails(o.package)}
                    startsAtBoot={bootPackages?.has(o.package) ?? false}
                    recentBackground={recentBgMap[o.package] ?? null}
                    backgroundLevel={bgLevelMap[o.package] ?? null}
                    onBackgroundChanged={handleBackgroundChanged}
                  >
                    {#snippet actions()}
                    <td class="rec-cell controls-start">
                      <div class="actions-cell">
                        <div class="row-verbs">
                        {#if o.enabled}
                          <button class="small-action subtle" onclick={() => disableOther(o.package)} disabled={appActionBusy === o.package || appMutationInFlight || !canRemove} data-tip={removeTip} data-tip-wrap>Disable</button>
                          <button class="small-action subtle danger" onclick={() => uninstallOther(o.package)} disabled={appActionBusy === o.package || appMutationInFlight || !canRemove} data-tip={removeTip} data-tip-wrap>Uninstall</button>
                        {:else}
                          <button class="small-action subtle" onclick={() => enableOther(o.package)} disabled={appActionBusy === o.package || appMutationInFlight} data-tip="pm enable">Enable</button>
                        {/if}
                        </div>
                        <span class="tool-sep" aria-hidden="true"></span>
                        <div class="row-tools">
                        <button
                          class="tool-btn"
                          onclick={() => backupApkFor(o.package)}
                          disabled={appActionBusy === o.package}
                      data-tip="Back up this app's APKs to this computer"
                      data-tip-align="end"
                          aria-label={`Back up the APK for ${o.name ?? o.package}`}
                        ><Icon name="download" size={16} /></button>
                        <button
                          class="tool-btn"
                          onclick={() => startClone(o.package)}
                          disabled={appActionBusy === o.package}
                      data-tip="Copy to another TV — app data does not transfer"
                      data-tip-align="end"
                          aria-label={`Copy ${o.name ?? o.package} to another TV`}
                        ><Icon name="swap_horiz" size={16} /></button>
                        <span class="tool-slot-empty" aria-hidden="true"></span>
                        </div>
                      </div>
                    </td>
                    {/snippet}
                  </AppRow>
                {/each}
              </tbody>
            </table>
            </div>
            <HelpDetails label="Other app tools">
              <p class="tool-legend">
                <span><Icon name="download" size={14} /> back up APK</span>
                <span><Icon name="swap_horiz" size={14} /> copy to TV</span>
              </p>
            </HelpDetails>
          {/if}
        </div>
      {/if}
    </div>
  {:else if activeTab === "snapshot"}
    <div class="card" role="tabpanel" tabindex={0} id="tabpanel-snapshot" aria-labelledby="tab-snapshot">
      <div class="card-header">
        <div class="header-title">
          <h2><Icon name="history" size={20} /> Snapshot <span class="beta-tag">Beta</span></h2>
          <p class="muted small mono header-sub">
            disabled apps, Home app &amp; system settings for this device
          </p>
        </div>
        <button class="primary" onclick={saveSnapshot} disabled={saveBusy || !!snapshotDeletePath}>
          <Icon name="save" size={16} /> {saveBusy ? "Saving…" : "Save snapshot"}
        </button>
      </div>
      <HelpDetails label="Snapshot contents">
        <p class="muted small snap-explainer">
          A snapshot records which apps are disabled, which catalog apps weren't installed, your Home app and a set of display, audio, HDMI-CEC and screensaver settings. Restore disables any of those apps it finds enabled and restores settings. It never uninstalls, re-enables or reinstalls apps. Fire OS launcher accessibility settings aren't saved; turn them on again from Launcher after restoring. Delete removes only the saved file from this computer.
        </p>
      </HelpDetails>
      {#if saveResult}<p class="muted small">{saveResult}</p>{/if}
      {#if snapshotDeleteMsg}<p class="muted small" role="status">{snapshotDeleteMsg}</p>{/if}
      {#if snapshotDeleteErr}<div class="error" role="alert">{snapshotDeleteErr}</div>{/if}
      {#if snapshotsErr}<div class="error">{snapshotsErr}</div>{/if}

      <div class="snap-layout">
        <div class="snap-col">
      {#if snapshots.length === 0}
        <p class="muted">No snapshots yet. Use the button above to save one.</p>
      {:else}
        <p class="rail-label">Saved · {snapshots.length}</p>
        <ul class="snap-list">
          {#each snapshots as s (s.path)}
            {@const selected = previewPath === s.path}
            {@const sameHw = snapshotMatchesThisHardware(s)}
            {@const driftReport = driftByPath[s.path] ?? null}
            {@const driftErr = driftErrByPath[s.path] ?? null}
            <li class:is-selected={selected}>
              <div class="snap-body">
                <span class="snap-icon" aria-hidden="true"><Icon name="history" size={18} /></span>
                <div class="snap-main">
                  <div class="snap-title">
                    <strong>{s.label ?? s.device_name}</strong>
                    {#if s.label}<span class="muted small">{s.device_name}</span>{/if}
                  </div>
                  <div class="muted small mono snap-meta">
                    {snapTimestamp(s.saved_at)} · {s.disabled_count} disabled ·
                    {s.settings_count} settings · launcher {s.launcher ?? "—"}
                  </div>
                </div>
              </div>
              <span class="snap-actions">
                {#if sameHw}
                  <button
                    class="small-action"
                    onclick={() => checkSnapshotDrift(s)}
                    disabled={saveBusy || previewBusy || applyBusy || !!snapshotDeletePath || !!driftBusyPath}
                    aria-label={`Check for drift on ${s.label ?? s.device_name}`}
                  ><Icon name="compare_arrows" size={14} /> {driftBusyPath === s.path ? "Checking…" : "Check for drift"}</button>
                {/if}
                {#if selected}
                  <span class="tag installed">SELECTED</span>
                {:else}
                  <button class="small-action" onclick={() => previewSnapshot(s.path)} disabled={saveBusy || previewBusy || applyBusy || !!snapshotDeletePath || !!driftBusyPath}>Preview restore</button>
                {/if}
                <button
                  class="small-action danger"
                  onclick={() => deleteSnapshot(s)}
                  disabled={saveBusy || previewBusy || applyBusy || !!snapshotDeletePath || !!driftBusyPath}
                  aria-label={`Delete ${s.filename}`}
                ><Icon name="delete" size={14} /> {snapshotDeletePath === s.path ? "Deleting…" : "Delete"}</button>
              </span>
              {#if driftReport || driftErr}
                <div class="snap-drift-wrap">
                  <SnapshotDriftPanel
                    report={driftReport}
                    error={driftErr}
                    previewDisabled={saveBusy || previewBusy || applyBusy || !!snapshotDeletePath || !!driftBusyPath}
                    onPreviewRestore={() => previewSnapshot(s.path)}
                    onDismiss={() => dismissDrift(s.path)}
                  />
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if preview && previewPath}
        {@const chosen = snapshots.find((s) => s.path === previewPath)}
        {#if chosen}
          <!-- What is inside the thing you picked, before you read what it
               would do — board 11.10's "contents of selection". -->
          <div class="foot-card snap-contents">
            <span class="foot-label">Contents of selection</span>
            <dl class="snap-contents-list">
              <dt>Disabled apps</dt><dd class="mono">{chosen.disabled_count}</dd>
              <dt>Launcher</dt><dd class="mono"><BreakableId text={chosen.launcher ?? "—"} /></dd>
              <dt>Tweak values</dt><dd class="mono">{chosen.settings_count}</dd>
            </dl>
          </div>
        {/if}
      {/if}
        </div>

        <div class="snap-col">
      {#if previewBusy}
        <p class="muted">Building preview…</p>
      {:else if previewErr}
        <div class="error">{previewErr}</div>
      {:else if preview && previewPath && previewSelection}
        {@const draft = previewSelection}
        {@const settingsToWrite = Object.entries(preview.settings_to_write)}
        {@const nowValues = preview.current_values ?? {}}
        {@const snapLauncher = snapshots.find((s) => s.path === previewPath)?.launcher ?? null}
        {@const launcherUnchanged = homeAlreadyMatches(preview, snapLauncher)}
        {@const launcherSkip = launcherSkipReason(preview)}
        {@const totalActionable = countTotalActions(preview)}
        {@const willChange = countSelectedActions(preview, draft)}
        {@const skippedByUser = totalActionable - willChange}
        {@const allSelected = totalActionable > 0 && willChange === totalActionable}
        {@const someSelected = willChange > 0 && willChange < totalActionable}
        {@const selectionLocked = applyBusy || applyResult !== null}
        {@const unchanged =
          preview.packages_already_disabled.length +
          preview.packages_not_installed.length +
          preview.settings_already_set.length +
          preview.packages_kept.length +
          (preview.packages_protected ?? []).length +
          (launcherUnchanged || launcherSkip ? 1 : 0) +
          skippedByUser}
        <p class="rail-label">Restore preview</p>
        {#if preview.cross_device_warning}
          <div class="warning">{preview.cross_device_warning}</div>
        {/if}
        <RefusedSettings keys={preview.settings_refused ?? []} />
        <AbsentSnapshotApps packages={preview.packages_absent_skipped ?? []} />
        <!-- Row per item, as the board has it: what it is now and what this
             snapshot would make it. "Now" is left blank where the device has
             not told us — a preview that guesses is worse than one that says
             it does not know. -->
        <div class="plan-box">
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
                      onchange={() => setAllPreviewSelected(!allSelected)}
                    />
                  {/if}
                </th>
                <th class="plan-item-col">Item</th>
                <th class="plan-now-col">Now</th>
                <th class="plan-next-col">Will become</th>
              </tr>
            </thead>
            <tbody>
              {#each preview.packages_to_disable as pkg (pkg)}
                {@const included = draft.packages.has(pkg)}
                <tr class:plan-noop={!included} class:plan-skipped={!included}>
                  <td class="plan-check-col">
                    <input
                      type="checkbox"
                      checked={included}
                      disabled={selectionLocked}
                      aria-label={`Apply disable ${pkg}`}
                      onchange={() => togglePreviewPkg(pkg)}
                    />
                  </td>
                  <td class="mono"><BreakableId text={pkg} /></td>
                  <td class="plan-now">ENABLED</td>
                  {#if included}
                    <td class="plan-next change">→ DISABLED</td>
                  {:else}
                    <td class="plan-next">→ skipped</td>
                  {/if}
                </tr>
              {/each}
              {#if preview.launcher_to_set}
                {@const included = draft.launcher}
                <tr class:plan-noop={!included} class:plan-skipped={!included} data-plan-item="launcher">
                  <td class="plan-check-col">
                    <input
                      type="checkbox"
                      checked={included}
                      disabled={selectionLocked}
                      aria-label={`Apply Home app ${preview.launcher_to_set}`}
                      onchange={togglePreviewLauncher}
                    />
                  </td>
                  <td class="mono">Home app</td>
                  <td class="plan-now mono"><BreakableId text={preview.current_launcher ?? "—"} /></td>
                  {#if included}
                    <td class="plan-next change mono">→ <BreakableId text={preview.launcher_to_set} /></td>
                  {:else}
                    <td class="plan-next">→ skipped</td>
                  {/if}
                </tr>
              {/if}
              {#each settingsToWrite as [key, value] (key)}
                {@const included = draft.writes.has(key)}
                <tr class:plan-noop={!included} class:plan-skipped={!included}>
                  <td class="plan-check-col">
                    <input
                      type="checkbox"
                      checked={included}
                      disabled={selectionLocked}
                      aria-label={`Apply setting ${key}`}
                      onchange={() => togglePreviewWrite(key)}
                    />
                  </td>
                  <td class="mono"><BreakableId text={key} /></td>
                  <td class="plan-now mono"><BreakableId text={nowValues[key] ?? "UNSET"} /></td>
                  {#if included}
                    <td class="plan-next mono change">→ <BreakableId text={value} /></td>
                  {:else}
                    <td class="plan-next">→ skipped</td>
                  {/if}
                </tr>
              {/each}
              {#each preview.settings_to_delete as key (key)}
                {@const included = draft.deletes.has(key)}
                <tr class:plan-noop={!included} class:plan-skipped={!included}>
                  <td class="plan-check-col">
                    <input
                      type="checkbox"
                      checked={included}
                      disabled={selectionLocked}
                      aria-label={`Apply reset ${key}`}
                      onchange={() => togglePreviewDelete(key)}
                    />
                  </td>
                  <td class="mono"><BreakableId text={key} /></td>
                  <td class="plan-now mono"><BreakableId text={nowValues[key] ?? "—"} /></td>
                  {#if included}
                    <td class="plan-next change">→ DEVICE DEFAULT</td>
                  {:else}
                    <td class="plan-next">→ skipped</td>
                  {/if}
                </tr>
              {/each}
              {#if launcherUnchanged}
                <tr class="plan-noop" data-plan-item="launcher">
                  <td class="plan-check-col"></td>
                  <td class="mono">Home app</td>
                  <td class="plan-now mono"><BreakableId text={preview.current_launcher ?? "—"} /></td>
                  <td class="plan-next">→ <BreakableId text={snapLauncher ?? "—"} /> (no change)</td>
                </tr>
              {:else if launcherSkip}
                <tr class="plan-noop" data-plan-item="launcher">
                  <td class="plan-check-col"></td>
                  <td class="mono">Home app</td>
                  <td class="plan-now mono"><BreakableId text={preview.current_launcher ?? "—"} /></td>
                  <td class="plan-next">→ {launcherSkip}</td>
                </tr>
              {/if}
              {#each preview.packages_kept as kept (kept.package)}
                <tr class="plan-noop" data-plan-item="kept">
                  <td class="plan-check-col"></td>
                  <td class="mono"><BreakableId text={kept.package} /></td>
                  <td class="plan-now">ENABLED</td>
                  <td class="plan-next">→ kept on: {kept.reason}</td>
                </tr>
              {/each}
              {#each preview.packages_protected ?? [] as held (held.package)}
                <tr class="plan-noop" data-plan-item="protected">
                  <td class="plan-check-col"></td>
                  <td class="mono"><BreakableId text={held.package} /></td>
                  <td class="plan-now">ENABLED</td>
                  <td class="plan-next">→ protected, left on: {held.reason}</td>
                </tr>
              {/each}
              {#each preview.settings_already_set as key (key)}
                <tr class="plan-noop">
                  <td class="plan-check-col"></td>
                  <td class="mono"><BreakableId text={key} /></td>
                  <td class="plan-now mono"><BreakableId text={nowValues[key] ?? "UNSET"} /></td>
                  <td class="plan-next mono">→ <BreakableId text={nowValues[key] ?? "DEVICE DEFAULT"} /> (no change)</td>
                </tr>
              {/each}
              {#each preview.packages_already_disabled as pkg (pkg)}
                <tr class="plan-noop"><td class="plan-check-col"></td><td class="mono"><BreakableId text={pkg} /></td><td class="plan-now">DISABLED</td><td class="plan-next">→ DISABLED (no change)</td></tr>
              {/each}
              {#each preview.packages_not_installed as pkg (pkg)}
                <tr class="plan-noop"><td class="plan-check-col"></td><td class="mono"><BreakableId text={pkg} /></td><td class="plan-now">NOT INSTALLED</td><td class="plan-next">→ skipped</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="plan-totals">
          <div class="foot-card">
            <span class="foot-label">Will change</span>
            <span class="mono plan-total">{willChange} item{willChange === 1 ? "" : "s"}</span>
          </div>
          <div class="foot-card">
            <span class="foot-label">Unchanged</span>
            <span class="mono plan-total">{unchanged} item{unchanged === 1 ? "" : "s"}</span>
          </div>
        </div>
        <div class="apply-row">
          <button
            class="primary apply-btn"
            onclick={applySnapshot}
            disabled={applyBusy || !!snapshotDeletePath || !!driftBusyPath || applyResult !== null || willChange === 0}
          >
            {applyBusy
              ? "Restoring…"
              : applyResult
                ? "Restored"
                : skippedByUser > 0
                  ? `Restore selected (${willChange} of ${totalActionable})`
                  : "Restore this snapshot"}
          </button>
          <span class="muted small">
            You can re-enable disabled apps with Emergency recovery on the Overview tab.
          </span>
        </div>
        {#if applyErr || applyResult}
        <div class="preview-box">
          {#if applyErr}
            <ErrorNotice
              error={applyErr}
              action="Restore snapshot"
              support={device?.support}
              device={device?.properties?.model ?? device?.model ?? ""}
            />
          {/if}
          {#if applyResult}
            {@const outcome = splitRestoreFailures(applyResult)}
            <div class="apply-result">
              <p><strong>{applyResult.summary}</strong></p>
              <ul>
                <li><strong>{applyResult.packages_disabled.length}</strong> apps disabled</li>
                {#if outcome.kept.length > 0}
                  <li><PackageOutcomeList label="Kept on:" items={outcome.kept} reasonsLabel="Why they were kept on" /></li>
                {/if}
                {#if outcome.protected.length > 0}
                  <li><PackageOutcomeList label="Protected, left on:" items={outcome.protected} reasonsLabel="Why they are protected" /></li>
                {/if}
                {#if outcome.failed.length > 0}
                  <li><PackageOutcomeList label={`${outcome.failed.length} failed:`} items={outcome.failed.map(failureOutcome)} warn reasonsLabel="Why they failed" /></li>
                {/if}
                {#if applyResult.launcher_message}
                  <li>Launcher: {applyResult.launcher_message}</li>
                {/if}
                <li><strong>{applyResult.settings_written.length}</strong> settings updated</li>
                {#if applyResult.settings_failed.length > 0}
                  <li><PackageOutcomeList label="Settings failed:" items={applyResult.settings_failed.map((entry) => ({ package: entry }))} warn /></li>
                {/if}
              </ul>
            </div>
          {/if}
        </div>
        {/if}
      {:else}
        <p class="rail-label">Restore preview</p>
        <div class="plan-empty">
          <Icon name="history" size={28} />
          <strong>No snapshot selected</strong>
          <span class="small">
            Select one on the left to preview every app and setting it would change,
            and every one it would leave alone, before anything runs.
          </span>
        </div>
      {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- Extracted tabs: mount once on first visit, then toggle visibility so
       their state and fetched data persist across tab switches. -->
  {#if visited.tweaks}
    <div hidden={activeTab !== "tweaks"}>
      <TweaksTab {serial} onSettingsChanged={invalidateDeviceCaches} />
    </div>
  {/if}
  {#if visited.files}
    <div hidden={activeTab !== "files"}>
      <FilesTab {serial} />
    </div>
  {/if}
  {#if visited.sideload}
    <div hidden={activeTab !== "sideload"}>
      <SideloadTab {serial} deviceLabel={device?.name ?? ""} />
    </div>
  {/if}
  {#if visited.remote}
    <div hidden={activeTab !== "remote"}>
      <RemoteTab {serial} active={activeTab === "remote"} deviceType={device?.device_type} {hardwareId} />
    </div>
  {/if}
  {#if visited.media}
    <div hidden={activeTab !== "media"}>
      <MediaTab {serial} resetToken={mediaResetToken} active={activeTab === "media"} />
    </div>
  {/if}
  {#if activeTab === "logs"}
    {#key `${serial}:${pageEpoch}`}
      <LogsTab {serial} resetToken={pageEpoch} active={activeTab === "logs"} />
    {/key}
  {/if}
  {#if visited.shell}
    <div hidden={activeTab !== "shell"}>
      <ShellTab
        {serial}
        active={activeTab === "shell"}
        acknowledged={shellAcknowledged}
        onacknowledge={(next) => {
          shellAcknowledged = next;
          setShellAcknowledged(hardwareId, next);
        }}
        onexecuted={shellExecuted}
      />
    </div>
  {/if}
  {#if visited.optimize}
    <div hidden={activeTab !== "optimize"}>
      <OptimizeTab
        {serial}
        deviceType={device.device_type}
        {appUsage}
        usageStatus={appMeasures.usage.status}
        {appDetails}
        {keptPackages}
        resetToken={optimizeResetToken}
        {pageEpoch}
        active={activeTab === "optimize"}
        onRunStarted={optimizeRunStarted}
        onStatesChanged={resyncAppStates}
        onPlanLoaded={loadAppMemory}
        onSaveSnapshot={saveSnapshot}
        support={device.support ?? null}
        {hardwareId}
        tv={device.properties}
        onOpenLauncher={() => (activeTab = "launcher")}
        homeNow={currentLauncher?.package ?? null}
        fireOsActiveLauncher={fireOsStatus?.active_launcher ?? null}
        launcherRows={launchers}
        isFireOs={deviceIsFireOs}
      />
    </div>
  {/if}
{/if}

{#if snapshotNameRequest}
  <SnapshotNameDialog onSave={(label) => answerSnapshotName(label)} onCancel={() => answerSnapshotName(null)} />
{/if}

<style>
  .launcher-set-result { overflow-wrap: anywhere; white-space: pre-line; max-width: 48rem; }
  .launcher-action-message { white-space: pre-line; }
  .launcher-blocked { margin: 0.3rem 0 0; color: var(--warn); max-width: 48rem; }
  .back-row {
    margin-bottom: 1rem;
  }
  .device-header {
    margin-bottom: 1.2rem;
  }
  .device-header h1 {
    margin: 0;
    font-size: 1.5rem;
  }
  .device-meta {
    color: var(--fg-muted);
    font-size: 0.9rem;
    margin-top: 0.3rem;
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  .serial {
    font-family: var(--mono);
    font-size: 0.85rem;
  }
  /* Overview is two cards, not one: a read-only spec sheet and a destructive
     action. Sharing a card makes the recovery button read as a footnote on the
     device's build id. */
  .overview-stack {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }
  .danger-card {
    border-color: var(--danger-border);
    background: linear-gradient(
      var(--danger-surface),
      var(--danger-surface)
    ), var(--bg-surface);
  }
  .danger-card h2 :global(.msr) {
    color: var(--danger-text);
  }
  /* Board 11.1: the spec sheet takes the width it needs and recovery sits
     beside it, so a destructive action is never buried under a scroll of
     read-only values. */
  .profile-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 22rem;
    gap: 1.25rem;
    align-items: start;
  }
  .profile-side {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  .side-label {
    margin: 0 0 0.1rem;
    font-family: var(--mono);
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  /* Rows rather than a definition list: the values line up in one column and
     each property reads as its own line. */
  .prop-table {
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .prop-row {
    display: grid;
    grid-template-columns: 11rem minmax(0, 1fr);
    gap: 1rem;
    align-items: baseline;
    padding: 0.6rem 0.9rem;
  }
  .prop-row + .prop-row {
    border-top: 1px solid var(--border);
  }
  .prop-row:nth-child(odd) {
    background: var(--bg-surface-2);
  }
  .prop-label {
    color: var(--fg-muted);
    font-size: 0.85rem;
  }
  .prop-value {
    overflow-wrap: anywhere;
  }
  .prop-note {
    margin-top: 0.7rem;
  }
  .danger-card {
    border-color: var(--danger-border);
    background: linear-gradient(var(--danger-surface), var(--danger-surface)),
      var(--bg-surface);
  }
  .danger-card h2 :global(.msr) {
    color: var(--danger-text);
  }
  .recovery-run {
    width: 100%;
    margin-top: 0.9rem;
  }
  .recovery-caption {
    margin: 0.5rem 0 0;
    text-align: center;
    font-size: 0.74rem;
  }
  @media (max-width: 1100px) {
    .profile-layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  /* Marks a row we could not match to an installed package, so a reader can
     tell "no rule covered this app" apart from "this is not an app". */
  .unconfirmed {
    margin-left: 0.45rem;
    padding: 0.05rem 0.35rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface-2);
    color: var(--fg-muted);
    font-family: var(--sans);
    font-size: 0.68rem;
    white-space: nowrap;
  }
  .tabs button.far {
    margin-left: auto;
  }
  .health-stack {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }
  /* Memory takes the wide column, inverting the board: its Process cells carry
     forty-to-seventy-character package ids, which wrap on every row in a
     narrow rail. */
  .health-grid {
    display: grid;
    grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
    gap: 1.25rem;
    align-items: start;
  }
  .health-col {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    min-width: 0;
  }
  .health-memory {
    min-width: 0;
  }
  .av-grid {
    display: grid;
    grid-template-columns: 1fr 1px 1fr;
    gap: 1rem;
    align-items: start;
  }
  .av-block {
    min-width: 0;
  }
  .av-block h3 {
    margin-top: 0;
  }
  .av-rule {
    align-self: stretch;
    background: var(--border);
  }
  .av-primary {
    font-family: var(--mono);
    font-size: 1.3rem;
    font-weight: 600;
    line-height: 1.15;
  }
  .av-audio {
    font-size: 1rem;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .av-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin-top: 0.45rem;
  }
  /* Facts about the panel, not verdicts — no status colour. */
  .av-chip {
    font-family: var(--mono);
    font-size: 0.72rem;
    padding: 0.1rem 0.45rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface-2);
    color: var(--fg-secondary);
    white-space: nowrap;
  }
  /* Board 11.2's header: a status pill that states whether the numbers are
     moving, then the control that changes it. The pill is never lime — it
     reports, it does not invite a press. */
  .health-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 1rem;
    flex-wrap: wrap;
    margin-bottom: 1rem;
  }
  .live-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.25rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    font-family: var(--mono);
    font-size: 0.75rem;
    color: var(--fg-muted);
  }
  .live-pill.on {
    border-color: color-mix(in srgb, var(--ok) 35%, transparent);
    color: var(--ok);
  }
  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }
  /* No min-height: a card with no bar (Swap, which reports a figure and
     nothing to scale it against) is not padded out to match the ones that
     have one. */
  .stat-card {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    padding: 0.75rem 0.85rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-surface-2);
    min-width: 0;
  }
  .stat-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.6rem;
  }
  .stat-title {
    font-weight: 600;
  }
  /* The help trigger sits on the card title; the title keeps the card's type. */
  .stat-title :global(.help-title) {
    font-size: inherit;
    font-weight: inherit;
  }
  /* Keep the full-size target without making this card's title row taller
     than its neighbours', so the figures stay level across the row. */
  .stat-title :global(.help-trigger) {
    margin-block: -0.3rem;
  }
  /* The used/total caption on RAM and Storage. It sits beside the card title
     and is sized as a value, not a footnote: the pair of numbers is the card's
     whole point. */
  .stat-figure {
    font-size: 0.9rem;
    color: var(--fg-secondary);
    white-space: nowrap;
  }
  .stat-big {
    font-size: 1.6rem;
    font-weight: 600;
    line-height: 1;
  }
  /* The figure carries the tone, not a separate badge: it is the thing being
     read, and a number that is fine looks exactly like one that is not until
     it is coloured. */
  .stat-big.warn {
    color: var(--warn);
  }
  .stat-big.danger {
    color: var(--danger);
  }
  /* Visually hidden, still announced — the caret column has no visible head. */
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .tip-wrap {
    text-decoration: underline dotted;
    text-underline-offset: 0.2em;
    cursor: help;
  }
  .tip-wrap::after {
    white-space: normal;
    width: 15rem;
    line-height: 1.4;
    text-align: left;
  }
  .stat-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 0.6rem;
    margin-top: auto;
    font-size: 0.72rem;
    color: var(--fg-muted);
  }
  .diag-feedback {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.25rem;
    margin-top: 0.6rem;
    color: var(--fg-secondary);
  }
  .diag-cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(22rem, 1fr));
    gap: 1.25rem;
    align-items: start;
  }
  .diag-card {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    min-width: 0;
  }
  .diag-card h2 {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    margin: 0;
  }
  .diag-header-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem;
    align-items: center;
  }
  .diag-verdict {
    display: flex;
    align-items: flex-start;
    gap: 0.65rem;
    padding: 0.75rem 0.85rem;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-surface-2);
  }
  .diag-verdict-icon {
    display: inline-flex;
    align-items: center;
    margin-top: 0.08rem;
  }
  .diag-verdict-body {
    min-width: 0;
  }
  .diag-verdict-body p {
    margin: 0.2rem 0 0;
  }
  .diag-verdict--ok {
    border-color: color-mix(in srgb, var(--ok) 40%, transparent);
    color: var(--fg-primary);
  }
  .diag-verdict--ok .diag-verdict-icon {
    color: var(--ok);
  }
  .diag-verdict--warn {
    border-color: var(--warn-border);
    background: var(--warn-surface);
  }
  .diag-verdict--warn .diag-verdict-icon {
    color: var(--warn);
  }
  .diag-verdict--problem {
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }
  .diag-verdict--problem .diag-verdict-icon {
    color: var(--danger-text);
  }
  .diag-metrics {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
    gap: 0.5rem 0.9rem;
    margin: 0;
  }
  .diag-metric {
    min-width: 0;
  }
  .diag-metric dt {
    color: var(--fg-muted);
    font-size: 0.72rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .diag-metric dd {
    margin: 0.15rem 0 0;
    overflow-wrap: anywhere;
  }
  .diag-uptime-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem 1rem;
    align-items: baseline;
  }
  .diag-crash-list {
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
  }
  .diag-crash-row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.6rem;
    padding: 0.55rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface-2);
  }
  .diag-crash-info {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
    flex: 1 1 13rem;
  }
  .diag-pkg,
  .diag-path {
    overflow-wrap: anywhere;
  }
  .diag-crash-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
  }
  .diag-size {
    white-space: nowrap;
    color: var(--fg-secondary);
  }
  .diag-status {
    margin: 0;
  }
  .diag-outcome-list {
    margin: 0;
    padding-left: 1.2rem;
  }
  .error-text {
    color: var(--danger-text);
  }
  .net-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.85rem;
  }
  .net-table th {
    padding: 0.4rem 0.2rem;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
    font-weight: 500;
    font-size: 0.72rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    text-align: left;
  }
  .net-table td {
    padding: 0.45rem 0.2rem;
    border-bottom: 1px solid var(--border);
  }
  .net-table tr:last-child td {
    border-bottom: none;
  }
  .net-table th.right,
  .net-table td.right {
    text-align: right;
  }
  .trim-note {
    margin: 0.3rem 0 0;
  }
  /* An outlier package id must never widen the table. */
  .mem-table .pkg {
    max-width: 0;
    overflow-wrap: anywhere;
  }
  /* Memory and Suggestion shrink to their content so the package id gets the
     rest; otherwise the spare width goes to the pills and the id breaks mid-word. */
  .mem-table td.num,
  .mem-table td.suggestion-cell,
  .mem-table th:first-child,
  .mem-table th:last-child {
    width: 1%;
    white-space: nowrap;
  }
  .mem-table tr.mem-row-link {
    cursor: pointer;
  }
  .mem-table tr.mem-row-link:hover {
    background: color-mix(in srgb, var(--fg-primary) 4%, transparent);
  }
  .mem-open {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
    cursor: pointer;
  }
  /* A long name wraps in its own box, so the pids keep one column. In a cell
     too narrow for both, every row puts its pid on a line below. */
  .mem-name {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 0.45rem;
  }
  .mem-open,
  .mem-unnamed {
    flex: 1 1 10rem;
    min-width: 0;
  }
  .mem-unnamed .unconfirmed {
    margin-left: 0;
  }
  .mem-pid {
    flex: none;
    color: var(--fg-muted);
    font-size: 0.75rem;
    white-space: nowrap;
  }
  .mem-open:hover {
    background: none;
    color: var(--accent);
    text-decoration: underline;
  }
  /* The App List's recommendation, as words rather than a verdict chip: it is
     advice about an action, and the verdict chip vocabulary is reserved for
     how safe that action is. Amber is "look at this first", as it is on a
     review row; everything that needs nothing recedes. */
  .suggestion {
    display: inline-block;
    padding: 0.1rem 0.5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    font-size: 0.75rem;
    white-space: nowrap;
    color: var(--fg-secondary);
  }
  .suggestion--act {
    color: var(--fg-primary);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .suggestion--review,
  .suggestion--unavailable {
    color: var(--warn);
    background: var(--warn-surface);
    border-color: var(--warn-border);
  }
  .suggestion--done,
  .suggestion--keep,
  .suggestion--restore {
    color: var(--fg-muted);
  }
  @media (max-width: 1100px) {
    .health-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  /* Fit as many as the width allows rather than dropping to a fixed three and
     orphaning the fifth on a row of its own. They sit straight on the page: a
     card around them would put a border around five bordered things. */
  .stat-tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
    gap: 0.6rem;
    margin: 0;
    align-items: stretch;
  }
  .stat-pending {
    color: var(--fg-muted);
  }
  .stat-icon.danger {
    color: var(--danger-text);
  }
  .stat-unit {
    margin-left: 0.15rem;
    font-size: 0.8rem;
    font-weight: 500;
    color: var(--fg-muted);
  }
  .back-btn,
  .reboot-btn,
  .done {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  .tabs {
    display: flex;
    /* Stretch, not centre: every tab takes the tallest tab's height, so the
       active underline stays on one line even when a tab carries a tag. */
    align-items: stretch;
    gap: 0.2rem;
    margin-bottom: 1rem;
    border-bottom: 1px solid var(--border);
    padding-bottom: 0;
    /* Thirteen tabs do not always fit. Scrolling the strip is the honest
       failure: wrapping "Install APK" onto two lines makes one tab twice the
       height of its neighbours and shoves the underline off the baseline. */
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .tabs button {
    flex: none;
    white-space: nowrap;
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    background: transparent;
    padding: 0.5rem 0.6rem;
  }
  .tabs.more-right {
    mask-image: linear-gradient(to right, #000 calc(100% - 3rem), transparent);
  }
  .tabs.more-left {
    mask-image: linear-gradient(to left, #000 calc(100% - 3rem), transparent);
  }
  .tabs.more-left.more-right {
    mask-image: linear-gradient(
      to right,
      transparent,
      #000 3rem,
      #000 calc(100% - 3rem),
      transparent
    );
  }
  .tabs button.active {
    color: var(--accent);
    border-bottom-color: var(--accent);
  }
  /* Usage meters, as on the mobile Diagnostics screen: a number alone
     makes you do the arithmetic, a bar tells you at a glance. Desktop tokens
     rather than mobile's, so it matches the rest of this app. */
  .meter-value {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    align-items: baseline;
    max-width: 22rem;
  }
  .meter {
    max-width: 22rem;
    margin-top: 0.3rem;
    height: 6px;
    border-radius: var(--radius-xs);
    background: var(--bg-inset);
    overflow: hidden;
  }
  .meter-fill {
    height: 100%;
    border-radius: var(--radius-xs);
    transition: width 0.3s ease;
  }
  /* Solid, not a gradient: in light --accent and --accent-strong are dark
     olive and lime, and a gradient between them makes one bar look like two
     different states. --accent is the readable one against the track in both
     themes. */
  .meter-fill.ok {
    background: var(--accent);
  }
  .meter-fill.warn {
    background: var(--warn);
  }
  .meter-fill.danger {
    background: var(--danger);
  }
  .net-name {
    color: var(--fg-muted);
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.9rem;
  }
  th, td {
    text-align: left;
    padding: 0.5rem 0.6rem;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  th.right {
    text-align: right;
    /* "Last used" is two words over a one-line column of values. */
    white-space: nowrap;
  }
  th.center, td.center {
    text-align: center;
  }
  /* Everything right of this line does something; everything left of it tells
     you something. One rule down the whole table rather than a tinted column,
     which becomes a stripe over three hundred rows. */
  .app-table-scroll {
    max-width: 100%;
    overflow-x: auto;
  }
  .app-table-scroll:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  /* A scroll region clips and measures its tooltips: a hidden one must not
     widen it, and the header's open downward to stay inside it. */
  .app-table-scroll :global([data-tip]:not(:hover):not(:focus-visible)::after) {
    display: none;
  }
  .app-table-scroll thead :global([data-tip]::after) {
    bottom: auto;
    top: calc(100% + 6px);
  }
  .app-table {
    min-width: 48rem;
  }
  .app-table .controls-start {
    border-left: 1px solid var(--border);
    padding-left: 1rem;
  }
  /* Carries the eye from the app name across to its controls — the columns are
     far apart on a 1280px window. */
  .app-table tbody tr:hover td {
    background: var(--bg-inset);
  }
  /* One Actions column, per board 11.5: the decision, a hairline, then the
     tools. The hairline is what separates "change this app" from "do something
     with this app" without spending a whole column heading on it.

     The flex goes on the inner div and NEVER on the <td>. A flex table cell
     drops out of table layout and sizes to its own content, so its
     border-bottom lands a dozen pixels above the other cells' — one row
     divider drawn at two different heights. */
  .app-table .actions-cell {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
    justify-content: space-between;
  }
  /* Keep each button readable while status text wraps at enlarged text sizes. */
  .app-table .actions-cell button {
    white-space: nowrap;
  }
  .app-table .row-verbs > .muted,
  .app-table .row-verbs > .done {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .app-table .row-verbs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
    flex: 1 1 12rem;
    min-width: min(100%, 12rem);
  }
  /* Three fixed slots, so an icon is in the same place on every row and the
     column can be read straight down. A row without a Play Store link leaves
     that slot empty instead of sliding the other two across. */
  .app-table .row-tools {
    display: grid;
    grid-template-columns: repeat(3, 2rem);
    justify-items: center;
    align-items: center;
    flex: none;
  }
  .tool-slot-empty {
    display: block;
    width: 2rem;
  }
  /* The verb buttons keep their own spacing rule; inside a flex row their
     margin-right would double up with the gap. */
  .app-table .actions-cell .small-action {
    margin-right: 0;
  }
  .app-table .actions-cell .done {
    margin-right: 0;
  }
  .tool-sep {
    align-self: stretch;
    width: 1px;
    margin: 0.15rem 0.3rem;
    background: var(--border);
  }
  /* Icon-only, because the three words cost more width than the package ids
     they would squeeze out. Every one keeps its title and aria-label, and the
     legend under the table spells them out. */
  .tool-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.3rem;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--fg-muted);
    cursor: pointer;
  }
  .tool-btn:hover:not(:disabled) {
    border-color: var(--border);
    background: var(--bg-button-hover);
    color: var(--fg-primary);
  }
  .tool-legend {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 1rem;
    margin-top: 0.5rem;
    font-family: var(--mono);
    font-size: 0.72rem;
    color: var(--fg-muted);
  }
  .tool-legend span {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .app-table .rec-cell .small-action {
    margin-right: 0.3rem;
  }
  .app-table .rec-cell .done {
    display: inline-block;
    margin-right: 0.5rem;
  }
  th {
    color: var(--fg-muted);
    font-weight: 500;
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  td.num {
    font-family: var(--mono);
    text-align: right;
    width: 100px;
  }
  td.num.warn { color: var(--danger-strong); }
  td.num.caution { color: var(--warn); }
  td.pkg {
    font-family: var(--mono);
    font-size: 0.85rem;
  }
  .small {
    font-size: 0.82rem;
  }
  .mono {
    font-family: var(--mono);
  }
  /* Three columns, as board 11.4 has it: who, what state, what you can do.
     Sharing a flex row with the buttons, a row with three state tags would
     push its own actions off the edge. */
  .launcher-head,
  .launcher-list li {
    display: grid;
    /* The action column takes what the name and state leave, up to the four
       buttons a launcher that isn't the current one can have. */
    grid-template-columns: minmax(0, 1fr) auto minmax(0, clamp(20rem, 100cqi - 30rem, 27rem));
    align-items: center;
    gap: 1rem;
  }
  .launcher-head {
    padding: 0 0.6rem 0.5rem;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .launcher-head .right {
    text-align: right;
  }
  .launcher-list {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .launcher-list li {
    padding: 0.7rem 0.6rem;
    border-bottom: 1px solid var(--border);
  }
  /* The row you are actually running gets the tint; everything else recedes. */
  .launcher-list li.is-current {
    background: var(--accent-surface);
  }
  .launcher-list li.is-current .launcher-icon {
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--accent);
  }
  .launcher-ident {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-width: 0;
  }
  .launcher-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.4rem;
    height: 2.4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    color: var(--fg-muted);
  }
  .launcher-text {
    min-width: 0;
  }
  .launcher-pkg {
    overflow-wrap: anywhere;
  }
  .launcher-name {
    font-weight: 600;
  }
  #tabpanel-launcher {
    container-type: inline-size;
  }
  @container (max-width: 44rem) {
    .launcher-head {
      display: none;
    }
    .launcher-list li {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 0.5rem 0.75rem;
    }
    .launcher-ident {
      grid-column: 1 / -1;
    }
    .launcher-list .tags {
      justify-content: flex-start;
    }
    .launcher-list .row-actions button {
      white-space: normal;
      overflow-wrap: anywhere;
    }
  }
  .launcher-callout {
    margin-top: 1rem;
  }
  /* One reference panel: what the TV actually resolved. */
  .launcher-foot {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(18rem, 1fr));
    gap: 1rem;
    margin-top: 1rem;
  }
  .launcher-store-callout {
    margin-top: 1rem;
    align-items: center;
  }
  .home-picker {
    margin-top: 1rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }
  .home-picker summary {
    padding: 0.7rem 0.9rem;
    cursor: pointer;
    font-size: 0.85rem;
    color: var(--fg-secondary);
  }
  .home-picker-body {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 0 0.9rem 0.9rem;
  }
  .home-picker-body > p {
    margin: 0;
  }
  .home-picker-row {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 0.6rem;
  }
  .home-picker-field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    flex: 1 1 18rem;
    min-width: 0;
  }
  .home-picker-field select {
    width: 100%;
  }
  /* One height for the select, the input and both buttons: the row aligns
     bottoms, so a taller select would lift its label off the Activity label and
     leave the short buttons below the fields' centre line. */
  .home-picker-field select,
  .home-picker-field input,
  .home-picker-row > button {
    box-sizing: border-box;
    height: 2.25rem;
  }
  .home-picker-activity {
    flex: 0 1 11rem;
  }
  .home-picker-confirm {
    align-items: center;
    flex-wrap: wrap;
  }
  .home-picker-confirm-text {
    flex: 1 1 20rem;
    min-width: 0;
  }
  .home-picker-confirm-text p {
    margin: 0;
  }
  .home-picker-confirm-question {
    font-weight: 550;
  }
  .home-picker-confirm-text ul {
    margin: 0.35rem 0;
    padding-left: 1.2rem;
  }
  .home-picker-confirm-text li + li {
    margin-top: 0.2rem;
  }
  .home-picker-confirm-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
  }
  .setup-helper-help :global(.help-title) {
    font-size: 0.85rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .home-picker-off {
    margin: 0;
  }
  .home-picker-result {
    margin: 0;
    color: var(--fg-secondary);
  }
  .home-picker-result.ok {
    color: var(--ok);
  }
  /* Keeps the Get link on the row rather than below it when the actions wrap. */
  .launcher-get {
    white-space: nowrap;
  }
  /* The subtitle carries a second thought, so it wraps onto its own line
     on a narrow window instead of pushing the Refresh button off the card. */
  .launcher-sub {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.15rem 0.6rem;
  }
  .foot-card {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.8rem 1rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-inset);
    min-width: 0;
  }
  .foot-label {
    font-size: 0.72rem;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--fg-muted);
  }
  .foot-value {
    font-size: 0.85rem;
    overflow-wrap: anywhere;
  }
  .current-default {
    padding: 0.3rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    color: var(--fg-muted);
    font-size: 0.8rem;
    white-space: nowrap;
    cursor: default;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
  .tag {
    font-size: 0.7rem;
    padding: 0.15rem 0.5rem;
    border-radius: var(--radius-sm);
    letter-spacing: 0.04em;
  }
  .tag.installed { background: var(--ok-surface); color: var(--ok); }
  .tag.review { background: var(--bg-button); border: 1px solid var(--border); color: var(--fg-muted); }
  .tag.stock { background: var(--bg-muted); color: var(--accent); }
  .tag.missing { background: var(--bg-muted); color: var(--fg-faint); }
  .tag.disabled { background: var(--warn-surface-2); color: var(--warn); }
  .beta-tag {
    margin-left: 0.35rem;
    padding: 0.05rem 0.35rem;
    border-radius: var(--radius-sm);
    background: var(--warn-surface-2);
    color: var(--warn);
    font-size: 0.62rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    vertical-align: middle;
  }
  .warning {
    background: var(--warn-surface);
    border: 1px solid var(--warn-border);
    color: var(--warn);
    padding: 0.7rem 1rem;
    border-radius: var(--radius-md);
    margin: 0.8rem 0;
    font-size: 0.9rem;
  }
  .warning code {
    background: var(--bg-inset);
    padding: 0.1rem 0.3rem;
    border-radius: var(--radius-xs);
  }
  .error {
    background: var(--danger-surface);
    color: var(--danger-text);
    padding: 0.7rem 1rem;
    border-radius: var(--radius-md);
    font-family: var(--mono);
    font-size: 0.85rem;
  }
  /* What you have on the left, what applying it would do on the right —
     board 11.10 — so choosing a snapshot never scrolls the thing you are
     choosing out of view. */
  .snap-explainer {
    margin: 0.25rem 0 0;
    max-width: 44rem;
    line-height: 1.5;
  }
  .snap-layout {
    display: grid;
    grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
    gap: 1.5rem;
    align-items: start;
    margin-top: 1rem;
  }
  .snap-col {
    min-width: 0;
  }
  .snap-list {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .snap-list li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    padding: 0.7rem 1rem;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    margin-bottom: 0.5rem;
  }
  /* The one you are previewing, tinted — the plan on the right belongs to it. */
  .snap-list li.is-selected {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-surface);
  }
  .snap-list li.is-selected .snap-icon {
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
    color: var(--accent);
  }
  .snap-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.4rem;
    height: 2.4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-inset);
    color: var(--fg-muted);
  }
  .snap-contents {
    margin-top: 1rem;
  }
  /* The value column shrinks and wraps, so a long launcher id stays inside
     the card at larger text sizes. */
  .snap-contents-list {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.35rem 1rem;
    margin: 0;
  }
  .snap-contents-list dt {
    color: var(--fg-secondary);
  }
  .snap-contents-list dd {
    margin: 0;
    text-align: right;
    overflow-wrap: anywhere;
  }
  /* Row per item: what it is now, what this snapshot makes it. */
  .plan-box {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-inset);
    overflow: hidden;
  }
  /* Fixed columns: under auto layout one long value (a screensaver component,
     a Home app id) claimed most of the width, squeezed Item to a few letters
     and pushed Will become out of the box. Ids carry <wbr> after their dots,
     so they wrap on those and break mid-word only as a last resort. */
  .plan-table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-size: 0.8rem;
  }
  .plan-check-col {
    width: 2.3rem;
    text-align: center;
    padding-inline: 0.4rem !important;
  }
  .plan-check-col input[type="checkbox"] {
    width: 1rem;
    height: 1rem;
    accent-color: var(--accent);
    cursor: pointer;
    vertical-align: middle;
  }
  .plan-item-col {
    width: 40%;
  }
  .plan-now-col {
    width: 24%;
  }
  .plan-skipped td:nth-child(2) {
    text-decoration: line-through;
  }
  .snap-drift-wrap {
    flex: 1 0 100%;
    min-width: 0;
  }
  .plan-table th {
    padding: 0.5rem 0.9rem;
    border-bottom: 1px solid var(--border);
  }
  .plan-table td {
    padding: 0.45rem 0.9rem;
    border-bottom: 1px solid var(--border);
    overflow-wrap: anywhere;
  }
  .plan-table tr:last-child td {
    border-bottom: none;
  }
  .plan-now,
  .plan-next {
    font-size: 0.75rem;
    letter-spacing: 0.04em;
  }
  .plan-next.change {
    color: var(--ok);
  }
  /* A no-op is still information, so it stays on the list — just quieter. */
  .plan-noop td {
    color: var(--fg-muted);
  }
  .plan-totals {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
    margin-top: 1rem;
  }
  .plan-total {
    font-size: 1.3rem;
    font-weight: 600;
  }
  .apply-btn {
    width: 100%;
    justify-content: center;
    padding-block: 0.7rem;
  }
  .snap-body {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex: 1 1 20rem;
    min-width: 0;
  }
  .snap-main { flex: 1; min-width: 0; }
  .snap-title {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
    margin-bottom: 0.2rem;
  }
  .snap-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.4rem;
    align-items: center;
    min-width: 0;
    max-width: 100%;
    margin-left: auto;
  }
  .snap-meta {
    overflow-wrap: anywhere;
  }
  .plan-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
    padding: 3rem 1.5rem;
    border: 1px dashed var(--border);
    border-radius: var(--radius-lg);
    text-align: center;
    color: var(--fg-muted);
  }
  .plan-empty strong {
    color: var(--fg-secondary);
  }
  @media (max-width: 1100px) {
    .snap-layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .preview-box {
    margin-top: 1rem;
    padding: 1rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .preview-box ul {
    margin: 0.4rem 0;
    padding-left: 1.2rem;
  }
  .header-actions {
    display: flex;
    gap: 0.8rem;
    align-items: center;
  }
  .live-refresh {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.85rem;
    color: var(--fg-secondary);
    cursor: pointer;
  }
  .row-actions {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    flex-wrap: wrap;
  }
  /* Right-aligned under an "Action" heading that is itself right-aligned. */
  .launcher-list .row-actions {
    justify-content: flex-end;
  }
  /* Title over a mono subtitle, as every board 11.x header has it. */
  .header-title {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }
  .header-title h2 {
    margin: 0;
  }
  .header-sub {
    margin: 0;
  }
  .small-action {
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
  }
  .small-action.danger {
    background: var(--bg-button);
    border-color: var(--danger-surface);
    color: var(--danger-strong);
  }
  .small-action.danger:hover {
    background: var(--danger-surface);
    color: var(--danger-surface-text);
    border-color: var(--danger-strong);
  }
  .small-action.recommended {
    background: var(--accent-strong);
    color: var(--accent-ink);
    border-color: var(--accent);
    font-weight: 500;
  }
  .small-action.recommended:hover:not(:disabled) {
    background: var(--accent-strong-hover);
  }
  .small-action.recommended.danger {
    background: var(--danger-surface);
    border-color: var(--danger-strong);
    color: var(--danger-surface-text);
  }
  .small-action.recommended.danger:hover:not(:disabled) {
    background: var(--danger-border);
  }
  /* Review (remove-if-unused): optional, not a default — calm neutral border
     for safe apps so amber warns stay reserved for actual trade-offs. */
  .small-action.review-action {
    border-color: var(--fg-muted);
    color: var(--fg-primary);
  }
  .small-action.review-action.danger {
    border-color: var(--danger-strong);
    color: var(--danger-strong);
  }
  .small-action.subtle {
    background: transparent;
    border-color: var(--border);
    color: var(--fg-muted);
  }
  .small-action.subtle:hover:not(:disabled) {
    background: var(--bg-button);
    color: var(--fg-secondary);
  }
  .action-message {
    margin-top: 0.4rem;
    padding: 0.4rem 0.6rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    word-break: break-word;
  }
  .link-button {
    background: none;
    border: none;
    padding: 0;
    font: inherit;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
  }
  .launcher-progress {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    margin-top: 0.35rem;
    color: var(--accent);
    font-size: 0.8rem;
    font-weight: 500;
  }
  .spinner {
    width: 0.8rem;
    height: 0.8rem;
    flex: none;
    display: inline-block;
    vertical-align: -0.12em;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: launcher-spin 0.7s linear infinite;
  }
  /* Inline wrapper so a spinner + label sit centred inside a button. */
  .busy {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  @keyframes launcher-spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
  }
  .dismiss {
    margin-left: 0.5rem;
    padding: 0 0.3rem;
    background: none;
    border: none;
    color: var(--fg-muted);
    cursor: pointer;
    font-size: 0.75rem;
  }
  .dismiss:hover {
    color: var(--fg-primary);
  }
  /* The meta line sits below this row rather than inside its left column, so
     the title and the actions are the only two things in it and can simply be
     centred on each other. */
  .device-title-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }
  .device-header-actions {
    display: flex;
    flex-wrap: wrap;
    max-width: 100%;
    gap: 0.5rem;
    align-items: center;
    flex-shrink: 0;
  }
  .reboot-wrap {
    position: relative;
  }
  .reboot-menu {
    position: absolute;
    top: 100%;
    right: 0;
    margin-top: 0.3rem;
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 0.3rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    min-width: 9rem;
    z-index: 5;
  }
  .reboot-menu button {
    text-align: left;
    background: transparent;
    border: none;
  }
  .reboot-menu button:hover {
    background: var(--bg-button);
  }
  .recovery-section {
    margin-top: 1.5rem;
    padding-top: 1.2rem;
    border-top: 1px solid var(--border);
  }
  .danger-button {
    background: var(--danger-surface);
    border-color: var(--danger-border);
    color: var(--danger-surface-text);
    margin-top: 0.6rem;
  }
  .danger-button:hover:not(:disabled) {
    background: var(--danger-border);
  }
  .recovery-result {
    margin-top: 0.8rem;
    padding: 0.6rem 0.8rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .recovery-result ul {
    margin: 0.4rem 0 0;
    padding-left: 1.2rem;
  }
  .apply-row {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    margin: 0.8rem 0 0.4rem;
    flex-wrap: wrap;
  }
  .apply-result {
    margin-top: 0.6rem;
    padding: 0.6rem 0.8rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .apply-result ul {
    margin: 0.3rem 0 0;
    padding-left: 1.2rem;
  }
  .warn-text {
    color: var(--warn);
  }
  .screenshot-preview {
    margin-top: 0.8rem;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }
  .screenshot-preview img {
    max-width: 480px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .screenshot-meta {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
  }
  .clone-panel {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
    margin: 0.4rem 0;
    padding: 0.5rem 0.8rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: 0.9rem;
  }
  .tools-cell {
    white-space: nowrap;
  }
  .rename-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    max-width: 420px;
  }
  .rename-row input {
    flex: 1;
    font-size: 1.1rem;
  }
  h1 .rename-button {
    vertical-align: middle;
    margin-left: 0.5rem;
  }
  .app-toolbar {
    display: flex;
    align-items: center;
    gap: 1rem;
    flex-wrap: wrap;
    margin: 0.6rem 0;
  }
  .app-search {
    flex: 1;
    min-width: 220px;
    max-width: 380px;
  }
  .app-state-filter {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.9rem;
    white-space: nowrap;
  }
  .inline-check {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.9rem;
    white-space: nowrap;
  }
  .other-apps {
    margin-top: 1.6rem;
    padding-top: 1.2rem;
    border-top: 1px solid var(--border);
  }
  .type-cell { white-space: nowrap; }
  code {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 0.1rem 0.4rem;
    border-radius: var(--radius-sm);
    font-family: var(--mono);
    font-size: 0.85em;
  }
</style>
