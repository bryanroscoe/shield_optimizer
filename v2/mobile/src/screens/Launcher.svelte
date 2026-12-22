<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { modal } from "../lib/modal";
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import type { Screen } from "../lib/router.svelte";
  import type {
    CurrentLauncher,
    FireOsLauncherStatus,
    LauncherStatus,
    OtherPackage,
  } from "../lib/types";
  import {
    isInstalled,
    setupHelperView,
    sourceSiteHost,
    sourceSites,
    stockDisableGate,
    stockDisableMessage,
    takeoverTurnsOffSetupHelper,
  } from "../lib/launcherView";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import PaywallSheet from "../components/PaywallSheet.svelte";
  import Toast from "../components/Toast.svelte";
  import SetupWraithCard from "../components/SetupWraithCard.svelte";
  import LauncherDiagnostics from "../components/LauncherDiagnostics.svelte";
  import HomeAppPicker from "../components/HomeAppPicker.svelte";
  import StockTakeoverDialog from "../components/StockTakeoverDialog.svelte";
  import FireOsToolsSection from "../components/FireOsToolsSection.svelte";
  import { destructiveWarning } from "../../../shared/support";

  let {
    navigate,
    back,
  }: { navigate: (screen: Screen) => void; back: () => void } = $props();

  let loading = $state(true);
  let loaded = $state(false);
  let error = $state("");
  let launchers = $state<LauncherStatus[]>([]);
  let current = $state<CurrentLauncher | null>(null);
  let fireOsStatus = $state<FireOsLauncherStatus | null>(null);
  const isFireOs = $derived(fireOsStatus?.fire_os === "fire_os");
  const isNotFireOs = $derived(fireOsStatus?.fire_os === "not_fire_os");
  const isFireOsUnknown = $derived(
    loaded && (fireOsStatus === null || fireOsStatus.fire_os === "unknown"),
  );
  // Unread accessibility settings claim nothing: no launcher is active, and
  // only the free Turn off is offered.
  const fireOsReadable = $derived(fireOsStatus?.settings_readable === true);
  let fireOsConfirm = $state<LauncherStatus | null>(null);
  // null until the check answers; the warning only renders on a real `true`.
  let channelDisabled = $state<boolean | null>(null);
  let currentReadFailed = $state(false);
  let busyPkg = $state("");
  let progress = $state("");
  let showPaywall = $state(false);
  let loadGeneration = 0;
  let shownSerial = session.serial;
  let shownConnection = session.generation;
  let destroyed = false;
  function valid(serial: string, connection: number) {
    return !destroyed && session.isConnected && serial === session.serial && connection === session.generation;
  }
  function intentValid() { return valid(shownSerial, shownConnection); }

  // Stock-takeover confirm: set_default_launcher reports when the only way to
  // switch is disabling the active stock launcher — we ask before retrying.
  let takeover = $state<{ pkg: string; name: string } | null>(null);
  // Disable confirm for a row (stock launcher or Setup Wraith).
  let disableConfirm = $state<LauncherStatus | null>(null);
  // Follow-up prompt after switching to a custom launcher while stock stays enabled.
  let postSwitchStockPrompt = $state<{
    stock: LauncherStatus;
    launcherPkg: string;
    launcherName: string;
  } | null>(null);
  let storeCheckBusy = $state(false);

  function launcherSettingsHint(pkg: string, name?: string): string {
    if (pkg === "com.spocky.projengmenu") {
      return "Tip: Open Projectivy Launcher › Settings › General › Override current launcher to keep Home mapped cleanly.";
    }
    return `Tip: Check ${name || "your new launcher"}'s own Settings for any Home-button or default-launcher options.`;
  }

  // The last not-ok row action, kept on screen (a toast is gone before a long
  // backend sentence can be read) with its diagnostics to copy.
  let actionNote = $state("");
  let actionDiagnostics = $state<string[]>([]);

  // "Open Play Store on TV" worked; the list re-reads until the app shows up.
  let storeOpened = $state<{ serial: string; pkg: string; name: string; checking: boolean } | null>(
    null,
  );
  let storeTimer: ReturnType<typeof setInterval> | undefined;
  let storePollBusy = false;
  // Clipboard refused for a source-site link: show it to select by hand.
  let linkShown = $state<{ name: string; url: string } | null>(null);

  // Advanced: set another app as Home. Every installed app, not only the ones
  // that declare a Home screen. Taking over from stock is its own step.
  let advancedOpen = $state(false);
  let pickerOpen = $state(false);
  let pickerPackages = $state<OtherPackage[]>([]);
  let pickerLoading = $state(false);
  let pickerError = $state("");
  let pickerSerial = "";
  let pickerGeneration = 0;
  let choice = $state<OtherPackage | null>(null);
  let activity = $state("");
  let homeBusy = $state<"set" | "stock" | null>(null);
  let homeResult = $state<{ ok: boolean; text: string } | null>(null);
  let homeDiagnostics = $state<string[]>([]);
  /// The last set_home_any said the stock launcher is what's in the way, for this app.
  let stockHoldsHomeFor = $state<string | null>(null);
  let stockConfirmOpen = $state(false);

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(msg: string, type: "success" | "error" | "info" = "info") {
    toast = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 3800);
  }

  function isLocked(e: unknown): boolean {
    return String(e).includes("LOCKED:");
  }

  function noteFailure(text: string, diagnostics: string[] = []) {
    actionNote = text;
    actionDiagnostics = diagnostics;
  }

  function clearNote() {
    actionNote = "";
    actionDiagnostics = [];
  }

  /// Re-read the TV's launcher state. Resolves true when the launcher list
  /// itself was read for the TV that is still connected.
  async function load(): Promise<boolean> {
    const serial = session.serial;
    const connection = session.generation;
    const generation = ++loadGeneration;
    if (!serial || !session.isConnected) {
      error = "No TV connected.";
      loading = false;
      return false;
    }
    loading = launchers.length === 0;
    error = "";
    const [rows, cur, chan, fireOs] = await Promise.allSettled([
      api.listLaunchers(serial),
      api.currentLauncher(serial),
      api.channelProviderDisabled(serial),
      api.fireOsLauncherStatus(serial),
    ]);
    if (generation !== loadGeneration || !valid(serial, connection)) return false;
    if (rows.status === "fulfilled") {
      launchers = rows.value;
      error = "";
    } else {
      error = String(rows.reason);
    }
    if (cur.status === "fulfilled") {
      current = cur.value;
      currentReadFailed = false;
    } else {
      current = null;
      currentReadFailed = true;
    }
    channelDisabled = chan.status === "fulfilled" ? chan.value : null;
    fireOsStatus = fireOs.status === "fulfilled" ? fireOs.value : null;
    loaded = true;
    loading = false;
    return rows.status === "fulfilled";
  }

  /// Every launcher action ends here, ok or not: a not-ok result can still
  /// have landed (stock disabled with its helper left on, a switch that took
  /// a beat longer than the backend's poll), so the screen shows what the TV
  /// reports now rather than what the action hoped for (#157/#158).
  async function reread(serial: string, connection: number): Promise<boolean> {
    if (!valid(serial, connection)) return false;
    progress = "Refreshing the launcher list";
    session.invalidateAll();
    return load();
  }

  onDestroy(() => {
    destroyed = true;
    ++loadGeneration;
    ++pickerGeneration;
    stopStorePoll();
    clearTimeout(toastTimer);
  });

  // A new connection invalidates all reads and pending intent, even at the same endpoint.
  $effect(() => {
    const serial = session.serial;
    const connection = session.generation;
    void session.liveness;
    untrack(() => {
      shownConnection = connection;
      shownSerial = serial;
      loaded = false;
      fireOsStatus = null;
      ++loadGeneration;
      busyPkg = "";
      homeBusy = null;
      progress = "";
      toast = "";
      showPaywall = false;
      clearTimeout(toastTimer);
      stopStorePoll();
      storePollBusy = false;
      storeOpened = null;
      linkShown = null;
      clearNote();
      takeover = null;
      disableConfirm = null;
      postSwitchStockPrompt = null;
      stockConfirmOpen = false;
      pickerGeneration += 1;
      pickerOpen = false;
      pickerPackages = [];
      pickerSerial = "";
      pickerLoading = false;
      pickerError = "";
      choice = null;
      activity = "";
      homeResult = null;
      homeDiagnostics = [];
      stockHoldsHomeFor = null;
      launchers = [];
      current = null;
      fireOsStatus = null;
      fireOsConfirm = null;
      channelDisabled = null;
      void load();
    });
  });

  const anyBusy = $derived(busyPkg !== "" || homeBusy !== null);
  const currentPkg = $derived(current?.package ?? null);
  // With the Home app unknown, any stock row could be the only Home screen.
  const stockDisableBlocked = $derived(currentPkg === null);
  const STOCK_DISABLE_BLOCKED =
    "Disable is off until the TV reports its current Home app, so this can't remove the only Home screen. Tap Retry above.";
  const activeRow = $derived(
    currentPkg ? launchers.find((l) => l.entry.package === currentPkg) : undefined,
  );
  const activeLabel = $derived(activeRow?.entry.name ?? currentPkg ?? "");
  const wraith = $derived(setupHelperView(launchers));
  const takeoverTurnsOffWraith = $derived(takeoverTurnsOffSetupHelper(launchers));
  const homePackages = $derived(new Set(launchers.map((l) => l.entry.package)));
  const gate = $derived(
    stockDisableGate({
      launchers,
      choice: choice?.package ?? "",
      currentPkg,
      stockHoldsHomeFor,
    }),
  );

  function nameOf(pkg: string): string {
    return launchers.find((l) => l.entry.package === pkg)?.entry.name ?? pkg;
  }

  function iconFor(l: LauncherStatus): string {
    if (l.stock) return "tv";
    if (l.other) return "widgets";
    return "grid_view";
  }

  function subtitle(l: LauncherStatus): string {
    if (l.stock) return l.enabled ? "Stock launcher" : "Stock launcher · disabled";
    if (l.setup_helper) {
      return l.enabled
        ? "Google TV setup helper, not a launcher"
        : "Google TV setup helper · off";
    }
    if (l.other) return l.enabled ? "Home-capable app" : "Home-capable app · disabled";
    if (!l.installed) return "Not installed";
    return l.enabled ? "Installed" : "Installed · disabled";
  }

  async function setDefault(l: LauncherStatus, allowStockDisable = false) {
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    const name = l.entry.name;
    busyPkg = l.entry.package;
    progress = "";
    clearNote();
    let locked = false;
    let offer: { pkg: string; name: string } | null = null;
    let promptStockDisable = false;
    try {
      const res = await api.setDefaultLauncher(
        serial,
        l.entry.package,
        allowStockDisable,
        (msg) => { if (valid(serial, connection)) progress = msg; },
      );
      if (!valid(serial, connection)) return;
      if (res.ok) {
        let text =
          res.strategy === "disable_stock_takeover"
            ? `${name} is now your Home app. The stock launcher was disabled to hand Home over; you can re-enable it here anytime.`
            : `${name} is now your Home app.`;
        if (res.strategy !== "disable_stock_takeover" && !l.stock && isNotFireOs) {
          promptStockDisable = true;
        }
        // A successful switch only carries `last_error` as a follow-up note.
        if (res.last_error) text += ` ${res.last_error}`;
        showToast(text, res.last_error ? "info" : "success");
      } else if (res.stock_takeover_available && !allowStockDisable) {
        offer = { pkg: l.entry.package, name };
      } else {
        const text = res.last_error || "Couldn't switch launcher.";
        showToast(text, "error");
        noteFailure(text, res.diagnostics ?? []);
      }
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        locked = true;
        showPaywall = true;
      } else {
        showToast(String(e), "error");
        noteFailure(String(e));
      }
    } finally {
      if (!valid(serial, connection)) return;
      // A locked call never reached the TV, so there is nothing to re-read.
      if (!locked) await reread(serial, connection);
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
      // Offered only once the row is idle: a confirm during the re-read would
      // otherwise hit the busy guard and be dropped without a word.
      if (offer) takeover = offer;
      else if (promptStockDisable && currentPkg === l.entry.package && !stockDisableBlocked) {
        const enabledStock = launchers.find(
          (row) => row.stock && row.enabled && row.entry.package !== currentPkg,
        );
        if (enabledStock) {
          postSwitchStockPrompt = {
            stock: enabledStock,
            launcherPkg: l.entry.package,
            launcherName: name,
          };
        }
      }
    }
  }

  /// The TV can change its Home app while the prompt is open, so read it again before disabling.
  async function confirmPostSwitchDisable() {
    const prompt = postSwitchStockPrompt;
    postSwitchStockPrompt = null;
    const serial = session.serial;
    const connection = session.generation;
    if (!prompt || !intentValid() || anyBusy || !serial) return;
    busyPkg = prompt.stock.entry.package;
    progress = "Checking the Home app";
    const read = await reread(serial, connection);
    if (!valid(serial, connection)) return;
    busyPkg = "";
    progress = "";
    if (!read || currentPkg !== prompt.launcherPkg) {
      noteFailure(`Couldn't confirm that ${prompt.launcherName} is still the Home app. Nothing was disabled.`);
      return;
    }
    await doDisable(prompt.stock);
  }

  async function confirmTakeover() {
    const t = takeover;
    takeover = null;
    if (!t || !intentValid()) return;
    const row = launchers.find((l) => l.entry.package === t.pkg);
    if (!row) {
      showToast(`${t.name} is no longer listed on this TV. Nothing was changed.`, "error");
      return;
    }
    if (anyBusy) {
      showToast("Another launcher action is still running. Nothing was changed; try again when it finishes.", "error");
      return;
    }
    await setDefault(row, true);
  }

  async function doDisable(l: LauncherStatus) {
    disableConfirm = null;
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    if (l.stock && stockDisableBlocked) {
      noteFailure(STOCK_DISABLE_BLOCKED);
      return;
    }
    busyPkg = l.entry.package;
    progress = l.setup_helper ? "Disabling Google TV's setup helper" : "Disabling";
    clearNote();
    let locked = false;
    try {
      const res = l.setup_helper
        ? await api.disableSetupHelper(serial, l.entry.package)
        : await api.disableLauncher(serial, l.entry.package);
      if (!valid(serial, connection)) return;
      const text = res.ok
        ? res.message || `${l.entry.name} disabled.`
        : `Couldn't fully disable ${l.entry.name}: ${res.message.trim() || "failed"}`;
      showToast(text, res.ok ? "success" : "error");
      if (!res.ok) noteFailure(text);
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        locked = true;
        showPaywall = true;
      } else {
        showToast(String(e), "error");
        noteFailure(String(e));
      }
    } finally {
      if (!valid(serial, connection)) return;
      if (!locked) await reread(serial, connection);
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  async function turnOffWraith() {
    const serial = session.serial;
    const connection = session.generation;
    const row = wraith?.row;
    if (!intentValid() || anyBusy || !serial || !row) return;
    busyPkg = row.entry.package;
    progress = "Disabling Google TV's setup helper";
    clearNote();
    let locked = false;
    try {
      const r = await api.disableSetupHelper(serial, row.entry.package);
      if (!valid(serial, connection)) return;
      if (r.ok) {
        showToast("Setup Wraith is disabled. Press Home on the TV to check that your launcher opens.", "success");
      } else {
        const text = `Couldn't disable Setup Wraith: ${r.message.trim() || "failed"}`;
        showToast(text, "error");
        noteFailure(text);
      }
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        locked = true;
        showPaywall = true;
      } else {
        showToast(String(e), "error");
        noteFailure(String(e));
      }
    } finally {
      if (!valid(serial, connection)) return;
      if (!locked) await reread(serial, connection);
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  async function reenableWraith() {
    const serial = session.serial;
    const connection = session.generation;
    const row = wraith?.row;
    if (!intentValid() || anyBusy || !serial || !row) return;
    const pkg = row.entry.package;
    const prev = currentPkg;
    const prevName = prev ? nameOf(prev) : "";
    busyPkg = pkg;
    progress = "Re-enabling Google TV's setup helper";
    clearNote();
    try {
      const r = await api.enablePackage(serial, pkg);
      if (!valid(serial, connection)) return;
      const read = await reread(serial, connection);
      if (!valid(serial, connection)) return;
      if (!r.ok) {
        const text = `Couldn't re-enable Setup Wraith: ${r.message.trim() || "failed"}`;
        showToast(text, "error");
        noteFailure(text);
        return;
      }
      // Android can hand Home to a package whose state just changed.
      // Re-enabling is not switching, so put the previous default back.
      if (read && prev && prev !== pkg && currentPkg === pkg) {
        if (!session.isPro) {
          const text = `Setup Wraith is re-enabled, and Android gave it the Home button. Set ${prevName} as default again to switch back.`;
          showToast(text, "info");
          noteFailure(text);
          return;
        }
        progress = `Restoring ${prevName} as default`;
        const backRes = await api.setDefaultLauncher(serial, prev);
        if (!valid(serial, connection)) return;
        await reread(serial, connection);
        if (!valid(serial, connection)) return;
        if (backRes.ok) {
          showToast(
            `Setup Wraith is re-enabled. Android gave it the Home button, so ${prevName} was set as default again.`,
            "success",
          );
        } else {
          const text =
            `Setup Wraith is re-enabled, and Android gave it the Home button. Couldn't set ${prevName} back` +
            `${backRes.last_error ? `: ${backRes.last_error}` : "."} Use Set default on your launcher.`;
          showToast(text, "error");
          noteFailure(text, backRes.diagnostics ?? []);
        }
      } else {
        showToast("Setup Wraith is re-enabled.", "success");
      }
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) showPaywall = true;
      else {
        showToast(String(e), "error");
        noteFailure(String(e));
      }
      await reread(serial, connection);
    } finally {
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  function stopStorePoll() {
    if (storeTimer) clearInterval(storeTimer);
    storeTimer = undefined;
  }

  function dismissStoreModal() {
    stopStorePoll();
    storeOpened = null;
    storeCheckBusy = false;
  }

  async function checkStoreInstallNow() {
    const active = storeOpened;
    if (!active || storeCheckBusy || loading || anyBusy) return;
    const serial = active.serial;
    const connection = session.generation;
    storeCheckBusy = true;
    try {
      await load();
    } finally {
      storeCheckBusy = false;
    }
    if (!valid(serial, connection) || storeOpened?.pkg !== active.pkg) return;
    if (isInstalled(launchers, active.pkg)) {
      dismissStoreModal();
      showToast(`${active.name} is installed.`, "success");
    }
  }

  /// The install happens on the TV, out of our sight, so look again every 5 s
  /// for a minute and stop as soon as the app shows up.
  function startStorePoll(serial: string, connection: number, pkg: string, name: string) {
    stopStorePoll();
    storeOpened = { serial, pkg, name, checking: true };
    const deadline = Date.now() + 60_000;
    storeTimer = setInterval(async () => {
      if (!valid(serial, connection)) {
        stopStorePoll();
        storeOpened = null;
        return;
      }
      if (Date.now() > deadline) {
        stopStorePoll();
        if (storeOpened?.pkg === pkg) storeOpened = { ...storeOpened, checking: false };
        return;
      }
      if (loading || anyBusy || storePollBusy) return;
      storePollBusy = true;
      try {
        await load();
      } finally {
      if (!valid(serial, connection)) return;
        storePollBusy = false;
      }
      if (valid(serial, connection) && storeOpened?.pkg === pkg && isInstalled(launchers, pkg)) {
        stopStorePoll();
        storeOpened = null;
        showToast(`${name} is installed.`, "success");
      }
    }, 5_000);
  }

  async function install(l: LauncherStatus) {
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    busyPkg = l.entry.package;
    progress = "Opening the Play Store";
    stopStorePoll();
    storeOpened = null;
    try {
      const res = await api.openPlayStore(serial, l.entry.package);
      if (!valid(serial, connection)) return;
      if (res.ok) startStorePoll(serial, connection, l.entry.package, l.entry.name);
      else showToast(res.message.trim() || "Couldn't open the Play Store on the TV.", "error");
    } catch (e) {
      if (!valid(serial, connection)) return;
      showToast(String(e), "error");
    } finally {
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  async function installFireOsApk(l: LauncherStatus) {
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    busyPkg = l.entry.package;
    progress = "Picking APK";
    clearNote();
    try {
      const picked = await api.importPick("launcher_apk");
      if (!valid(serial, connection)) {
        if (picked.status === "picked") void api.discardImport(picked.batch).catch(() => {});
        return;
      }
      if (picked.status === "canceled") return;
      progress = "Verifying signature & installing";
      const res = await api.installVerifiedLauncherApk(serial, l.entry.package, picked.batch);
      if (!valid(serial, connection)) return;
      if (res.ok) {
        showToast(
          `${l.entry.name} verified and installed. Tap Turn on when you're ready to turn on its accessibility service.`,
          "success",
        );
      } else {
        const text = res.hint ? `${res.hint} (${res.message})` : res.message;
        showToast(text, "error");
        noteFailure(text);
      }
      await reread(serial, connection);
    } catch (e) {
      if (!valid(serial, connection)) return;
      showToast(String(e), "error");
      noteFailure(String(e));
    } finally {
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  function requestEnableFireOs(l: LauncherStatus) {
    if (!session.isPro) {
      showPaywall = true;
      return;
    }
    fireOsConfirm = l;
  }

  async function confirmEnableFireOs(l: LauncherStatus) {
    fireOsConfirm = null;
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    busyPkg = l.entry.package;
    progress = "Enabling accessibility service";
    clearNote();
    let locked = false;
    try {
      const res = await api.enableFireOsLauncher(serial, l.entry.package);
      if (!valid(serial, connection)) return;
      showToast(res.message, res.ok ? "success" : "error");
      if (!res.ok) noteFailure(res.message, res.diagnostics ?? []);
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        locked = true;
        showPaywall = true;
      } else {
        showToast(String(e), "error");
        noteFailure(String(e));
      }
    } finally {
      if (!valid(serial, connection)) return;
      if (!locked) await reread(serial, connection);
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  async function turnOffFireOs(l: LauncherStatus) {
    const serial = session.serial;
    const connection = session.generation;
    if (!intentValid() || anyBusy || !serial) return;
    busyPkg = l.entry.package;
    progress = "Turning off accessibility service";
    clearNote();
    try {
      const res = await api.disableFireOsLauncher(serial, l.entry.package);
      if (!valid(serial, connection)) return;
      showToast(res.message, res.ok ? "success" : "error");
      if (!res.ok) noteFailure(res.message, res.diagnostics ?? []);
    } catch (e) {
      if (!valid(serial, connection)) return;
      showToast(String(e), "error");
      noteFailure(String(e));
    } finally {
      if (!valid(serial, connection)) return;
      await reread(serial, connection);
      if (!valid(serial, connection)) return;
      busyPkg = "";
      progress = "";
    }
  }

  /// A launcher's official page, for one the TV's Play Store doesn't carry.
  /// Nothing is downloaded or installed. The link goes to the phone's browser;
  /// if that fails it is copied instead.
  async function openSourceSite(l: LauncherStatus, url: string) {
    const host = sourceSiteHost(url);
    if (!host) return;
    linkShown = null;
    try {
      await api.openUrl(url);
      return;
    } catch {
      // Fall through to copying.
    }
    try {
      await navigator.clipboard.writeText(url);
      showToast(`Copied the ${host} link for ${l.entry.name}. Paste it into your phone's browser.`, "info");
    } catch {
      linkShown = { name: l.entry.name, url };
    }
  }

  async function loadPicker(force = false) {
    const serial = session.serial;
    const connection = session.generation;
    if (!serial || !session.isConnected) {
      pickerError = "No TV connected.";
      return;
    }
    if (!force && pickerSerial === serial && pickerPackages.length > 0) return;
    const generation = ++pickerGeneration;
    pickerLoading = true;
    pickerError = "";
    try {
      const rows = await api.listInstalledPackages(serial);
      if (generation !== pickerGeneration || !valid(serial, connection)) return;
      pickerPackages = rows;
      pickerSerial = serial;
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (generation !== pickerGeneration || !valid(serial, connection)) return;
      pickerError = String(e);
    } finally {
      if (!valid(serial, connection)) return;
      if (generation === pickerGeneration) pickerLoading = false;
    }
  }

  function openPicker() {
    if (!intentValid()) return;
    pickerOpen = true;
    void loadPicker();
  }

  function pick(p: OtherPackage) {
    if (!intentValid()) return;
    choice = p;
    pickerOpen = false;
    homeResult = null;
    homeDiagnostics = [];
    stockHoldsHomeFor = null;
    stockConfirmOpen = false;
  }

  async function setHomeFromPicker() {
    const serial = session.serial;
    const connection = session.generation;
    const pkg = choice?.package;
    if (!intentValid() || anyBusy || !serial || !pkg) return;
    homeBusy = "set";
    homeResult = null;
    homeDiagnostics = [];
    stockConfirmOpen = false;
    let locked = false;
    try {
      const r = await api.setHomeAny(serial, pkg, activity.trim() || null);
      if (!valid(serial, connection)) return;
      // The backend's sentence says exactly what Android did; `ok` is only
      // true once the TV confirmed the app holds Home.
      homeResult = { ok: r.ok, text: r.message };
      stockHoldsHomeFor = r.stock_holds_home ? pkg : null;
      homeDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        locked = true;
        showPaywall = true;
      } else {
        homeResult = { ok: false, text: String(e) };
      }
    } finally {
      if (!valid(serial, connection)) return;
      if (!locked) await reread(serial, connection);
      if (!valid(serial, connection)) return;
      homeBusy = null;
      progress = "";
    }
  }

  async function disableStock(saveFirst: boolean) {
    stockConfirmOpen = false;
    const serial = session.serial;
    const connection = session.generation;
    const pkg = choice?.package;
    if (!intentValid() || anyBusy || !serial || !pkg) return;
    homeBusy = "stock";
    homeResult = null;
    homeDiagnostics = [];
    if (saveFirst) {
      try {
        await api.saveSnapshot(serial, session.deviceLabel, "Before disabling the stock launcher");
      } catch (e) {
      if (!valid(serial, connection)) return;
        if (isLocked(e)) showPaywall = true;
        if (valid(serial, connection)) {
          homeResult = {
            ok: false,
            text: `The snapshot wasn't saved, so the stock launcher wasn't changed.${isLocked(e) ? "" : ` ${String(e)}`}`,
          };
        }
        homeBusy = null;
        return;
      }
      if (!valid(serial, connection)) return;
    }
    const expectWraithOff = takeoverTurnsOffWraith;
    try {
      const r = await api.disableStockLauncher(serial, pkg);
      if (!valid(serial, connection)) return;
      stockHoldsHomeFor = null;
      const read = await reread(serial, connection);
      if (!valid(serial, connection)) return;
      const helperAfter = read ? (setupHelperView(launchers)?.state ?? null) : null;
      homeResult = { ok: r.ok, text: stockDisableMessage(r, pkg, expectWraithOff, helperAfter) };
      homeDiagnostics = r.ok ? [] : (r.diagnostics ?? []);
    } catch (e) {
      if (!valid(serial, connection)) return;
      if (isLocked(e)) {
        showPaywall = true;
      } else {
        homeResult = { ok: false, text: String(e) };
        await reread(serial, connection);
      }
    } finally {
      if (!valid(serial, connection)) return;
      homeBusy = null;
      progress = "";
    }
  }
</script>

<div class="screen">
  <div class="topline">
    <div class="header-left">
      <button class="iconbtn" onclick={back} aria-label="Back">
        <span class="msr">arrow_back</span>
      </button>
    </div>
    <h3 class="header-title">Launcher</h3>
    <button class="iconbtn" onclick={() => load()} disabled={anyBusy || loading} aria-label="Refresh">
      <span class="msr">refresh</span>
    </button>
  </div>

  {#if loading}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Reading launchers…</span>
    </div>
  {:else if error}
    <p class="error">{error}</p>
    <button class="primary" onclick={() => load()}>Retry</button>
    <div class="spacer"></div>
  {:else}
    <div class="launcher-content">
      <!-- Active home screen -->
      {#if isFireOs && !fireOsReadable}
        <div class="active-card unknown">
          <div class="active-icon"><span class="msr">error</span></div>
          <div class="active-body">
            <span class="active-eyebrow">Active launcher (Fire OS)</span>
            <span class="active-name">Couldn't read the accessibility settings</span>
            <span class="active-hint">The active launcher is unknown. Turn off still works.</span>
          </div>
          <button class="l-btn" disabled={anyBusy} onclick={() => load()}>Retry</button>
        </div>
      {:else if isFireOs}
        {@const fireActive = fireOsStatus?.active_launcher ?? null}
        <div class="active-card">
          <div class="active-icon"><span class="msr">home</span></div>
          <div class="active-body">
            <span class="active-eyebrow">Active launcher (Fire OS)</span>
            <span class="active-name">
              {fireActive ? nameOf(fireActive) : activeLabel || "Amazon TV Launcher (Stock)"}
            </span>
            <span class="active-hint">
              {fireActive
                ? "Active via accessibility service. Amazon's launcher stays enabled."
                : "Amazon's launcher stays enabled and untouched."}
            </span>
          </div>
          <span class="default-badge">{fireActive ? "SERVICE" : "STOCK"}</span>
        </div>
      {:else if isFireOsUnknown}
        <div class="active-card unknown fire-os-unknown-banner">
          <div class="active-icon"><span class="msr">error</span></div>
          <div class="active-body">
            <span class="active-eyebrow">Launcher status</span>
            <span class="active-name">Couldn't check for Fire OS</span>
            <span class="active-hint">Launcher switching is paused until this TV reports its system type.</span>
          </div>
          <button class="l-btn" disabled={anyBusy} onclick={() => load()}>Retry</button>
        </div>
      {:else}
        <div class="active-card" class:unknown={activeLabel === ""}>
          <div class="active-icon"><span class="msr">{activeLabel === "" ? "error" : "home"}</span></div>
          <div class="active-body">
            <span class="active-eyebrow">Active home screen</span>
            {#if activeLabel === ""}
              <span class="active-name">Couldn't read the current launcher</span>
              <span class="active-hint">
                {currentReadFailed
                  ? "The TV didn't respond when asked for its Home app."
                  : "The TV didn't report a Home app."} Switching still works.
              </span>
            {:else}
              <span class="active-name">{activeLabel}</span>
              {#if current?.note}
                <span class="active-hint">{current.note}</span>
              {/if}
            {/if}
          </div>
          {#if activeLabel !== ""}
            <span class="default-badge">DEFAULT</span>
          {:else}
            <button class="l-btn" disabled={anyBusy} onclick={() => load()}>Retry</button>
          {/if}
        </div>
      {/if}

      {#if isFireOs}
        <div class="callout accent" role="status">
          <span class="msr">info</span>
          <span class="callout-text">
            Fire OS keeps Amazon's launcher enabled. Supported launchers use an accessibility
            service instead.
          </span>
        </div>
      {/if}

      {#if channelDisabled}
        <div class="callout amber">
          <span class="msr">warning</span>
          <span class="callout-text">
            <span class="mono">com.android.providers.tv</span> is disabled on this TV. Watch Next and
            Continue Watching rows from Netflix, Disney+, Apple TV and others stay empty until you
            re-enable it in Apps.
          </span>
        </div>
      {/if}

      <div class="section-head-row">
        <span class="section-label nomargin">Available launchers</span>
        <HelpSheet compact title="About changing launchers">
          {#if isFireOs}
            <p>
              Fire OS has no Play Store and blocks disabling Amazon's launcher, so ATV Optimizer
              leaves Amazon's launcher untouched.
            </p>
            <p>
              Download the official APK from the developer's release page, then tap Install APK. The
              app verifies the APK's package name and signing certificate before installing and never
              downloads APKs itself.
            </p>
            <p>
              Turning on the launcher's accessibility service lets it open whenever Amazon's home
              screen appears. This flow hasn't been tested on Fire TV hardware yet, and Snapshots
              don't capture accessibility settings.
            </p>
          {:else}
            <p>
              Changing the launcher is reversible: set the stock launcher back as default anytime. A
              snapshot records which Home app was active; it never re-enables or reinstalls anything.
            </p>
            <p>
              Setup Wraith is Google TV's setup wizard, not a launcher. Disable it only if the Home
              button keeps opening a setup screen; it stays disabled until you re-enable it here.
            </p>
            <p>
              Under Advanced, you can try any installed app as Home. Android only accepts apps built to
              act as a home screen, and this screen tells you when Android refuses one.
            </p>
          {/if}
        </HelpSheet>
      </div>

      {#if launchers.length === 0}
        <p class="lede empty">No launchers detected on this TV.</p>
      {:else}
        <div class="launcher-list">
          {#each launchers as l (l.entry.package)}
            {@const isFireOsActive = isFireOs && fireOsReadable && fireOsStatus?.active_launcher === l.entry.package}
            {@const isFireOsRegistered = isFireOs && (fireOsStatus?.registered_launchers ?? []).includes(l.entry.package)}
            {@const isFireOsRestorePending = isFireOs && (fireOsStatus?.restore_pending_launchers ?? []).includes(l.entry.package)}
            {@const isActive = isFireOs
              ? fireOsReadable && (isFireOsActive || (l.stock && !fireOsStatus?.active_launcher))
              : isNotFireOs && l.entry.package === currentPkg}
            {@const busy = busyPkg === l.entry.package}
            {@const sites = sourceSites(l.entry)}
            {@const stockBlocked = isNotFireOs && l.stock && l.enabled && !isActive && stockDisableBlocked}
            <div class="launcher-row" class:active={isActive}>
              <div class="l-icon"><span class="msr">{iconFor(l)}</span></div>
              <div class="l-body">
                <span class="l-name">{l.entry.name}</span>
                <span class="l-sub">
                  {isFireOs && l.stock
                    ? "Stock launcher · kept enabled"
                    : isFireOs && !l.entry.fire_os
                      ? "No Fire OS profile"
                      : isFireOs && fireOsReadable && isFireOsRegistered && !isFireOsActive
                        ? "Service registered · not active"
                        : isFireOs && fireOsReadable && isFireOsRestorePending
                          ? "Accessibility still on · finish undo"
                          : subtitle(l)}
                </span>
                {#if stockBlocked && !busy}
                  <span class="l-reason" id={`stock-blocked-${l.entry.package}`}>{STOCK_DISABLE_BLOCKED}</span>
                {/if}
                {#if isFireOs && l.entry.fire_os && !l.installed}
                  <button
                    class="src-link"
                    onclick={() => openSourceSite(l, l.entry.fire_os?.release_url ?? "")}
                    aria-label={`Get APK from developer release page for ${l.entry.name}`}
                  >
                    <span class="msr" aria-hidden="true">open_in_new</span>
                    <span class="src-text">Get APK · official releases</span>
                  </button>
                {:else if isNotFireOs}
                  {#each sites as site (site.url)}
                    <button
                      class="src-link"
                      onclick={() => openSourceSite(l, site.url)}
                      aria-label={`Source site for ${l.entry.name} (${site.host})`}
                    >
                      <span class="msr" aria-hidden="true">open_in_new</span>
                      <span class="src-text">Source site · {site.host}</span>
                    </button>
                  {/each}
                {/if}
              </div>

              {#if busy}
                <span class="l-progress"><span class="pdot blink"></span>{progress || "Working…"}</span>
              {:else if isFireOs}
                {#if l.stock}
                  <span class="l-active-tag">{isActive ? "Active" : "Kept"}</span>
                {:else if l.entry.fire_os}
                  {#if !fireOsReadable}
                    <div class="l-actions-group">
                      {#if isFireOsRegistered || l.installed}
                        <button class="l-btn" disabled={anyBusy} onclick={() => turnOffFireOs(l)}>
                          Turn off
                        </button>
                      {:else if isFireOsRestorePending}
                        <button class="l-btn" disabled={anyBusy} onclick={() => turnOffFireOs(l)}>
                          Finish undo
                        </button>
                      {/if}
                      {#if !l.installed}
                        <button class="l-btn install" disabled={anyBusy} onclick={() => installFireOsApk(l)}>
                          <span class="msr">download</span>Install APK
                        </button>
                      {/if}
                    </div>
                  {:else if isFireOsActive}
                    <button class="l-btn" disabled={anyBusy} onclick={() => turnOffFireOs(l)}>
                      Turn off
                    </button>
                  {:else if isFireOsRegistered}
                    <div class="l-actions-group">
                      <button class="l-btn" disabled={anyBusy} onclick={() => turnOffFireOs(l)}>
                        Turn off
                      </button>
                      {#if l.installed}
                        <button class="l-btn set" disabled={anyBusy} onclick={() => requestEnableFireOs(l)}>
                          Turn on
                          {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
                        </button>
                      {:else}
                        <button class="l-btn install" disabled={anyBusy} onclick={() => installFireOsApk(l)}>
                          <span class="msr">download</span>Install APK
                        </button>
                      {/if}
                    </div>
                  {:else if isFireOsRestorePending}
                    <div class="l-actions-group">
                      <button class="l-btn" disabled={anyBusy} onclick={() => turnOffFireOs(l)}>
                        Finish undo
                      </button>
                      {#if l.installed}
                        <button class="l-btn set" disabled={anyBusy} onclick={() => requestEnableFireOs(l)}>
                          Turn on
                          {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
                        </button>
                      {:else}
                        <button class="l-btn install" disabled={anyBusy} onclick={() => installFireOsApk(l)}>
                          <span class="msr">download</span>Install APK
                        </button>
                      {/if}
                    </div>
                  {:else if !l.installed}
                    <button class="l-btn install" disabled={anyBusy} onclick={() => installFireOsApk(l)}>
                      <span class="msr">download</span>Install APK
                    </button>
                  {:else}
                    <button class="l-btn set" disabled={anyBusy} onclick={() => requestEnableFireOs(l)}>
                      Turn on
                      {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
                    </button>
                  {/if}
                {/if}
              {:else if !isNotFireOs}
                <span class="l-active-tag">Paused</span>
              {:else if isActive}
                <span class="l-active-tag">Active</span>
              {:else if !l.installed && !l.stock}
                <button class="l-btn install" disabled={anyBusy} onclick={() => install(l)}>
                  <span class="msr">download</span>Install
                </button>
              {:else if l.setup_helper}
                <!-- A setup helper can claim Home, so its Disable goes through the guarded helper command. -->
                {#if l.enabled}
                  <button class="l-btn" disabled={anyBusy} onclick={() => (disableConfirm = l)}>
                    Disable
                  </button>
                {/if}
              {:else if l.stock && l.enabled}
                <button
                  class="l-btn"
                  disabled={anyBusy || stockBlocked}
                  aria-describedby={stockBlocked ? `stock-blocked-${l.entry.package}` : undefined}
                  onclick={() => (disableConfirm = l)}
                >
                  Disable
                </button>
              {:else}
                <button class="l-btn set" disabled={anyBusy} onclick={() => setDefault(l)}>
                  Set default
                  {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
                </button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      {#if isNotFireOs && wraith}
        <SetupWraithCard
          state={wraith.state}
          pkg={wraith.row.entry.package}
          disabled={anyBusy}
          progress={busyPkg === wraith.row.entry.package ? progress || "Working" : ""}
          onTurnOff={turnOffWraith}
          onReenable={reenableWraith}
        />
      {/if}

      {#if linkShown}
        <div class="callout accent" role="status">
          <span class="msr">info</span>
          <span class="callout-text">
            Couldn't copy the link for {linkShown.name}. Select it and open it in your phone's
            browser:
            <span class="mono link-text">{linkShown.url}</span>
          </span>
          <button class="callout-dismiss" aria-label="Dismiss" onclick={() => (linkShown = null)}>
            <span class="msr">close</span>
          </button>
        </div>
      {/if}

      {#if actionNote}
        <div class="action-note" role="status">
          <p class="action-text">{actionNote}</p>
          <LauncherDiagnostics lines={actionDiagnostics} />
        </div>
      {/if}

      {#if isNotFireOs}
        <div class="callout amber launcher-note">
          <span class="msr" aria-hidden="true">warning</span>
          <span class="callout-text">
            Disabling the current Home app without setting a replacement first leaves the TV with no
            home screen, so save a snapshot before you change this.
          </span>
        </div>
      {/if}

      {#if isFireOs && session.serial}
        <FireOsToolsSection serial={session.serial} onToast={showToast} />
      {/if}

      {#if isNotFireOs}
      <button
        class="adv-toggle"
        aria-expanded={advancedOpen}
        onclick={() => (advancedOpen = !advancedOpen)}
      >
        <span class="adv-title">Advanced: set another app as Home</span>
        <span class="msr">{advancedOpen ? "expand_less" : "expand_more"}</span>
      </button>

      {#if advancedOpen}
        <div class="adv">
          <p class="adv-note">
            Setting a Home app never disables anything. Disabling the stock launcher is a separate
            step below.
          </p>

          {#if pickerOpen}
            <HomeAppPicker
              packages={pickerPackages}
              loading={pickerLoading}
              error={pickerError}
              {homePackages}
              onPick={pick}
              onRetry={() => loadPicker(true)}
              onCancel={() => (pickerOpen = false)}
            />
          {:else}
            <div class="adv-choice">
              <span class="msr adv-choice-icon">{choice ? "android" : "apps"}</span>
              <span class="adv-choice-body">
                {#if choice}
                  <span class="adv-choice-name">{choice.name ?? choice.package}</span>
                  <span class="adv-choice-pkg mono">{choice.package}</span>
                {:else}
                  <span class="adv-choice-empty">No app chosen</span>
                {/if}
              </span>
              <button class="l-btn" disabled={anyBusy} onclick={openPicker}>
                {choice ? "Change" : "Choose an app"}
              </button>
            </div>

            <label class="adv-field">
              <span class="adv-label">Activity (optional)</span>
              <input
                class="adv-input mono"
                placeholder=".MainActivity"
                bind:value={activity}
                disabled={homeBusy !== null}
                autocapitalize="off"
                autocomplete="off"
                spellcheck="false"
                aria-label="Activity to register as Home (optional)"
              />
            </label>

            <button
              class="primary small adv-action"
              disabled={!choice || anyBusy}
              onclick={setHomeFromPicker}
            >
              {#if homeBusy === "set"}
                <span class="pdot blink"></span>{progress || "Setting"}…
              {:else}
                <span class="msr">home</span>Set as Home
                {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
              {/if}
            </button>

            <button
              class="ghost small adv-action danger-ghost"
              disabled={!gate.allowed || anyBusy}
              onclick={() => (stockConfirmOpen = true)}
            >
              {#if homeBusy === "stock"}
                <span class="pdot blink"></span>{progress || "Disabling"}…
              {:else}
                Disable stock launcher
                {#if !session.isPro}<span class="pro-badge">PRO</span>{/if}
              {/if}
            </button>
            {#if !gate.allowed}
              <p class="adv-reason">{gate.reason}</p>
            {/if}

            {#if homeResult}
              <p class="adv-result" class:ok={homeResult.ok} role="status">{homeResult.text}</p>
            {/if}
            <LauncherDiagnostics lines={homeDiagnostics} />
          {/if}
        </div>
      {/if}
      {/if}
    </div>
    <div class="spacer"></div>
  {/if}

  <ConfirmDialog
    open={fireOsConfirm !== null}
    icon="home"
    title={`Turn on ${fireOsConfirm?.entry.name ?? "launcher"}?`}
    message={`An accessibility service can see what's on the TV screen and respond to your remote's buttons. ${fireOsConfirm?.entry.name ?? "This launcher"} uses it so it may open whenever Amazon's home screen appears. Amazon's launcher stays enabled and untouched.`}
    warning="You can turn this off here at any time. Snapshots don't capture accessibility settings."
    supportWarning={destructiveWarning(session.support)}
    confirmLabel="Turn on"
    onConfirm={() => fireOsConfirm && confirmEnableFireOs(fireOsConfirm)}
    onCancel={() => (fireOsConfirm = null)}
  />

  <ConfirmDialog
    open={takeover !== null}
    icon="home"
    title="Disable the stock launcher?"
    message={`On this TV the only way to hand Home to ${takeover?.name ?? "this launcher"} is to disable the stock launcher. Your other launchers are left alone, and the stock launcher can be re-enabled here anytime. ${takeover ? launcherSettingsHint(takeover.pkg, takeover.name) : ""}`}
    warning={takeoverTurnsOffWraith
      ? "Also disables Google TV's setup helper (Setup Wraith), or it takes the Home button back. You may need to re-enable it briefly to sign in to Google again or pair a remote."
      : ""}
    supportWarning={destructiveWarning(session.support)}
    confirmLabel="Disable stock & switch"
    onConfirm={confirmTakeover}
    onCancel={() => (takeover = null)}
  />

  <ConfirmDialog
    open={postSwitchStockPrompt !== null}
    icon="home"
    title="Disable the stock launcher?"
    message={postSwitchStockPrompt
      ? `${postSwitchStockPrompt.launcherName} is now your Home app, but ${postSwitchStockPrompt.stock.entry.name} is still enabled and can take the Home button back after a reboot. Disabling it is recommended and reversible here anytime. ${launcherSettingsHint(postSwitchStockPrompt.launcherPkg, postSwitchStockPrompt.launcherName)}`
      : ""}
    warning={takeoverTurnsOffWraith
      ? "Also disables Google TV's setup helper (Setup Wraith), or it takes the Home button back. You may need to re-enable it briefly to sign in to Google again or pair a remote."
      : ""}
    supportWarning={destructiveWarning(session.support)}
    confirmLabel="Disable stock launcher"
    cancelLabel="Keep enabled"
    onConfirm={() => void confirmPostSwitchDisable()}
    onCancel={() => (postSwitchStockPrompt = null)}
  />

  {#if storeOpened}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="store-overlay" use:modal={{ onClose: dismissStoreModal }} onclick={dismissStoreModal}>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="store-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="Install launcher from Play Store"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
      >
        <span class="msr store-modal-icon" aria-hidden="true">shop</span>
        <h3>Install {storeOpened.name} on your TV</h3>
        <p class="store-message">Opened the Play Store on the TV. Confirm the install there with your TV remote.</p>
        <p class="store-status" role="status">
          {#if storeOpened.checking}
            <span class="pdot blink" aria-hidden="true"></span>
            Checking for {storeOpened.name} every few seconds…
          {:else}
            Stopped auto-checking for {storeOpened.name}. Tap Check now once the install finishes.
          {/if}
        </p>
        <div class="store-actions">
          <button
            type="button"
            class="primary small"
            disabled={storeCheckBusy || loading || anyBusy}
            onclick={checkStoreInstallNow}
          >
            {storeCheckBusy ? "Checking…" : "Check now"}
          </button>
          <button type="button" class="ghost small" onclick={dismissStoreModal}>Done</button>
        </div>
      </div>
    </div>
  {/if}

  <ConfirmDialog
    open={disableConfirm !== null}
    danger
    icon="block"
    title={disableConfirm?.setup_helper
      ? "Disable Setup Wraith?"
      : `Disable ${disableConfirm?.entry.name ?? "launcher"}?`}
    message={disableConfirm?.setup_helper
      ? "Only needed if Home keeps landing on a setup screen. Android TV needs it for first-time setup, so re-enable it here before a factory reset."
      : "The TV will fall back to another enabled launcher for its home screen. You can re-enable this one here or in Apps."}
    supportWarning={destructiveWarning(session.support)}
    confirmLabel="Disable"
    onConfirm={() => disableConfirm && doDisable(disableConfirm)}
    onCancel={() => (disableConfirm = null)}
  />

  <StockTakeoverDialog
    open={stockConfirmOpen}
    target={choice?.package ?? ""}
    turnsOffSetupHelper={takeoverTurnsOffWraith}
    supportWarning={destructiveWarning(session.support)}
    onSaveFirst={() => disableStock(true)}
    onConfirm={() => disableStock(false)}
    onCancel={() => (stockConfirmOpen = false)}
  />

  <PaywallSheet open={showPaywall} {navigate} onClose={() => (showPaywall = false)} />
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

  .launcher-content {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .active-card.unknown {
    background: var(--surface);
    border-color: var(--line);
  }
  .active-card.unknown .active-icon {
    background: var(--surface-2);
  }
  .active-card.unknown .active-icon .msr {
    color: var(--muted);
  }
  .active-hint {
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }

  .active-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 16px;
    border-radius: 18px;
    background: linear-gradient(155deg, color-mix(in srgb, var(--accent) 13%, #141519), #141519);
    border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .active-icon {
    width: 46px;
    height: 46px;
    border-radius: 13px;
    background: var(--accent);
    display: grid;
    place-items: center;
    flex: none;
  }
  .active-icon .msr {
    font-size: 26px;
    color: var(--accent-ink);
  }
  .active-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .active-eyebrow {
    font-size: 11px;
    color: var(--muted);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .active-name {
    font-size: 16px;
    font-weight: 700;
  }
  .default-badge {
    font-size: 10px;
    font-weight: 700;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
    padding: 4px 9px;
    border-radius: 7px;
    flex: none;
  }

  .section-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .section-label.nomargin {
    margin: 4px 0 0;
  }
  .store-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: max(16px, env(safe-area-inset-top)) max(16px, env(safe-area-inset-right))
      max(16px, env(safe-area-inset-bottom)) max(16px, env(safe-area-inset-left));
    box-sizing: border-box;
    z-index: 400;
  }
  .store-dialog {
    width: 100%;
    max-width: 360px;
    box-sizing: border-box;
    border-radius: 20px;
    background: var(--surface);
    border: 1px solid var(--line);
    padding: 22px 20px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .store-dialog:focus {
    outline: none;
  }
  .store-modal-icon {
    font-size: 28px;
    color: var(--teal);
  }
  .store-dialog h3 {
    margin: 0;
    font-size: 18px;
    font-weight: 700;
  }
  .store-message,
  .store-status {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-soft);
  }
  .store-status {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .store-actions {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
  }
  .store-actions .primary.small,
  .store-actions .ghost.small {
    width: 100%;
  }

  .launcher-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  /* The row's action wraps below the name when both don't fit (320px). */
  .launcher-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 13px;
    padding: 14px;
    border-radius: 15px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .launcher-row.active {
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
  }
  .l-icon {
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: var(--surface-2);
    display: grid;
    place-items: center;
    flex: none;
  }
  .l-icon .msr {
    font-size: 24px;
    color: var(--text-soft);
  }
  .l-body {
    flex: 1 1 120px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .l-name {
    font-size: 14px;
    font-weight: 600;
  }
  .launcher-row > :global(:last-child:not(.l-body)) {
    margin-left: auto;
  }
  .l-sub {
    font-size: 11px;
    color: var(--muted);
  }
  .l-actions-group {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .l-btn {
    height: 38px;
    padding: 0 14px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 11px;
    background: var(--surface-2);
    color: var(--text);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .l-btn:active {
    background: var(--surface);
  }
  .l-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .l-btn .msr {
    font-size: 16px;
  }
  .l-btn.install {
    color: var(--accent);
  }
  .pro-badge {
    font-size: 9px;
    font-weight: 700;
    background: var(--accent);
    color: var(--accent-ink);
    padding: 2px 5px;
    border-radius: 5px;
  }
  .l-active-tag {
    font-size: 11px;
    font-weight: 700;
    color: var(--accent);
    flex: none;
  }
  .l-progress {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--muted);
    flex: none;
    max-width: 130px;
    text-align: right;
  }

  .launcher-note {
    margin-top: 4px;
  }
  .callout-text {
    flex: 1;
    font-size: 12px;
    line-height: 1.45;
  }
  .callout-text .mono {
    font-family: var(--mono);
    font-size: 11px;
  }
  .callout.amber {
    background: color-mix(in srgb, var(--amber) 8%, transparent);
    border: 1px solid color-mix(in srgb, var(--amber) 22%, transparent);
  }
  .callout.amber .msr {
    color: var(--amber);
  }
  .iconbtn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .src-link {
    align-self: flex-start;
    max-width: 100%;
    margin-top: 4px;
    padding: 4px 0;
    min-height: 28px;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--sans);
    font-size: 11px;
    font-weight: 600;
    line-height: 1.35;
    text-align: left;
    display: inline-flex;
    align-items: flex-start;
    gap: 5px;
    cursor: pointer;
  }
  .src-link + .src-link {
    margin-top: 0;
  }
  .src-link .msr {
    flex: none;
    font-size: 14px;
    line-height: 1.1;
  }
  .src-text {
    min-width: 0;
    overflow-wrap: break-word;
  }
  .l-reason {
    font-size: 11px;
    line-height: 1.4;
    color: var(--amber);
  }
  .link-text {
    display: block;
    margin-top: 6px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .callout-dismiss {
    width: 32px;
    height: 32px;
    flex: none;
    border: 0;
    background: transparent;
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .callout-dismiss .msr {
    font-size: 18px;
    color: var(--muted);
  }
  .action-note {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: 14px;
    background: color-mix(in srgb, var(--danger) 8%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger) 24%, transparent);
  }
  .action-text {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-soft);
  }

  .adv-toggle {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 0 14px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    font-family: var(--sans);
    cursor: pointer;
    text-align: left;
  }
  .adv-title {
    flex: 1;
    font-size: 13px;
    font-weight: 600;
  }
  .adv-toggle .msr {
    font-size: 22px;
    color: var(--muted);
  }
  .adv {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px;
    border-radius: 16px;
    border: 1px solid var(--line);
    background: color-mix(in srgb, var(--surface) 60%, transparent);
  }
  .adv-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }
  .adv-choice {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px;
    border-radius: 13px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .adv-choice-icon {
    font-size: 22px;
    color: var(--text-soft);
    flex: none;
  }
  .adv-choice-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .adv-choice-name {
    font-size: 14px;
    font-weight: 600;
  }
  .adv-choice-pkg {
    font-family: var(--mono);
    font-size: 10px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .adv-choice-empty {
    font-size: 13px;
    color: var(--muted);
  }
  .adv-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .adv-label {
    font-family: var(--mono);
    font-size: 10px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
  }
  .adv-input {
    min-height: 44px;
    padding: 0 12px;
    border-radius: 11px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    font-family: var(--mono);
    font-size: 13px;
  }
  .adv-action {
    flex: none;
    width: 100%;
    gap: 8px;
  }
  .danger-ghost {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 35%, transparent);
  }
  .adv-reason {
    margin: -4px 0 0;
    font-size: 11px;
    line-height: 1.45;
    color: var(--muted);
  }
  .adv-result {
    margin: 0;
    padding: 10px 12px;
    border-radius: 12px;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-soft);
    background: color-mix(in srgb, var(--amber) 8%, transparent);
    border: 1px solid color-mix(in srgb, var(--amber) 24%, transparent);
  }
  .adv-result.ok {
    background: color-mix(in srgb, var(--teal) 8%, transparent);
    border-color: color-mix(in srgb, var(--teal) 25%, transparent);
  }
</style>
