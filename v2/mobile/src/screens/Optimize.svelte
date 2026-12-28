<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import RemovalHelp from "../components/RemovalHelp.svelte";
  import Unfurl from "../components/Unfurl.svelte";
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { router, type Screen } from "../lib/router.svelte";
  import { canUseFreeDisable, isBlocked, reasonOf, tierOf, type SafetyStatus, type SafetyTier } from "../lib/safety";
  import { canOfferUninstall, reviewLabel, suggestedMethod, uninstallOutcome } from "../lib/recommendation";
  import {
    applyConfirmation,
    groupOptionalCatalogItems,
    isPlanRecommended,
    isReviewRow,
    matchesOptionalFilters,
    naturalAction,
    planItemApp,
    rowPurpose,
    rowSafety,
    type ConfirmItem,
    type ConfirmSection,
    type OptimizeRiskFilter,
    type OptionalCategoryGroup,
  } from "../lib/optimizeRows";
  import { usageLabel } from "../../../shared/usage";
  import type {
    ActionResult,
    AppUsage,
    InstallSource,
    OptimizeMode,
    OptimizePlan,
    OptimizePlanItem,
    Safety,
  } from "../lib/types";
  import type { AppItem } from "../lib/appsList";
  import AppSheetHost from "../components/AppSheetHost.svelte";
  import ApplyChangeList from "../components/ApplyChangeList.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import PaywallSheet from "../components/PaywallSheet.svelte";
  import { billing } from "../lib/billing.svelte";
  import { isFireOsProps } from "../../../shared/fire-os";
  import Toast from "../components/Toast.svelte";
  import ErrorNotice from "../components/ErrorNotice.svelte";
  import { sendTelemetry } from "../lib/api";
  import { recordAction } from "../../../shared/telemetry";
  import { destructiveWarning } from "../../../shared/support";
  import { dismissHomeOffer, homeOfferDismissed, onStockHome, resolveHomeOffer } from "../../../shared/home-screen-offer";
  import CleanYourTvListCard from "../../../shared/components/CleanYourTvListCard.svelte";
  import {
    activeLists,
    PLAN_SOURCES_HELP,
    rankedPlanItems,
    savedListChoice,
    saveListChoice,
  } from "../../../shared/cleanyourtv-lists";
  import { loadCleanYourTvCatalog, loadSourceText } from "../../../shared/cleanyourtv-source";
  import { sourceUrl, type ProfileCatalog } from "../../../shared/profile-catalog";

  let { navigate }: { navigate: (screen: Screen) => void } = $props();

  // Optimize is pushed from more than one place, so Back returns to whoever
  // opened it rather than always to the Dashboard.
  function goBack() {
    if (!router.back()) navigate("dashboard");
  }

  let searchQuery = $state("");
  let riskFilter = $state<OptimizeRiskFilter>("all");
  let noRecentUse = $state(false);
  let groupOpenOverrides = $state<Record<string, boolean>>({});
  let usageMap = $state<Record<string, AppUsage>>({});
  let usageStatus = $state<"idle" | "loading" | "ready" | "unavailable">("idle");
  let usageRequest = 0;
  let sheetApp = $state<AppItem | null>(null);
  let sheetSource = $state<InstallSource>("unknown");

  function openSheet(item: OptimizePlanItem) {
    if (applying) return;
    sheetApp = planItemApp(item);
    sheetSource = item.install_source ?? "unknown";
  }

  let loading = $state(true);
  let error = $state("");
  // Free tier: prepare_optimize returns "LOCKED:<feature>". We surface a
  // clearly-labeled locked state — never a fabricated debloat list.
  let locked = $state(false);
  let plan = $state<OptimizePlan | null>(null);
  let mode = $state<OptimizeMode>("optimize");
  let showPaywall = $state(false);

  let activeTab = $state<"recommended" | "optional" | "all">("recommended");
  let tabTouched = $state(false);
  // Local selection (which rows are ticked). The backend safety gate remains
  // authoritative for every individual mutation during apply.
  let selected = $state<Set<string>>(new Set());
  let selectionVersion = $state(0);
  let selectionTouched = new Set<string>();
  /// Rows whose explanation is unfurled. Each row's reason and purpose sit
  /// behind its own toggle rather than printed on every row.
  let explained = $state<Set<string>>(new Set());
  let applying = $state(false);
  let cancelRequested = $state(false);
  let applyDone = $state(0);
  let applyTotal = $state(0);
  let applyCurrent = $state("");

  /// Changes the last Optimize run made to the TV. A snapshot taken before a
  /// run can't undo it, so saving one is offered only after a run changed it.
  let lastOptimizeChanged = $state(0);
  /// After a run that changed the TV, a TV still on its stock Home app gets a
  /// quiet link to Launcher. Dismissing it is remembered by hardware id; a TV
  /// without one keeps it hidden until this screen closes.
  let homeOffer = $state(false);
  let homeOfferFireOs = $state(false);
  let homeOfferHidden = $state(false);
  let homeOfferRequest = 0;
  let snapshotSaving = $state(false);
  /// Saves still running in the backend, whether or not their offer is
  /// current: a snapshot records the TV as it is, so Apply waits for all of them.
  let snapshotsInFlight = $state(0);
  let snapshotResult = $state<{ ok: boolean; message: string } | null>(null);
  let snapshotRequest = 0;

  type PlanIdentity = {
    serial: string;
    generation: number;
    mode: OptimizeMode;
    token: number;
  };
  type FrozenItem = ConfirmItem;
  type ApplyIntent = PlanIdentity & {
    selectionVersion: number;
    items: FrozenItem[];
    message: string;
    sections: ConfirmSection[];
    proRun: boolean;
    freeDisable: boolean;
  };
  let planIdentity = $state<PlanIdentity | null>(null);
  let applyIntent = $state<ApplyIntent | null>(null);
  let planRequest = 0;
  let applyRequest = 0;
  let destroyed = false;
  let observedSession = "";

  // Core tiers for the plan's actionable packages. The catalog's own `risk`
  // tag is editorial metadata and disagrees with the classifier (e.g.
  // com.google.android.feedback is catalog "safe" but core "caution"), so the
  // chip a row renders always comes from here.
  let safetyMap = $state<Record<string, Safety>>({});
  let safetyLoading = $state(false);
  let safetyFailed = $state(false);
  let safetyRequest = 0;

  /// CleanYourTV's lists, ranked after the catalog for apps it has no record
  /// of. Their rows are appended to the loaded plan, marked by
  /// `entry.listed_by`, and land on Optional apps (Restore: All catalog).
  let cytvCatalog = $state<ProfileCatalog | null>(null);
  let cytvLoadError = $state("");
  let cytvChoice = $state<string | null>(null);
  let cytvError = $state("");
  let cytvRequest = 0;
  /// A refresh asked for while safety, an apply or its confirmation was
  /// pending: it would change the plan under them, so it waits.
  let cytvRefreshPending = false;
  let cytvHardwareSeen: string | null | undefined = undefined;
  const hardwareId = $derived(session.connectedDevice?.properties?.serial_number ?? null);
  const cytvLists = $derived(
    cytvCatalog ? activeLists(cytvCatalog.profiles, session.connectedDevice?.properties ?? {}, cytvChoice) : [],
  );

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  function showToast(message: string, type: "success" | "error" | "info" = "info") {
    toast = message;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 4200);
  }

  onDestroy(() => {
    destroyed = true;
    ++planRequest;
    ++safetyRequest;
    ++applyRequest;
    ++snapshotRequest;
    applyIntent = null;
    cancelRequested = true;
    if (applying) session.applyInProgress = false;
    clearTimeout(toastTimer);
  });

  // Pro bought from this screen's paywall: reload instead of leaving the lock up.
  $effect(() => {
    if (locked && session.isPro) untrack(() => void loadPlan(mode));
  });

  $effect(() => {
    const id = hardwareId;
    if (id === cytvHardwareSeen) return;
    cytvHardwareSeen = id;
    untrack(() => {
      try {
        cytvChoice = savedListChoice(localStorage, id);
      } catch {
        cytvChoice = null;
      }
    });
  });

  loadCleanYourTvCatalog()
    .then((catalog) => {
      if (destroyed) return;
      cytvCatalog = catalog;
      if (plan && !loading) void refreshListedRows();
    })
    .catch((e) => {
      if (!destroyed) cytvLoadError = String(e);
    });

  function chooseList(choice: string | null) {
    if (applying) return;
    cytvChoice = choice;
    try {
      saveListChoice(localStorage, hardwareId, choice);
    } catch {
      /* storage unavailable: the choice lasts for this screen */
    }
    void refreshListedRows();
  }

  /// Swaps the plan's CleanYourTV rows for new ones. A row that leaves takes
  /// its selection and verdict with it, so a hidden row can't stay armed and a
  /// verdict is never reused for a list that didn't ask for it.
  function setListedRows(rows: OptimizePlanItem[]) {
    if (!plan) return;
    const leaving = plan.items.filter((item) => item.entry.listed_by).map((item) => item.entry.package);
    if (leaving.length === 0 && rows.length === 0) return;
    if (leaving.length > 0) {
      const next = new Set(selected);
      const map = { ...safetyMap };
      for (const pkg of leaving) {
        next.delete(pkg);
        selectionTouched.delete(pkg);
        delete map[pkg];
      }
      selected = next;
      safetyMap = map;
      applyIntent = null;
      ++selectionVersion;
    }
    plan = { ...plan, items: [...plan.items.filter((item) => !item.entry.listed_by), ...rows] };
  }

  /// Rows from the CleanYourTV lists in use, ranked after the catalog: apps on
  /// this TV that the safety check has no record of. Anything it does know
  /// keeps its own verdict and its own row, or none. An app whose check fails
  /// gets no row: without the check there is no telling it is unrecorded. Waits
  /// for the plan's own safety batch, an apply and its confirmation.
  async function refreshListedRows(identity: PlanIdentity | null = planIdentity) {
    if (!plan || !identity || !planCurrent(identity)) return;
    if (safetyLoading || applying || applyIntent) {
      cytvRefreshPending = true;
      return;
    }
    cytvRefreshPending = false;
    const request = ++cytvRequest;
    const catalog = cytvCatalog;
    const lists = catalog
      ? activeLists(catalog.profiles, session.connectedDevice?.properties ?? {}, cytvChoice)
      : [];
    cytvError = "";
    setListedRows([]);
    if (!catalog || lists.length === 0) return;
    const invalid = () => request !== cytvRequest || !planCurrent(identity) || !plan;
    /// Still current, but an apply or its confirmation opened meanwhile: the
    /// rows wait for it to close rather than change the plan under it.
    const blocked = () => {
      if (!applying && !applyIntent) return false;
      cytvRefreshPending = true;
      return true;
    };
    try {
      const [installed, texts] = await Promise.all([
        api.listInstalledPackages(identity.serial),
        Promise.all(lists.map((profile) => loadSourceText(profile))),
      ]);
      if (invalid() || blocked()) return;
      const covered = new Set(plan!.items.map((item) => item.entry.package));
      const candidates = rankedPlanItems(
        lists.map((profile, index) => ({ profile, text: texts[index], url: sourceUrl(catalog.upstream_commit, profile) })),
        installed,
        covered,
        identity.mode,
      );
      const verdicts = await Promise.allSettled(candidates.map((item) => api.safetyInfo(item.entry.package)));
      if (invalid() || blocked()) return;
      const rows: OptimizePlanItem[] = [];
      const map = { ...safetyMap };
      let unchecked = 0;
      candidates.forEach((item, index) => {
        const result = verdicts[index];
        if (result.status !== "fulfilled") {
          unchecked++;
          return;
        }
        if (result.value.source !== "no_record") return;
        map[item.entry.package] = result.value;
        rows.push(item);
      });
      safetyMap = map;
      setListedRows(rows);
      if (unchecked > 0) {
        cytvError = `Couldn't check ${unchecked} ${unchecked === 1 ? "app" : "apps"} from CleanYourTV, so ${unchecked === 1 ? "it isn't" : "they aren't"} listed. Reload to try again.`;
      }
    } catch (e) {
      if (invalid() || blocked()) return;
      cytvError = `Couldn't read this TV's apps for CleanYourTV. ${String(e)}`;
    }
  }

  function cancelApplyIntent() {
    applyIntent = null;
    if (cytvRefreshPending) void refreshListedRows();
  }

  async function loadPlan(nextMode: OptimizeMode = mode) {
    const device = session.connectedDevice;
    const serial = session.serial;
    const generation = session.generation;
    const request = ++planRequest;
    // A reload after the run (or after an app sheet changed something) makes
    // any Home lookup still in flight stale; the run starts its own after.
    ++homeOfferRequest;
    homeOffer = false;
    mode = nextMode;
    activeTab = "recommended";
    tabTouched = false;
    loading = true;
    error = "";
    locked = false;
    plan = null;
    planIdentity = null;
    applyIntent = null;
    selected = new Set();
    selectionTouched = new Set();
    explained = new Set();
    ++selectionVersion;
    safetyMap = {};
    safetyFailed = false;
    ++safetyRequest;
    usageMap = {};
    usageStatus = "loading";
    ++usageRequest;
    riskFilter = "all";
    noRecentUse = false;
    groupOpenOverrides = {};
    if (!device || !serial || !session.isConnected) {
      error = "No TV connected.";
      loading = false;
      usageStatus = "unavailable";
      return;
    }
    try {
      const p = await api.prepareOptimize(
        serial,
        device.device_type,
        nextMode,
      );
      if (
        destroyed ||
        request !== planRequest ||
        serial !== session.serial ||
        generation !== session.generation ||
        nextMode !== mode ||
        !session.isConnected
      ) return;
      if (p.mode !== nextMode) {
        error = "The plan came back for the wrong mode. Try again.";
        usageStatus = "unavailable";
        return;
      }
      plan = p;
      const identity = { serial, generation, mode: nextMode, token: request };
      planIdentity = identity;
      const sel = new Set<string>();
      for (const it of p.items) {
        if (it.action.kind === "skip") continue;
        if (it.action.kind === "enable" && it.entry.default_restore) sel.add(it.entry.package);
      }
      selected = sel;
      void loadSafety(p, identity);
      void loadUsage(identity);
    } catch (e) {
      if (
        destroyed ||
        request !== planRequest ||
        serial !== session.serial ||
        generation !== session.generation ||
        nextMode !== mode
      ) return;
      usageStatus = "unavailable";
      const s = String(e);
      if (s.includes("LOCKED:")) locked = true;
      else error = s;
    } finally {
      if (request === planRequest) loading = false;
    }
  }

  async function loadUsage(identity: PlanIdentity) {
    const request = ++usageRequest;
    usageMap = {};
    usageStatus = "loading";
    try {
      const map = await api.appUsageMap(identity.serial);
      if (destroyed || request !== usageRequest || !planCurrent(identity)) return;
      usageMap = map;
      usageStatus = "ready";
    } catch {
      if (destroyed || request !== usageRequest || !planCurrent(identity)) return;
      usageMap = {};
      usageStatus = "unavailable";
      noRecentUse = false;
    }
  }

  // `safety_info` is a pure in-process lookup, so one batch for the whole plan
  // is cheap. Anything unresolved renders as "unverified" and blocks apply.
  async function loadSafety(p: OptimizePlan, identity: PlanIdentity | null = planIdentity) {
    if (!identity || !planCurrent(identity)) return;
    const pkgs = p.items
      .filter((it) => it.action.kind === "disable" || it.action.kind === "uninstall")
      .map((it) => it.entry.package);
    const request = ++safetyRequest;
    applyIntent = null;
    ++selectionVersion;
    selected = new Set(
      p.items
        .filter((item) => item.action.kind === "enable" && selected.has(item.entry.package))
        .map((item) => item.entry.package),
    );
    safetyMap = {};
    safetyFailed = false;
    if (pkgs.length === 0) {
      safetyLoading = false;
      chooseInitialTab(p, identity);
      void refreshListedRows(identity);
      return;
    }
    safetyLoading = true;
    try {
      const pairs = await Promise.all(
        pkgs.map(async (pkg) => [pkg, await api.safetyInfo(pkg)] as const),
      );
      if (request !== safetyRequest || !planCurrent(identity)) return;
      const map: Record<string, Safety> = {};
      for (const [pkg, s] of pairs) map[pkg] = s;
      safetyMap = map;
      // Only resolved Caution defaults are recommendations. Unknown always
      // starts unchecked, and a user's explicit choice is never resurrected.
      const next = new Set(selected);
      const unfurl = new Set(explained);
      for (const item of p.items) {
        const verdict = map[item.entry.package];
        if (
          identity.mode === "optimize" &&
          verdict &&
          isPlanRecommended(item, "optimize", { status: "ready", verdict }) &&
          !selectionTouched.has(item.entry.package)
        ) {
          next.add(item.entry.package);
          // Caution and High risk apps pre-selected by the plan show why upfront.
          if (verdict.kind === "caution" || verdict.kind === "high_risk") {
            unfurl.add(item.entry.package);
          }
        }
      }
      selected = next;
      explained = unfurl;
      chooseInitialTab(p, identity);
    } catch {
      if (request !== safetyRequest || !planCurrent(identity)) return;
      safetyMap = {};
      safetyFailed = true;
      chooseInitialTab(p, identity);
    } finally {
      if (request === safetyRequest && planCurrent(identity)) safetyLoading = false;
    }
    if (request === safetyRequest && planCurrent(identity) && !safetyFailed) void refreshListedRows(identity);
  }

  function chooseInitialTab(p: OptimizePlan, identity: PlanIdentity) {
    if (identity.mode !== "optimize" || tabTouched || !planCurrent(identity)) return;
    const hasRecommendation = p.items.some(
      (item) => item.action.kind !== "skip" && recommendedFlag(item),
    );
    activeTab = hasRecommendation ? "recommended" : "optional";
  }

  function chooseTab(tab: "recommended" | "optional" | "all") {
    tabTouched = true;
    activeTab = tab;
  }

  function sessionCurrent(serial: string, generation: number): boolean {
    return (
      !destroyed &&
      session.serial === serial &&
      session.generation === generation &&
      session.isConnected
    );
  }

  function planCurrent(identity: PlanIdentity | null = planIdentity): identity is PlanIdentity {
    return (
      identity !== null &&
      planIdentity !== null &&
      identity.serial === planIdentity.serial &&
      identity.generation === planIdentity.generation &&
      identity.mode === planIdentity.mode &&
      identity.token === planIdentity.token &&
      identity.mode === mode &&
      sessionCurrent(identity.serial, identity.generation)
    );
  }

  // Observe reactive connection state as well as the plain generation getter,
  // so a same-serial reconnect cannot leave an old plan actionable.
  $effect(() => {
    const device = session.connectedDevice;
    const liveness = session.liveness;
    const generation = session.generation;
    // The hardware id too: a TV that reads its id later may be another TV, and
    // the CleanYourTV choice is filed under it.
    const key = `${device?.serial ?? ""}|${device?.properties?.serial_number ?? ""}|${generation}|${liveness}`;
    if (key === observedSession) return;
    observedSession = key;
    untrack(() => {
      resetSnapshotOffer();
      ++planRequest;
      ++safetyRequest;
      applyIntent = null;
      planIdentity = null;
      plan = null;
      selected = new Set();
      ++selectionVersion;
      if (device && liveness === "live") void loadPlan(mode);
      else {
        loading = false;
        error = "No TV connected.";
      }
    });
  });

  const actionable = $derived(
    (plan?.items ?? []).filter((it) => it.action.kind !== "skip"),
  );
  const statusOf = (it: OptimizePlanItem): SafetyStatus =>
    rowSafety(safetyMap[it.entry.package], safetyLoading, safetyFailed);
  // The same default desktop's Optimize wizard pre-selects:
  // `recommendation().kind === "act"` (recommendation.ts).
  const recommendedFlag = (it: OptimizePlanItem) => isPlanRecommended(it, mode, statusOf(it));
  const optionalItems = $derived(
    actionable.filter(
      (it) =>
        mode === "optimize" &&
        (!it.entry.default_optimize ||
          (!safetyLoading && !recommendedFlag(it))),
    ),
  );
  const tabItems = $derived(
    activeTab === "recommended"
      ? actionable.filter(recommendedFlag)
      : activeTab === "optional"
        ? optionalItems
        : actionable,
  );
  const usageReady = $derived(usageStatus === "ready");
  const visibleItems = $derived(
    tabItems.filter((it) =>
      matchesOptionalFilters(it, {
        query: searchQuery,
        riskFilter: mode === "optimize" && activeTab === "optional" ? riskFilter : "all",
        noRecentUse: mode === "optimize" && activeTab === "optional" ? noRecentUse : false,
        usageReady,
        verdict: safetyMap[it.entry.package],
        usage: usageMap[it.entry.package],
      }),
    ),
  );
  const optionalCatalogGroups = $derived(
    mode === "optimize" && activeTab === "optional"
      ? groupOptionalCatalogItems(visibleItems, (pkg) => safetyMap[pkg])
      : [],
  );
  const visibleListedItems = $derived(
    visibleItems.filter((it) => !!it.entry.listed_by),
  );
  function isGroupOpen(group: OptionalCategoryGroup): boolean {
    if (searchQuery.trim() || riskFilter !== "all" || (noRecentUse && usageReady)) return true;
    const override = groupOpenOverrides[group.key];
    return override !== undefined ? override : !group.defaultCollapsed;
  }
  function toggleGroupOpen(group: OptionalCategoryGroup) {
    const next = !isGroupOpen(group);
    groupOpenOverrides = { ...groupOpenOverrides, [group.key]: next };
  }
  function clearOptionalFilters() {
    searchQuery = "";
    riskFilter = "all";
    noRecentUse = false;
  }

  // Enabling is never destructive, so the never-disable guard only applies to
  // the disable / uninstall directions.
  function isHardBlocked(it: OptimizePlanItem): boolean {
    return it.action.kind !== "enable" && isBlocked(safetyMap[it.entry.package]);
  }

  function isSelectable(it: OptimizePlanItem): boolean {
    if (!planCurrent() || it.action.kind === "skip") return false;
    if (it.action.kind === "enable") return true;
    const verdict = safetyMap[it.entry.package];
    if (!verdict) return false;
    return verdict.kind !== "never_disable";
  }

  const selectedItems = $derived(
    actionable.filter((it) => selected.has(it.entry.package)),
  );
  const selectedCount = $derived(selectedItems.length);
  const recommendedSelected = $derived(selectedItems.filter(recommendedFlag).length);
  const optionalSelected = $derived(selectedCount - recommendedSelected);
  const runningMb = $derived(
    selectedItems.reduce((acc, it) => acc + (it.memory_mb ?? 0), 0),
  );
  // Readiness is per selected destructive item; a batch flag cannot bless a
  // missing, rejected or protected verdict.
  const safetyReady = $derived(
    selectedItems.every(isSelectable),
  );
  const freeTrialCandidates = $derived(
    mode === "optimize" && !session.isPro && session.hasFreeDisable
      ? actionable.filter(
          (it) => naturalAction(it) === "disable" && canUseFreeDisable(safetyMap[it.entry.package]),
        )
      : [],
  );
  const freeTrialCandidate = $derived(
    freeTrialCandidates.find((it) => selected.has(it.entry.package)) ??
      freeTrialCandidates[0] ??
      null,
  );
  const canFreeApply = $derived(
    mode === "restore" ||
      (mode === "optimize" &&
        !session.isPro &&
        session.hasFreeDisable &&
        selectedItems.length === 1 &&
        naturalAction(selectedItems[0]) === "disable" &&
        canUseFreeDisable(safetyMap[selectedItems[0].entry.package])),
  );

  function selectionChanged(pkg?: string) {
    if (pkg) selectionTouched.add(pkg);
    ++selectionVersion;
    applyIntent = null;
  }

  function toggle(it: OptimizePlanItem) {
    if (!isSelectable(it)) {
      const verdict = safetyMap[it.entry.package];
      showToast(
        verdict?.kind === "never_disable"
          ? `Protected: ${verdict.reason}`
          : "Safety unavailable. Retry before selecting this action.",
        verdict?.kind === "never_disable" ? "error" : "info",
      );
      return;
    }
    const next = new Set(selected);
    if (next.has(it.entry.package)) next.delete(it.entry.package);
    else {
      next.add(it.entry.package);
      revealConsequence(it);
    }
    selected = next;
    selectionChanged(it.entry.package);
  }

  function toggleExplained(pkg: string) {
    const next = new Set(explained);
    if (next.has(pkg)) next.delete(pkg);
    else next.add(pkg);
    explained = next;
  }

  /// Choosing to remove a Caution, High risk, or Unknown app unfurls what that
  /// costs at the moment of the decision; Safe rows stay folded to keep list
  /// scanning steady while the one-tap "If you remove it" toggle stays available.
  function revealConsequence(it: OptimizePlanItem) {
    if (it.action.kind === "enable") return;
    const verdict = safetyMap[it.entry.package];
    if (
      verdict &&
      (verdict.kind === "high_risk" || verdict.kind === "caution" || verdict.kind === "unknown") &&
      !explained.has(it.entry.package)
    ) {
      explained = new Set(explained).add(it.entry.package);
    }
  }

  /// Without a verdict there is no cost to state yet, so the row only says
  /// what the app does.
  function explainLabel(it: OptimizePlanItem, tier: SafetyTier | null): string {
    if (it.action.kind === "enable" || !tier) return "What it does";
    if (tier.kind === "never_disable") return "Why it's protected";
    return "If you remove it";
  }

  /// The reason a removal decision should be read with: the person's Disable,
  /// Uninstall or switch is described by it even while the row is folded.
  function consequenceId(it: OptimizePlanItem, tier: SafetyTier | null): string | undefined {
    if (it.action.kind === "enable" || !tier || tier.kind === "safe") return undefined;
    return `why-${it.entry.package.replace(/[^A-Za-z0-9_-]/g, "-")}`;
  }

  function explainTone(
    it: OptimizePlanItem,
    tier: SafetyTier | null,
  ): "neutral" | "caution" | "high-risk" | "blocked" {
    if (it.action.kind === "enable" || !tier) return "neutral";
    if (tier.cls === "high-risk") return "high-risk";
    if (tier.cls === "caution") return "caution";
    if (tier.cls === "blocked") return "blocked";
    return "neutral";
  }

  function keepOptional(it: OptimizePlanItem) {
    const next = new Set(selected);
    next.delete(it.entry.package);
    selected = next;
    selectionChanged(it.entry.package);
  }

  function chooseOptionalAction(it: OptimizePlanItem) {
    if (!selected.has(it.entry.package)) toggle(it);
  }

  // There is deliberately no "select everything" in Optimize, matching
  // desktop: most removable apps are ones someone here chose to install, and
  // only they know whether anyone uses them. Each one is chosen by hand.

  /// Every row back to Keep, in both modes.
  function keepAll() {
    if (applying || !plan) return;
    for (const it of actionable) selectionTouched.add(it.entry.package);
    selected = new Set();
    selectionChanged();
  }

  /// Restore only. Turning apps back on is the safe direction, so every
  /// disabled catalog app can be selected at once; removals never can.
  function reenableAll() {
    if (applying || !plan || mode !== "restore") return;
    const next = new Set(selected);
    for (const it of actionable) {
      if (it.action.kind !== "enable" || !isSelectable(it)) continue;
      selectionTouched.add(it.entry.package);
      next.add(it.entry.package);
    }
    selected = next;
    selectionChanged();
  }

  const disabledRows = $derived(actionable.filter((it) => it.action.kind === "enable").length);

  function switchMode(next: OptimizeMode) {
    if (applying || snapshotsInFlight > 0 || next === mode) return;
    resetSnapshotOffer();
    void loadPlan(next);
  }

  /// Drops the offer and any save still in flight for it: a result that
  /// lands after this belongs to an offer that is gone.
  function resetSnapshotOffer() {
    ++snapshotRequest;
    lastOptimizeChanged = 0;
    snapshotSaving = false;
    snapshotResult = null;
    ++homeOfferRequest;
    homeOffer = false;
    homeOfferFireOs = false;
  }

  async function checkHomeOffer(serial: string, generation: number) {
    const request = ++homeOfferRequest;
    homeOffer = false;
    homeOfferFireOs = false;
    const id = hardwareId;
    let dismissed = false;
    try {
      dismissed = homeOfferDismissed(localStorage, id);
    } catch {
      /* storage unavailable: nothing was remembered */
    }
    if (homeOfferHidden || dismissed) return;
    try {
      const [rows, current] = await Promise.all([api.listLaunchers(serial), api.currentLauncher(serial)]);
      if (request !== homeOfferRequest || !sessionCurrent(serial, generation) || hardwareId !== id) return;
      if (onStockHome(rows, current?.package) !== true) return;
      const fireOs = await api.fireOsLauncherStatus(serial).catch(() => null);
      if (request !== homeOfferRequest || !sessionCurrent(serial, generation) || hardwareId !== id) return;
      const verdict = resolveHomeOffer(rows, current?.package, fireOs);
      homeOffer = verdict.show;
      homeOfferFireOs = verdict.fireOs;
    } catch {
      // An unreadable Home app claims nothing, so there is no link.
    }
  }

  function dismissHome() {
    ++homeOfferRequest;
    homeOffer = false;
    homeOfferHidden = true;
    try {
      dismissHomeOffer(localStorage, hardwareId);
    } catch {
      /* storage unavailable: hidden until this screen closes */
    }
  }

  async function saveSetupSnapshot() {
    const serial = session.serial;
    const generation = session.generation;
    if (snapshotSaving || applying || !serial || !session.isConnected) return;
    const request = ++snapshotRequest;
    const current = () => request === snapshotRequest && sessionCurrent(serial, generation);
    snapshotSaving = true;
    snapshotResult = null;
    snapshotsInFlight += 1;
    try {
      const snap = await api.saveSnapshot(serial, session.deviceLabel, "After Optimize");
      if (!current()) return;
      snapshotResult = {
        ok: true,
        message: `Saved "${snap.label ?? snap.device_name}" with ${snap.disabled_count} disabled app${snap.disabled_count === 1 ? "" : "s"}. It's on the Snapshots screen.`,
      };
    } catch (e) {
      if (!current()) return;
      if (String(e).includes("LOCKED:")) showPaywall = true;
      snapshotResult = { ok: false, message: `Not saved: ${String(e)}` };
    } finally {
      snapshotsInFlight -= 1;
      if (request === snapshotRequest) snapshotSaving = false;
    }
  }

  function actionLabel(it: OptimizePlanItem): string {
    switch (naturalAction(it)) {
      case "uninstall":
        return "Uninstall for this user";
      case "enable":
        return "Re-enable";
      default:
        return "Disable";
    }
  }

  function handleApply() {
    const proRun = session.isPro;
    const freeDisable = mode === "optimize" && !proRun && canFreeApply;
    if (!proRun && mode === "optimize" && !freeDisable) {
      showPaywall = true;
      return;
    }
    const identity = planIdentity;
    // A snapshot being saved records the TV as it is, so nothing changes it
    // until the save is done.
    if (!identity || !planCurrent(identity) || selectedCount === 0 || !safetyReady || snapshotsInFlight > 0) return;
    const items: FrozenItem[] = selectedItems.map((item) => ({
      item,
      verdict: item.action.kind === "enable" ? null : safetyMap[item.entry.package] ?? null,
    }));
    if (items.some(({ item, verdict }) => item.action.kind !== "enable" && !verdict)) return;
    applyIntent = {
      ...identity,
      selectionVersion,
      items,
      proRun,
      freeDisable,
      ...applyConfirmation(items, identity.mode, {
        adjustAnimations: proRun,
        freeDisable,
        fireOs: isFireOsProps(session.connectedDevice?.properties),
      }),
    };
  }

  /// A change can land even when its reply is lost or arrives after a
  /// reconnect, so the shared health and bloat caches are dropped as soon as
  /// the call settles, before any currency check can return early.
  async function settleChange<T>(change: Promise<T>): Promise<T> {
    try {
      return await change;
    } finally {
      session.invalidateAll();
    }
  }

  /// The last run's failures, kept on screen with a code and Copy details.
  let runFailure = $state<{ title: string; error: unknown } | null>(null);

  async function runApply() {
    const intent = applyIntent;
    applyIntent = null;
    if (
      applying ||
      snapshotsInFlight > 0 ||
      !intent ||
      !planCurrent(intent) ||
      intent.selectionVersion !== selectionVersion ||
      intent.items.length === 0
    ) return;
    const canRunFreeOptimize =
      intent.freeDisable &&
      intent.mode === "optimize" &&
      session.hasFreeDisable &&
      intent.items.length === 1 &&
      naturalAction(intent.items[0].item) === "disable" &&
      canUseFreeDisable(intent.items[0].verdict);
    if (intent.mode === "optimize" && !session.isPro && !canRunFreeOptimize) {
      showPaywall = true;
      return;
    }
    const serial = intent.serial;
    const generation = intent.generation;
    const items = intent.items;
    const runMode = intent.mode;
    const requireProDuringRun = intent.proRun && runMode === "optimize";
    const request = ++applyRequest;

    applying = true;
    session.applyInProgress = true;
    resetSnapshotOffer();
    cancelRequested = false;
    applyTotal = items.length;
    applyDone = 0;
    applyCurrent = items[0].item.entry.name;
    toast = "";
    runFailure = null;

    const failures: string[] = [];
    /// The first failure's own words: what Copy details carries.
    let firstFailure: unknown = null;
    let completed = 0;
    /// Changes sent whose reply never came back from this connection: they
    /// may have landed, so they are neither done nor untouched.
    let unconfirmed = 0;
    let entitlementLost = false;
    let canceled = false;
    let safetyStopped = false;
    const runCurrent = () =>
      request === applyRequest &&
      sessionCurrent(serial, generation) &&
      planCurrent(intent) &&
      intent.selectionVersion === selectionVersion &&
      (!requireProDuringRun || session.isPro);
    try {
      for (const [index, frozen] of items.entries()) {
        const item = frozen.item;
        if (cancelRequested || !runCurrent()) {
          canceled = true;
          break;
        }
        applyDone = index;
        applyCurrent = item.entry.name;
        try {
          if (item.action.kind === "disable" || item.action.kind === "uninstall") {
            let fresh: Safety;
            try {
              fresh = await api.safetyInfo(item.entry.package);
            } catch {
              if (runCurrent()) {
                safetyMap = { ...safetyMap };
                delete safetyMap[item.entry.package];
                showToast(`Safety unavailable for ${item.entry.name}. Review and retry.`, "error");
              }
              safetyStopped = true;
              break;
            }
            if (!runCurrent() || cancelRequested) {
              canceled = true;
              break;
            }
            if (fresh.kind === "never_disable") {
              safetyMap = { ...safetyMap, [item.entry.package]: fresh };
              showToast(`Protected: ${fresh.reason}`, "error");
              safetyStopped = true;
              break;
            }
            if (
              !frozen.verdict ||
              fresh.kind !== frozen.verdict.kind ||
              fresh.reason !== frozen.verdict.reason
            ) {
              safetyMap = { ...safetyMap, [item.entry.package]: fresh };
              showToast(`Safety guidance changed for ${item.entry.name}. Review it and apply again.`, "info");
              safetyStopped = true;
              break;
            }
          }
          const action = naturalAction(item);
          const result = await settleChange<ActionResult | null>(
            action === "disable"
              ? api.disablePackage(serial, item.entry.package)
              : action === "uninstall"
                ? api.uninstallPackage(serial, item.entry.package)
                : action === "enable"
                  ? api.enablePackage(serial, item.entry.package)
                  : Promise.resolve(null),
          ).finally(() => {
            if (action === "disable" && !session.isPro) void session.loadFreeDisable();
          });
          // The TV answered for this change, so it counts even if the run
          // stops right after.
          if (!result?.ok) {
            failures.push(item.entry.name);
            firstFailure ??= result?.message || `${item.entry.name} failed`;
          } else completed += 1;
          if (cancelRequested || !runCurrent()) {
            canceled = true;
            break;
          }
        } catch (e) {
          // Shared gates refuse before any side effect, so nothing changed.
          if (String(e).includes("LOCKED:")) {
            entitlementLost = true;
            if (!session.isPro) void session.loadFreeDisable();
            break;
          }
          // An error that ended the connection can't say whether it landed.
          if (sessionCurrent(serial, generation)) {
            failures.push(item.entry.name);
            firstFailure ??= e;
          } else unconfirmed += 1;
          if (!runCurrent()) {
            canceled = true;
            break;
          }
        }
      }
      if (requireProDuringRun && !session.isPro) entitlementLost = true;
      if (!runCurrent() && !entitlementLost) canceled = true;
      if (request === applyRequest) applyDone = items.length;

      canceled ||= cancelRequested || !sessionCurrent(serial, generation);
      let skippedFireOsAnimations = false;
      // Animation scale changes are a Pro tweak; Free restore and the 1-free
      // Safe disable leave settings untouched.
      if (session.isPro && intent.proRun && !entitlementLost && !canceled && !safetyStopped && runCurrent()) {
        let skipForFireOs = false;
        if (runMode === "optimize") {
          skipForFireOs = isFireOsProps(session.connectedDevice?.properties);
          if (!skipForFireOs) {
            const fireStatus = await api.fireOsLauncherStatus(serial).catch(() => null);
            if (!session.isPro) {
              entitlementLost = true;
            } else if (cancelRequested || !runCurrent()) {
              canceled = true;
            } else {
              skipForFireOs = fireStatus?.fire_os === "fire_os";
            }
          }
        }
        if (entitlementLost || canceled) {
          // Stopped while probing Fire OS status; skip any settings mutation.
        } else if (skipForFireOs) {
          // Hardware finding on Fire OS 8 sticks: 0.5x animation scale can break
          // the Fire TV side menu, so Optimize leaves animations at 1x on Fire OS.
          skippedFireOsAnimations = true;
        } else {
          applyCurrent = "animation settings";
          try {
            const performance = await settleChange(
              api.applyPerformanceSettings(serial, runMode === "optimize" ? "optimized" : "default"),
            );
            if (!runCurrent() || cancelRequested) {
              canceled = true;
            }
            if (!performance.ok) {
              failures.push("animation settings");
              firstFailure ??= performance.message || "Animation settings failed";
            }
          } catch (e) {
            if (String(e).includes("LOCKED:")) {
              entitlementLost = true;
            } else if (runCurrent()) {
              failures.push("animation settings");
              firstFailure ??= e;
            } else canceled = true;
          }
        }
      }

      // A reconnect mid-run still gets the summary: the user needs to know
      // the run stopped and what it reached. Only a newer run or leaving the
      // screen silences it.
      if (request !== applyRequest) return;
      const live = sessionCurrent(serial, generation);
      // Offered whenever the TV changed on Pro, even if the run stopped early.
      if (runMode === "optimize" && live && session.isPro) lastOptimizeChanged = completed;
      const verb = runMode === "optimize" ? "Optimization" : "Restore";
      if (safetyStopped) {
        // The specific safety message was already shown above.
      } else if (entitlementLost) {
        showPaywall = true;
        showToast(`Stopped — Pro is required. ${completed} app${completed === 1 ? "" : "s"} updated.`, "info");
      } else if (canceled) {
        const untouched = items.length - completed - failures.length - unconfirmed;
        showToast(
          `Stopped after ${completed} of ${items.length}.${failures.length ? ` ${failures.length} failed.` : ""}${
            unconfirmed ? ` ${unconfirmed} result${unconfirmed === 1 ? "" : "s"} couldn't be confirmed.` : ""
          } ${untouched} left untouched.`,
          "info",
        );
      } else if (failures.length === 0) {
        showToast(
          intent.freeDisable && completed > 0
            ? `Disabled ${items[0].item.entry.name} using your free disable. Re-enable anytime in Restore or Apps.`
            : skippedFireOsAnimations
              ? `${verb} complete — ${completed} app${completed === 1 ? "" : "s"} updated (kept animations at 1× on Fire OS).`
              : `${verb} complete — ${completed} app${completed === 1 ? "" : "s"} updated.`,
          "success",
        );
      } else {
        showToast(
          `${completed} updated; ${failures.length} failed (${failures.slice(0, 3).join(", ")}${failures.length > 3 ? ", …" : ""}).`,
          "info",
        );
        runFailure = {
          title: `${failures.length} of ${items.length} change${items.length === 1 ? "" : "s"} failed`,
          error: firstFailure ?? "Some changes didn't apply.",
        };
      }
      // One summary per finished Optimize run, on top of the per-app results
      // the api wrapper already reported. Counts only, never app names.
      if (runMode === "optimize" && !canceled && !entitlementLost && !safetyStopped) {
        recordAction(sendTelemetry, "optimize", serial, failures.length === 0
          ? { ok: true }
          : { ok: false, code: "partial_failure", message: `${failures.length} of ${items.length} changes failed` });
      }
      // After a reconnect the session effect has already reloaded the plan.
      if (!safetyStopped && live) await loadPlan(runMode);
      if (runMode === "optimize" && live && completed > 0 && !canceled && !entitlementLost && !safetyStopped && request === applyRequest) {
        void checkHomeOffer(serial, generation);
      }
    } finally {
      if (request === applyRequest) {
        applying = false;
        session.applyInProgress = false;
        cancelRequested = false;
        applyCurrent = "";
        applyDone = 0;
        applyTotal = 0;
      }
      if (cytvRefreshPending && !applying && !applyIntent) void refreshListedRows();
    }
  }
</script>

<div class="screen">
  <div class="topline">
    <div class="header-left">
      <button
        class="iconbtn"
        onclick={goBack}
        disabled={applying}
        aria-label="Back"
      >
        <span class="msr">arrow_back</span>
      </button>
    </div>
    <h3 class="header-title">Optimize</h3>
    {#if !locked && !loading && plan}
      {#if mode === "optimize"}
        <HelpSheet compact title="About this plan">
          <p>Recommended apps start selected. Optional apps start on Keep: keep anything you use. Nothing changes until you confirm. Everything else installed on the TV is in the Apps tab.</p>
          <p>Tap a row's <b>If you remove it</b> to see what the app does and what removing it costs. Tap its name for the full app details.</p>
          <p><b>Unknown</b> means no safety rule matched the app, not that removing it is safe.</p>
          <p><b>RAM in play</b> is the RAM the selected apps use right now, not a guaranteed saving: Android frees memory and restarts apps on its own.</p>
        </HelpSheet>
      {:else}
        <HelpSheet compact title="What Restore covers">
          <p>Restore re-enables catalog apps that are disabled on this TV, and, with a CleanYourTV list chosen, the disabled apps from that list. Only the ones we recommend bringing back start selected; Re-enable all disabled selects the rest.</p>
          <p>It never reinstalls an app that was uninstalled. To re-enable a disabled app that isn't in the catalog, use Enable on it in the Apps tab. Emergency recovery in More re-enables every disabled app on the TV at once.</p>
        </HelpSheet>
      {/if}
    {:else}
      <span style="width:44px"></span>
    {/if}
  </div>

  {#if !locked && !loading}
    <div class="mode-box" role="group" aria-label="Plan mode">
      <button
        class="mode-btn"
        class:active={mode === "optimize"}
        disabled={applying || snapshotsInFlight > 0}
        onclick={() => switchMode("optimize")}
      >
        Optimize
      </button>
      <button
        class="mode-btn"
        class:active={mode === "restore"}
        disabled={applying || snapshotsInFlight > 0}
        onclick={() => switchMode("restore")}
      >
        Restore
      </button>
    </div>
  {/if}

  {#if runFailure && !applying}
    <ErrorNotice
      error={runFailure.error}
      title={runFailure.title}
      action="Optimize run"
      onDismiss={() => (runFailure = null)}
    />
  {/if}

  {#if loading}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Building plan…</span>
    </div>
  {:else if error}
    <ErrorNotice {error} title="Couldn't build the plan" action="Prepare optimize" />
    <button class="primary" onclick={() => loadPlan(mode)}>Retry</button>
    <div class="spacer"></div>
  {:else if locked}
    <!-- Locked (Free tier): no fabricated list, an honest upsell. -->
    <div class="locked-card">
      <span class="locked-icon msr">lock</span>
      <h2>Optimize is a Pro feature</h2>
      <p class="locked-desc">
        Pro unlocks the full Optimize plan for this TV. Every disable and uninstall
        still goes through the safety checks first.
      </p>
      <button class="primary" onclick={() => (showPaywall = true)}>
        <span class="msr">star</span>Unlock Pro
      </button>
      {#if billing.licenseKeyEntry}
        <button class="ghost-link" onclick={() => navigate("more")}>
          Already have a key? Enter it in More
        </button>
      {/if}
    </div>
    <div class="spacer"></div>
  {:else if plan}
    {#if actionable.length > 0}
      <div class="search-box">
        <span class="msr search-icon">search</span>
        <input
          type="text"
          class="search-input"
          placeholder="Search apps or packages"
          aria-label="Search the plan"
          bind:value={searchQuery}
        />
        {#if searchQuery}
          <button class="search-clear" onclick={() => (searchQuery = "")} aria-label="Clear search">
            <span class="msr">close</span>
          </button>
        {/if}
      </div>
    {/if}

    <div class="tab-pill-box">
      <button class="tab-pill" class:active={activeTab === "recommended"} onclick={() => chooseTab("recommended")}>
        Recommended
      </button>
      <button
        class="tab-pill"
        class:active={activeTab === (mode === "optimize" ? "optional" : "all")}
        onclick={() => chooseTab(mode === "optimize" ? "optional" : "all")}
      >
        {mode === "optimize" ? "Optional apps" : "All catalog"}
      </button>
    </div>
    {#if mode === "optimize" && activeTab === "optional" && optionalItems.length > 0}
      <div class="optional-filters" role="group" aria-label="Filter optional apps">
        <button
          type="button"
          class="opt-filter-chip"
          class:active={riskFilter === "all" && !noRecentUse}
          aria-pressed={riskFilter === "all" && !noRecentUse}
          onclick={() => {
            riskFilter = "all";
            noRecentUse = false;
          }}
        >All</button>
        <button
          type="button"
          class="opt-filter-chip"
          class:active={usageReady && noRecentUse}
          aria-pressed={usageReady && noRecentUse}
          disabled={!usageReady}
          title={usageReady
            ? "Apps with no recent foreground launch in Android's ~1 year rolling history"
            : usageStatus === "loading"
              ? "Reading app usage from the TV…"
              : "Usage history is unavailable on this TV"}
          onclick={() => (noRecentUse = !noRecentUse)}
        >{usageReady
          ? "No recent use"
          : usageStatus === "loading"
            ? "Usage loading…"
            : "Usage unavailable"}</button>
        <button
          type="button"
          class="opt-filter-chip"
          class:active={riskFilter === "safe"}
          aria-pressed={riskFilter === "safe"}
          onclick={() => (riskFilter = riskFilter === "safe" ? "all" : "safe")}
        >Safe</button>
        <button
          type="button"
          class="opt-filter-chip"
          class:active={riskFilter === "caution_high"}
          aria-pressed={riskFilter === "caution_high"}
          onclick={() => (riskFilter = riskFilter === "caution_high" ? "all" : "caution_high")}
        >Caution &amp; High risk</button>
      </div>
    {/if}
    {#if mode === "optimize"}
      <div class="help-row">
        <HelpSheet title="Undoing changes">
          <p><b>Disable:</b> switch to Restore, choose Re-enable all disabled or the apps you want, then Apply restore. Restore covers catalog apps and the apps from a CleanYourTV list you chose; Emergency recovery in More re-enables every disabled app on the TV.</p>
          <p><b>Uninstall:</b> removes the app for the TV's current user, and Restore can't bring it back. Each row set to Uninstall says how to get it back: from the Play Store, or not at all for a discontinued service. If it came with the TV, Reinstall in its app sheet may bring it back while its APK is still on the TV.</p>
        </HelpSheet>
        <RemovalHelp />
      </div>
    {/if}

    <CleanYourTvListCard
      catalog={cytvCatalog}
      loadError={cytvLoadError}
      tv={session.connectedDevice?.properties ?? {}}
      choice={cytvChoice}
      lists={cytvLists}
      busy={applying}
      onChoose={chooseList}
    >
      {#snippet help()}
        <HelpSheet compact title="Where this plan comes from">
          {#each PLAN_SOURCES_HELP as paragraph (paragraph)}<p>{paragraph}</p>{/each}
        </HelpSheet>
      {/snippet}
    </CleanYourTvListCard>
    {#if cytvError}
      <p class="row-reason" role="alert">{cytvError}</p>
    {/if}

    {#if !session.isPro && mode === "optimize"}
      <div class="free-preview-card" role="region" aria-label="Free preview">
        <div class="free-preview-copy">
          <span class="free-preview-title">
            {session.hasFreeDisable ? "Plan preview · 1 free disable" : "Plan preview"}
          </span>
          <p class="free-preview-desc">
            {#if session.hasFreeDisable}
              Review what this TV can remove before unlocking Pro. You have 1 free disable to try on any Safe to remove app — re-enabling is always free.
            {:else}
              Review what this TV can remove. Unlock Pro to apply the full plan and animation tweaks.
            {/if}
          </p>
        </div>
        <div class="free-preview-actions">
          {#if session.hasFreeDisable && freeTrialCandidate && !canFreeApply}
            <button
              class="ghost small free-try-btn"
              disabled={applying}
              onclick={() => openSheet(freeTrialCandidate)}
            >
              Try free: {freeTrialCandidate.entry.name}
            </button>
          {/if}
          <button class="ghost small free-pro-btn" disabled={applying} onclick={() => (showPaywall = true)}>
            <span class="msr" aria-hidden="true">star</span>Unlock Pro
          </button>
        </div>
      </div>
    {/if}

    <div class="optimize-summary-card">
      <span class="summary-text">
        <span class="summary-count">{selectedCount}</span> selected{mode === "optimize"
          ? ` · ${recommendedSelected} recommended · ${optionalSelected} optional`
          : ""}{runningMb > 0
          ? ` · ≈ ${Math.round(runningMb)} MB of RAM in play`
          : ""}
      </span>
      <span class="bulk-actions">
        {#if mode === "restore"}
          <button class="select-all-btn" onclick={reenableAll} disabled={applying || disabledRows === 0}>Re-enable all disabled</button>
        {/if}
        <button class="select-all-btn" onclick={keepAll} disabled={applying || selectedCount === 0}>Keep all</button>
      </span>
    </div>
    {#if safetyFailed}
      <div class="stale-warning" role="alert">
        <span class="msr">warning</span>
        <span>Couldn't run the safety checks, so nothing will be applied.</span>
        <button class="retry-link" onclick={() => plan && loadSafety(plan)}>Retry</button>
      </div>
    {/if}

    {#if visibleItems.length === 0 && tabItems.length > 0}
      <p class="lede empty">
        {searchQuery.trim()
          ? `No apps on this tab match “${searchQuery.trim()}”.`
          : "No optional apps match the current filter."}
      </p>
      <button class="ghost" onclick={clearOptionalFilters}>Clear filters</button>
    {:else if visibleItems.length === 0}
      {#if mode === "optimize" && activeTab === "recommended" && safetyLoading}
        <p class="lede empty">Checking safety before showing recommendations…</p>
      {:else if mode === "optimize" && activeTab === "recommended"}
        <p class="lede empty">
          No recommended app changes are available. You can still review optional apps.
        </p>
        <button class="ghost" onclick={() => chooseTab("optional")}>Review optional apps</button>
      {:else if mode === "optimize" && activeTab === "optional"}
        <p class="lede empty">No optional app changes are available for this TV.</p>
      {:else}
        <p class="lede empty">
          Nothing to restore — no catalog apps are disabled.
        </p>
      {/if}
    {:else}
      {#snippet optimizeRow(item: OptimizePlanItem)}
        {@const tier = tierOf(safetyMap[item.entry.package])}
        {@const hardBlocked = isHardBlocked(item)}
        {@const shownReason = item.action.kind !== "enable" && tier ? reasonOf(safetyMap[item.entry.package]) : ""}
        {@const unavailable = item.action.kind !== "enable" && !tier && safetyFailed}
        {@const purpose = rowPurpose(
          mode === "optimize" ? item.entry.optimize_description : item.entry.restore_description,
          shownReason,
        )}
        <div class="optimize-item" class:blocked-row={hardBlocked}>
          <div class="row-main">
            <button
              class="item-details"
              disabled={applying}
              onclick={() => openSheet(item)}
              aria-label="Details for {item.entry.name}"
            >
              <span class="item-name">{item.entry.name}</span>
              {#if mode === "optimize" && activeTab === "optional" && item.entry.name !== item.entry.package}
                <span class="mono item-package">{item.entry.package}</span>
              {/if}
              <div class="item-meta">
                {#if item.action.kind === "enable"}
                  <span class="tier-chip restore">Restore</span>
                {:else if safetyLoading}
                  <span class="tier-chip pending">Checking safety…</span>
                {:else if tier}
                  <span class="tier-chip {tier.cls}">{tier.label}</span>
                {:else}
                  <span class="tier-chip pending">Safety unavailable</span>
                {/if}
                {#if mode === "optimize" && isReviewRow(item, statusOf(item), usageMap[item.entry.package])}
                  <span class="tier-chip review">{reviewLabel(suggestedMethod(item.entry, item.install_source ?? "unknown"))}</span>
                {/if}
                {#if mode === "optimize" && naturalAction(item) === "disable" && item.entry.uninstall_recommended && canOfferUninstall(item.entry, { fireOs: isFireOsProps(session.connectedDevice?.properties) }) && !isHardBlocked(item)}
                  <!-- Disable stays the default; Uninstall is in the app's sheet. -->
                  <span class="tier-chip review">Uninstall recommended</span>
                {/if}
                <span class="mono meta-text">
                  {actionLabel(item)}{item.memory_mb != null
                    ? ` · ${Math.round(item.memory_mb)} MB`
                    : ""}{mode === "optimize" && activeTab === "optional" && usageReady
                    ? ` · ${usageLabel(usageMap[item.entry.package])}`
                    : ""}
                </span>
              </div>
              {#if naturalAction(item) === "uninstall" && selected.has(item.entry.package)}
                <!-- Whether an uninstall can be taken back depends on the app,
                     so a row set to Uninstall says which case it is. -->
                <span class="row-uninstall">{uninstallOutcome(item.entry.package, item.entry, { fireOs: isFireOsProps(session.connectedDevice?.properties) }).short}</span>
              {/if}
            </button>
            {#if mode === "optimize" && activeTab === "optional"}
              <div class="choice-group" role="group" aria-label="Choice for {item.entry.name}">
                <button
                  class="choice-btn"
                  class:active={!selected.has(item.entry.package)}
                  disabled={applying}
                  aria-pressed={!selected.has(item.entry.package)}
                  onclick={() => keepOptional(item)}
                >Keep</button>
                <button
                  class="choice-btn action"
                  class:active={selected.has(item.entry.package) && isSelectable(item)}
                  disabled={applying || !isSelectable(item)}
                  aria-pressed={selected.has(item.entry.package) && isSelectable(item)}
                  aria-describedby={shownReason ? consequenceId(item, tier) : undefined}
                  onclick={() => chooseOptionalAction(item)}
                >{actionLabel(item)}</button>
              </div>
            {:else}
              <button
                class="toggle-switch"
                class:checked={selected.has(item.entry.package) && isSelectable(item)}
                disabled={applying || !isSelectable(item)}
                onclick={() => toggle(item)}
                aria-label="Toggle {item.entry.name}"
                aria-describedby={shownReason ? consequenceId(item, tier) : undefined}
              >
                <span class="toggle-track"><span class="toggle-knob"></span></span>
              </button>
            {/if}
          </div>
          {#if shownReason || purpose || unavailable}
            <Unfurl
              label={explainLabel(item, tier)}
              context={item.entry.name}
              open={explained.has(item.entry.package)}
              onToggle={() => toggleExplained(item.entry.package)}
              tone={explainTone(item, tier)}
            >
              {#if shownReason}<p class="row-reason" id={consequenceId(item, tier)}>{shownReason}</p>{/if}
              {#if unavailable}<p class="row-reason">Couldn't load safety details. Retry before selecting this action.</p>{/if}
              {#if purpose}<p class="row-purpose">{purpose}</p>{/if}
            </Unfurl>
          {/if}
        </div>
      {/snippet}

      {#if mode === "optimize" && activeTab === "optional"}
        <div class="optimize-list">
          {#each optionalCatalogGroups as group (group.key)}
            {@const open = isGroupOpen(group)}
            <section class="category-group" data-category-group={group.key}>
              <button
                type="button"
                class="category-heading"
                aria-expanded={open}
                onclick={() => toggleGroupOpen(group)}
              >
                <span class="category-title-wrap">
                  <span class="category-title">{group.title} ({group.items.length})</span>
                  <span class="category-sub">{group.subtitle}</span>
                </span>
                <span class="msr category-chevron" class:open aria-hidden="true">expand_more</span>
              </button>
              {#if open}
                <div class="category-items">
                  {#each group.items as item (item.entry.package)}
                    {@render optimizeRow(item)}
                  {/each}
                </div>
              {/if}
            </section>
          {/each}
          {#each visibleListedItems as item, index (item.entry.package)}
            {@const source = item.entry.listed_by?.profile ?? ""}
            {#if index === 0 || (visibleListedItems[index - 1].entry.listed_by?.profile ?? "") !== source}
              {@const listedBy = item.entry.listed_by!}
              <div class="listed-heading" data-cleanyourtv-rows={listedBy.profile}>
                <span>CleanYourTV list for <b>{listedBy.tv}</b></span>
                <span class="listed-sub">
                  Community list, not reviewed by ATV Optimizer · Disable only ·
                  <button class="list-line" onclick={() => void api.openUrl(listedBy.url)}>View list</button>
                </span>
              </div>
            {/if}
            {@render optimizeRow(item)}
          {/each}
        </div>
      {:else}
        {@const anyListed = visibleItems.some((it) => it.entry.listed_by)}
        <div class="optimize-list">
          {#each visibleItems as item, index (item.entry.package)}
            {@const source = item.entry.listed_by?.profile ?? ""}
            {#if anyListed && (index === 0 || (visibleItems[index - 1].entry.listed_by?.profile ?? "") !== source)}
              {#if item.entry.listed_by}
                {@const listedBy = item.entry.listed_by}
                <div class="listed-heading" data-cleanyourtv-rows={listedBy.profile}>
                  <span>CleanYourTV list for <b>{listedBy.tv}</b></span>
                  <span class="listed-sub">
                    Community list, not reviewed by ATV Optimizer · Disable only ·
                    <button class="list-line" onclick={() => void api.openUrl(listedBy.url)}>View list</button>
                  </span>
                </div>
              {:else}
                <div class="listed-heading catalog-heading"><b>ATV Optimizer catalog</b></div>
              {/if}
            {/if}
            {@render optimizeRow(item)}
          {/each}
        </div>
      {/if}
    {/if}
    <div class="spacer"></div>

    {#if applying}
      <div class="progress-card" role="status">
        <span class="progress-line">
          {Math.min(applyDone + 1, applyTotal)} of {applyTotal}
          {applyCurrent ? `· ${applyCurrent}` : ""}
        </span>
        <div class="progress-track">
          <div
            class="progress-fill"
            style="width: {applyTotal ? Math.round((applyDone / applyTotal) * 100) : 0}%"
          ></div>
        </div>
        <button
          class="ghost small"
          disabled={cancelRequested}
          onclick={() => (cancelRequested = true)}
        >
          {cancelRequested ? "Stopping after this app…" : "Cancel"}
        </button>
      </div>
    {:else}
      <button
        class="primary"
        disabled={selectedCount === 0 || !safetyReady || snapshotsInFlight > 0}
        onclick={handleApply}
      >
        <span class="msr">{mode === "optimize" ? "auto_fix_high" : "restore"}</span>
        {#if mode === "restore"}
          Apply restore
        {:else if session.isPro}
          Apply optimization
        {:else if canFreeApply}
          Disable 1 app (1 free)
        {:else}
          Apply optimization (Pro)
        {/if}
      </button>
      {#if mode === "optimize" && homeOffer}
        <div class="home-offer" role="status">
          <span class="msr" aria-hidden="true">home</span>
          <span class="home-offer-text">{homeOfferFireOs ? "Still on Amazon's home screen." : "Still on the stock home screen."}</span>
          <button class="home-offer-link" onclick={() => navigate("launcher")}>Switch home screen</button>
          <button class="home-offer-dismiss" onclick={dismissHome}>Dismiss</button>
        </div>
      {/if}
      {#if mode === "optimize" && lastOptimizeChanged > 0}
        <!-- Offered after the run, not before: a snapshot records the result,
             so it can set the TV up this way again but never take this run back. -->
        <div class="snapshot-offer">
          <button class="ghost snapshot-save" onclick={saveSetupSnapshot} disabled={snapshotSaving || snapshotResult?.ok === true}>
            <span class="msr">photo_camera_back</span>
            {snapshotSaving ? "Saving…" : snapshotResult?.ok ? "Snapshot saved" : "Save this setup as a snapshot"}
          </button>
          {#if snapshotResult}
            <p class="snapshot-result" class:failed={!snapshotResult.ok} role="status">{snapshotResult.message}</p>
          {/if}
          <HelpSheet title="What a snapshot is for">
            <p>Use it to set this TV up the same way again, for example after a factory reset. Restoring it from Snapshots disables the apps it recorded and puts back its Home app and settings.</p>
            <p>Restoring disables every app it recorded, with no per-app choice, on whichever TV you restore it to. Don't restore it to another TV unless nobody there uses those apps.</p>
            <p>It can't undo this run: it never re-enables or reinstalls an app, and apps this run uninstalled aren't in it. To re-enable apps, use Restore here.</p>
          </HelpSheet>
        </div>
      {/if}
    {/if}
  {/if}

  <PaywallSheet open={showPaywall} {navigate} onClose={() => (showPaywall = false)} />

  <AppSheetHost
    app={sheetApp}
    installSource={sheetSource}
    {navigate}
    onClose={() => (sheetApp = null)}
    onChanged={() => void loadPlan(mode)}
    onToast={showToast}
  />

  <ConfirmDialog
    open={applyIntent !== null}
    icon={applyIntent?.mode === "optimize" ? "auto_fix_high" : "restore"}
    title={applyIntent?.mode === "optimize"
      ? `Apply ${applyIntent.items.length} selected change${applyIntent.items.length === 1 ? "" : "s"}?`
      : `Re-enable ${applyIntent?.items.length ?? 0} app${applyIntent?.items.length === 1 ? "" : "s"}?`}
    supportWarning={applyIntent?.mode === "optimize" ? destructiveWarning(session.support) : null}
    message={applyIntent?.message ?? ""}
    confirmLabel={applyIntent?.freeDisable
      ? "Disable (1 free)"
      : applyIntent?.mode === "optimize"
        ? "Apply"
        : "Restore"}
    onConfirm={runApply}
    onCancel={cancelApplyIntent}
  >
    {#if applyIntent && applyIntent.sections.length > 0}
      <ApplyChangeList sections={applyIntent.sections} />
    {/if}
  </ConfirmDialog>

  <Toast message={toast} type={toastType} />
</div>

<style>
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

  /* Locked state */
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
  .locked-desc {
    margin: 0 0 8px;
    font-size: 13px;
    color: var(--muted);
    line-height: 1.5;
  }
  .locked-card .primary {
    max-width: 260px;
  }

  /* Mode + tabs */
  .mode-box {
    display: flex;
    gap: 8px;
    margin-bottom: 8px;
  }
  .mode-btn {
    flex: 1;
    min-height: 44px;
    padding: 8px 10px;
    border-radius: 12px;
    background: var(--surface);
    border: 1px solid var(--line);
    color: var(--muted);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .mode-btn.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
  }
  .mode-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .tab-pill-box {
    display: flex;
    padding: 4px;
    border-radius: 13px;
    background: #131519;
    border: 1px solid var(--line);
    gap: 4px;
    margin-bottom: 8px;
  }
  .tab-pill {
    flex: 1;
    min-height: 44px;
    text-align: center;
    padding: 8px 9px;
    border-radius: 10px;
    background: transparent;
    border: none;
    color: var(--muted);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }
  .tab-pill.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .help-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0 20px;
    margin-bottom: 4px;
  }

  .search-box {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 2px 6px 2px 14px;
    border-radius: 13px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-bottom: 10px;
  }
  .search-icon {
    font-size: 20px;
    color: var(--muted);
  }
  .search-input {
    flex: 1;
    min-width: 0;
    min-height: 44px;
    background: transparent;
    border: none;
    padding: 0;
    color: var(--text);
    font-family: var(--sans);
    font-size: 14px;
  }
  .search-input:focus {
    outline: none;
  }
  .search-clear {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border: none;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    flex: none;
  }
  .search-clear .msr {
    font-size: 18px;
  }

  /* Free preview banner */
  .free-preview-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 13px 15px;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-bottom: 10px;
  }
  .free-preview-copy {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .free-preview-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--teal);
  }
  .free-preview-desc {
    margin: 0;
    font-size: 12px;
    color: var(--text-soft);
    line-height: 1.45;
  }
  .free-preview-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .free-try-btn,
  .free-pro-btn {
    min-height: 40px;
    padding: 6px 12px;
    font-size: 12px;
  }
  .free-try-btn {
    border-color: color-mix(in srgb, var(--teal) 45%, transparent);
    color: var(--teal);
  }
  .free-pro-btn .msr {
    font-size: 16px;
    color: var(--accent);
  }

  /* Summary */
  .optimize-summary-card {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 12px;
    padding: 12px 15px;
    border-radius: 14px;
    background: color-mix(in srgb, var(--accent) 9%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
    margin-bottom: 8px;
  }
  .summary-text {
    flex: 1 1 8em;
    min-width: 0;
    font-size: 13px;
    color: var(--text-soft);
  }
  .summary-count {
    color: var(--accent);
    font-weight: 700;
  }
  .select-all-btn {
    flex: none;
    min-height: 44px;
    background: transparent;
    border: none;
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    color: var(--accent);
    cursor: pointer;
    padding: 0 2px;
    white-space: nowrap;
  }
  .select-all-btn:disabled {
    opacity: 0.5;
  }
  .bulk-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0 14px;
  }
  .row-uninstall {
    font-size: 11px;
    color: var(--amber);
    line-height: 1.35;
  }
  .snapshot-offer {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    margin-top: 12px;
    padding: 12px 14px;
    border-radius: 15px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .snapshot-save {
    min-height: 48px;
    gap: 8px;
    padding: 8px 14px;
    font-size: 14px;
  }
  .snapshot-save .msr {
    font-size: 20px;
  }
  .snapshot-result {
    margin: 0;
    font-size: 12px;
    color: var(--text-soft);
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .snapshot-result.failed {
    color: var(--danger);
  }
  .home-offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 8px;
    margin-top: 12px;
    color: var(--text-soft);
    font-size: 13px;
    line-height: 1.4;
  }
  .home-offer .msr {
    font-size: 18px;
  }
  .home-offer-text {
    flex: 1 1 calc(100% - 26px);
  }
  .home-offer-link,
  .home-offer-dismiss {
    min-height: 44px;
    padding: 0 4px;
    border: 0;
    background: transparent;
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .home-offer-link {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .home-offer-dismiss {
    margin-left: auto;
    color: var(--muted);
  }
  .home-offer-link:focus-visible,
  .home-offer-dismiss:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .stale-warning {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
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
    flex: none;
  }
  .retry-link {
    margin-left: auto;
    background: transparent;
    border: none;
    color: var(--amber);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
    padding: 0;
  }

  /* List */
  .optimize-list {
    display: flex;
    flex-direction: column;
    gap: 9px;
    overflow-y: auto;
  }
  .optimize-item {
    content-visibility: auto;
    contain-intrinsic-size: auto 110px;
    display: flex;
    flex-direction: column;
    padding: 13px 14px 6px;
    border-radius: 15px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  /* Trailing controls center on the whole name / status block. */
  .row-main {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .row-main:last-child {
    padding-bottom: 7px;
  }
  /* No negative margins: the toggle's 44px target must not cover the details
     button, and its focus ring has to stay inside the card, which clips paint
     (content-visibility). */
  .optimize-item > :global(.unfurl-panel) {
    margin: 2px 0 7px;
  }
  .optimize-item.blocked-row {
    border-color: color-mix(in srgb, var(--danger) 30%, transparent);
  }
  .item-details {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    justify-content: center;
    gap: 4px;
    min-width: 0;
    min-height: 44px;
    padding: 0;
    border: none;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .item-details:disabled {
    cursor: default;
  }
  .item-name {
    font-size: 14px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .item-package {
    color: var(--muted);
    font-size: 10px;
    overflow-wrap: anywhere;
  }
  .item-meta {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }
  .tier-chip {
    font-size: 10px;
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    flex: none;
    white-space: nowrap;
  }
  .tier-chip.review {
    color: var(--text-soft);
    background: color-mix(in srgb, var(--text) 6%, transparent);
    text-transform: none;
    letter-spacing: 0;
  }
  .tier-chip.unknown,
  .tier-chip.restore {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 7%, transparent);
  }
  .tier-chip.safe {
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
  }
  .tier-chip.caution {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 14%, transparent);
  }
  .tier-chip.high-risk {
    color: var(--high-risk);
    background: color-mix(in srgb, var(--high-risk) 14%, transparent);
  }
  .tier-chip.blocked {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .tier-chip.pending {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 7%, transparent);
    text-transform: none;
  }
  .meta-text {
    font-size: 10px;
    color: var(--muted);
  }
  .choice-group {
    width: min(138px, 42%);
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: none;
  }
  .choice-btn {
    min-height: 34px;
    padding: 6px 8px;
    border-radius: 9px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--muted);
    font-family: var(--sans);
    font-size: 10px;
    font-weight: 650;
    line-height: 1.2;
  }
  .choice-btn.active {
    border-color: color-mix(in srgb, var(--teal) 55%, transparent);
    background: color-mix(in srgb, var(--teal) 10%, transparent);
    color: var(--teal);
  }
  .choice-btn.action.active {
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent);
  }
  .choice-btn:disabled {
    opacity: 0.45;
  }

  /* Toggle */
  .toggle-switch {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    padding: 0;
    border: none;
    background: transparent;
    flex: none;
    cursor: pointer;
  }
  .toggle-switch:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 999px;
  }
  .toggle-track {
    position: relative;
    display: block;
    box-sizing: border-box;
    width: 44px;
    height: 26px;
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--line);
    transition: background-color 0.2s;
  }
  .toggle-switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .toggle-switch.checked .toggle-track {
    background: var(--accent);
    border-color: transparent;
  }
  .toggle-knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--text-soft);
    transition: transform 0.2s;
  }
  .toggle-switch.checked .toggle-knob {
    transform: translateX(18px);
    background: var(--accent-ink);
  }

  /* Apply progress */
  .progress-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 15px;
    border-radius: 15px;
    background: var(--surface);
    border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .progress-line {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--text-soft);
  }
  .progress-track {
    height: 7px;
    border-radius: 4px;
    background: var(--canvas);
    overflow: hidden;
  }
  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 0.2s ease;
  }
  .listed-heading {
    display: grid;
    gap: 2px;
    padding: 14px 4px 4px;
    border-top: 1px solid var(--line);
    font-size: 0.9rem;
    overflow-wrap: anywhere;
  }
  .listed-sub {
    color: var(--text-soft);
    font-size: 0.8rem;
  }
  .listed-heading.catalog-heading {
    border-top: 0;
    padding-top: 4px;
  }
  .list-line {
    display: inline;
    width: auto;
    min-height: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    font-size: inherit;
    text-decoration: underline;
  }
  .optional-filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .opt-filter-chip {
    min-height: 44px;
    display: inline-flex;
    align-items: center;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .opt-filter-chip.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  .opt-filter-chip:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .category-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
  }
  .category-heading {
    box-sizing: border-box;
    width: 100%;
    min-height: 44px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 4px;
    border: 0;
    border-top: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    text-align: left;
    font-family: var(--sans);
    cursor: pointer;
  }
  .category-title-wrap {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .category-title {
    font-size: 0.9rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }
  .category-sub {
    font-size: 0.78rem;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .category-chevron {
    flex: none;
    color: var(--muted);
    font-size: 20px;
    transition: transform 0.15s ease;
  }
  .category-chevron.open {
    transform: rotate(180deg);
  }
  .category-items {
    display: flex;
    flex-direction: column;
    gap: 9px;
  }
  @media (prefers-reduced-motion: reduce) {
    .category-chevron {
      transition: none;
    }
  }
</style>
