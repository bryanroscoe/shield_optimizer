<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { normalizeHardwareId } from "../lib/identity";
  import { readLaunchMode, setFullLaunchMode, setRemoteLaunchMode } from "../lib/launchMode";
  import { phoneNetwork } from "../lib/phoneNetwork.svelte";
  import { remote2 } from "../lib/remote2.svelte";
  import { listSavedDevices } from "../lib/savedDevices";
  import {
    adbFeaturesAvailable,
    canFallbackAfterRemote2Error,
    linkedRemoteTv,
    routeFor,
    type Remote2RouteView,
    type RemoteTarget,
    type SessionRouteView,
  } from "../lib/remoteRoute";
  import { session } from "../lib/session.svelte";
  import { sameTv } from "../lib/tvTarget";
  import { router, type Screen } from "../lib/router.svelte";
  import BottomTabs from "../components/BottomTabs.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import FindRemoteButton from "../components/FindRemoteButton.svelte";
  import AppsSheet from "../components/AppsSheet.svelte";
  import ConnectionModeSheet from "../components/ConnectionModeSheet.svelte";
  import PinnedAppsDock from "../components/PinnedAppsDock.svelte";
  import TvSwitcherSheet from "../components/TvSwitcherSheet.svelte";
  import { startRemoteVolume } from "../lib/remote-volume";
  import { modal } from "../lib/modal";
  import { preferences } from "../lib/preferences.svelte";
  import type { LaunchableApp, SavedDevice } from "../lib/types";
  import type { Remote2Id, Remote2KeyAction, Remote2SavedTv } from "../lib/remote2Types";
  import {
    appLabel,
    commonAppName,
    migratePins,
    pinnedApps,
    togglePin,
  } from "../../../shared/remote-shortcuts";
  import { keepTvApps, pinMessage, savedTvApps, type TvAppList } from "../lib/tvApps";

  let { navigate }: { navigate: (screen: Screen) => void } = $props();

  const FORCE_SHELL_KEY = "atv.remote.forceShell";
  function loadForceShell(): boolean {
    try {
      return localStorage.getItem(FORCE_SHELL_KEY) === "1";
    } catch {
      return false;
    }
  }

  // Transport / latency come from the backend's real SendTextResult, never a
  // placeholder figure. null until the first press.
  let transport = $state<"channel" | "shell" | null>(null);
  let latency = $state<number | null>(null);
  let forceShell = $state(loadForceShell());
  let remoteMessage = $state("");

  let textToSend = $state("");
  let showKeyboardModal = $state(false);
  let sending = $state(false);
  // Send-text failures belong inside the modal — remoteMessage renders behind it.
  let modalError = $state("");
  let powerConfirm = $state(false);
  let switcherOpen = $state(false);
  let modeSheetOpen = $state(false);
  let adbSwitching = $state(false);

  const MODE_PROMPT_DISMISSED_KEY = "atv.remoteModePromptDismissed.v1";
  let promptDismissRevision = $state(0);

  const sessionView = $derived<SessionRouteView>({
    isConnected: session.isConnected,
    liveness: session.liveness,
    serial: session.serial,
    generation: session.generation,
    hardwareId: session.connectedDevice?.properties?.serial_number,
  });
  const remote2View = $derived<Remote2RouteView>({
    status: remote2.status,
    saved: remote2.saved,
  });
  const effectiveTarget = $derived<RemoteTarget>(
    remote2.target.kind !== "none"
      ? remote2.target
      : session.connectedDevice
        ? { kind: "adb" }
        : { kind: "none" },
  );
  const route = $derived(
    routeFor(
      effectiveTarget,
      sessionView,
      remote2View,
      preferences.remoteTransportPref,
      forceShell,
    ),
  );
  const hasAdbFeatures = $derived(
    adbFeaturesAvailable(effectiveTarget, sessionView, remote2.saved),
  );
  const savedAdbDevices = $derived.by(() => {
    void session.deviceEpoch;
    void session.connectedDevice;
    void modeSheetOpen;
    void switcherOpen;
    return listSavedDevices();
  });
  const linkedRemote = $derived.by(() => {
    if (effectiveTarget.kind === "remote2") {
      return remote2.saved.find((t) => t.id === effectiveTarget.id) ?? null;
    }
    return linkedRemoteTv(effectiveTarget, sessionView, remote2.saved);
  });
  const matchedSavedAdb = $derived.by(() => {
    const hw = normalizeHardwareId(linkedRemote?.adbLink?.hardwareId);
    if (!hw) return null;
    return savedAdbDevices.find((d) => normalizeHardwareId(d.hardwareId) === hw) ?? null;
  });
  const unlinkedSameHostRemote = $derived.by(() => {
    if (!session.isConnected || !session.host) return null;
    return (
      remote2.saved.find(
        (t) =>
          !normalizeHardwareId(t.adbLink?.hardwareId) &&
          t.lastHost === session.host,
      ) ?? null
    );
  });
  const promptDismissScope = $derived(
    normalizeHardwareId(session.connectedDevice?.properties?.serial_number) ?? "session",
  );
  function readDismissedPrompts(): Record<string, boolean> {
    try {
      const raw = localStorage.getItem(MODE_PROMPT_DISMISSED_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : null;
      return parsed && typeof parsed === "object" && !Array.isArray(parsed)
        ? (parsed as Record<string, boolean>)
        : {};
    } catch {
      return {};
    }
  }
  const modePromptDismissed = $derived.by(() => {
    void promptDismissRevision;
    return Boolean(readDismissedPrompts()[promptDismissScope]);
  });
  function dismissModePrompt() {
    try {
      const next = readDismissedPrompts();
      next[promptDismissScope] = true;
      localStorage.setItem(MODE_PROMPT_DISMISSED_KEY, JSON.stringify(next));
    } catch {
      // Non-fatal.
    }
    promptDismissRevision += 1;
  }

  const modePillText = $derived.by(() => {
    if (route.via === "remote2") return "Remote";
    if (route.via === "adb") {
      if (transport === "shell") return "ADB · compat";
      if (transport === "channel") {
        return latency === null ? "ADB · ready" : `ADB · ${latency} ms`;
      }
      return "ADB";
    }
    if (route.reason === "connecting") return "Connecting…";
    return "Offline";
  });
  const modePillLabel = $derived(
    `Connection mode: ${modePillText}. Tap to switch.`,
  );

  function useRemoteMode(pref: "remote2" | "auto") {
    if (!linkedRemote) return;
    preferences.setRemoteTransportPref(pref);
    setRemoteLaunchMode(
      linkedRemote.id,
      linkedRemote.name,
      !session.connectedDevice,
    );
    if (
      remote2.target.kind !== "remote2" ||
      remote2.target.id !== linkedRemote.id ||
      !remote2.live
    ) {
      void remote2.activate(linkedRemote.id);
    }
  }

  function useAdbMode() {
    if (!hasAdbFeatures) return;
    releaseHold();
    preferences.setRemoteTransportPref("adb");
    setFullLaunchMode();
    remote2.setTarget({ kind: "adb" });
  }

  async function connectSavedAdbDevice(device: SavedDevice) {
    if (adbSwitching || session.applyInProgress) return;
    adbSwitching = true;
    remoteMessage = "";
    try {
      const res = await session.connectSaved(device, undefined, {
        allowWake: true,
      });
      if (!res.ok) {
        const msg = res.message || `Couldn't connect to ${device.name}.`;
        remoteMessage = msg;
        throw new Error(msg);
      }
      preferences.setRemoteTransportPref("adb");
      setFullLaunchMode();
      remote2.setTarget({ kind: "adb" });
      modeSheetOpen = false;
    } finally {
      adbSwitching = false;
    }
  }

  async function verifyLinkForRemote(tv: Remote2SavedTv) {
    if (!session.isConnected || !session.serial) return;
    const res = await remote2.verifyAdbLink(tv.id, session.serial);
    if (res.linked) {
      remoteMessage = "";
    } else if (res.reason === "different-tv") {
      throw new Error("That ADB TV answered with a different remote identity.");
    } else if (res.reason === "no-remote-service") {
      throw new Error("No Remote v2 service answered from that TV.");
    } else {
      throw new Error("Could not verify link right now.");
    }
  }

  function openPairRemoteForCurrentTv() {
    if (session.isConnected && session.host) {
      remote2.setPendingPairTarget({
        host: session.host,
        port: 6467,
        name: session.deviceLabel,
      });
    }
    router.push("remotesetup");
  }

  function handleSwitchToAdbAction() {
    if (matchedSavedAdb) {
      void connectSavedAdbDevice(matchedSavedAdb).catch(() => {});
    } else if (savedAdbDevices.length > 0) {
      modeSheetOpen = true;
    } else {
      router.push("addtv");
    }
  }

  const targetLabel = $derived.by(() => {
    if (effectiveTarget.kind === "remote2") {
      const cached = readLaunchMode()?.remote;
      const saved = remote2.saved.find((t) => t.id === effectiveTarget.id);
      if (saved) return saved.name;
      if (cached?.id === effectiveTarget.id) return cached.name;
      return "Remote TV";
    }
    if (effectiveTarget.kind === "adb") {
      return (isRouteConnecting && session.switchingTo) || session.deviceLabel;
    }
    return "Choose TV";
  });

  const isRouteLive = $derived(route.via !== "none");
  const isRouteConnecting = $derived(route.via === "none" && route.reason === "connecting");
  const isRemote2Dialing = $derived(
    effectiveTarget.kind === "remote2" &&
      remote2.status.tvId === effectiveTarget.id &&
      (remote2.status.liveness === "connecting" || remote2.status.liveness === "reconnecting"),
  );
  // The connecting banner only replaces a disconnected banner that was already on screen.
  // Silent recovery from a live connection shows the header badge and leaves the layout alone.
  let lostBannerEpoch = $state<number | null>(null);
  // A linked ADB redial also makes the route "connecting"; it must not hide this banner's Retry.
  const remote2Lost = $derived(
    effectiveTarget.kind === "remote2" &&
      route.via === "none" &&
      !isRemote2Dialing &&
      (route.reason === "lost" || lostBannerEpoch === remote2.epoch),
  );
  $effect(() => {
    if (remote2Lost) lostBannerEpoch = remote2.epoch;
    else if (isRouteLive) lostBannerEpoch = null;
  });
  const remote2ConnectingBanner = $derived(
    isRemote2Dialing &&
      isRouteConnecting &&
      lostBannerEpoch === remote2.epoch,
  );
  const remote2Host = $derived(
    effectiveTarget.kind === "remote2"
      ? remote2.saved.find((t) => t.id === effectiveTarget.id)?.lastHost ?? null
      : null,
  );
  function isReachabilityError(lastError: string | null | undefined): boolean {
    if (!lastError) return true;
    return !/^REMOTE2_(?:IDENTITY_CHANGED|NOT_PAIRED|UNSUPPORTED_TV|BAD_CODE|CODE_REJECTED|PAIRING_CLOSED)\b/.test(
      lastError,
    );
  }
  function formatRemote2LostDetail(
    lastError: string | null | undefined,
    hasNetworkHint: boolean,
  ): string {
    if (!lastError) {
      return hasNetworkHint
        ? "Couldn't reach the TV."
        : "The TV stopped answering the remote.";
    }
    if (/^REMOTE2_(?:TIMEOUT|UNREACHABLE)\b/.test(lastError)) {
      return hasNetworkHint
        ? "Couldn't reach the TV."
        : "Couldn't reach the TV. Check that it's on and on the same Wi-Fi.";
    }
    return lastError.replace(/^REMOTE2_[A-Z_]+:\s*/, "");
  }
  const remote2NetworkHint = $derived(
    remote2Lost && isReachabilityError(remote2.status.lastError)
      ? phoneNetwork.hintForHost(remote2Host)
      : null,
  );
  const remote2LostDetail = $derived(
    formatRemote2LostDetail(remote2.status.lastError, remote2NetworkHint !== null),
  );

  function retryRemote2() {
    void phoneNetwork.refresh();
    void remote2.retry();
  }

  $effect(() => {
    if (remote2Lost) return untrack(() => phoneNetwork.watchDuringLoss());
  });

  // Presses are serialized through one promise chain so ordering is preserved.
  let queue: Promise<void> = Promise.resolve();
  let queuedWork = $state(0);
  let destroyed = false;
  function enqueue(work: () => Promise<void>) {
    queuedWork += 1;
    queue = queue
      .then(async () => {
        try {
          await work();
        } finally {
          queuedWork -= 1;
        }
      })
      .catch((e) => {
        remoteMessage = String(e);
      });
  }

  // Cold-start queue while dialing (max 3 presses, expire at 1s, never replayed late).
  const CONNECT_QUEUE_LIMIT = 3;
  const CONNECT_QUEUE_TTL_MS = 1_000;
  let connectQueue = $state<
    { key: string; action: Remote2KeyAction; queuedAt: number }[]
  >([]);
  let connectExpireTimer: ReturnType<typeof setTimeout> | null = null;

  function clearConnectQueue() {
    connectQueue = [];
    if (connectExpireTimer) {
      clearTimeout(connectExpireTimer);
      connectExpireTimer = null;
    }
  }

  function queueConnectingPress(key: string, action: Remote2KeyAction) {
    if (connectQueue.length >= CONNECT_QUEUE_LIMIT) return;
    connectQueue = [...connectQueue, { key, action, queuedAt: performance.now() }];
    if (!connectExpireTimer) {
      connectExpireTimer = setTimeout(() => {
        connectExpireTimer = null;
        if (route.via === "none" && route.reason === "connecting" && connectQueue.length > 0) {
          connectQueue = [];
          remoteMessage = "Not sent — still connecting.";
        }
      }, CONNECT_QUEUE_TTL_MS);
    }
  }

  $effect(() => {
    const activeRoute = route;
    if (activeRoute.via === "none") {
      if (activeRoute.reason !== "connecting" && connectQueue.length > 0) {
        clearConnectQueue();
      }
      return;
    }
    const items = untrack(() => connectQueue);
    if (items.length === 0) return;
    untrack(() => clearConnectQueue());
    const now = performance.now();
    let droppedExpired = false;
    for (const item of items) {
      if (now - item.queuedAt > CONNECT_QUEUE_TTL_MS) {
        droppedExpired = true;
        continue;
      }
      if (activeRoute.via === "remote2") {
        dispatchRemote2Key(activeRoute.tvId, activeRoute.generation, item.key, item.action);
      } else if (item.action !== "up") {
        dispatchAdbKey(activeRoute.serial, activeRoute.generation, item.key, activeRoute.forceShell);
      }
    }
    if (droppedExpired) {
      remoteMessage = "Not sent — still connecting.";
    }
  });

  function noteResult(t: "channel" | "shell" | "none", ms: number) {
    if (t === "channel" || t === "shell") {
      transport = t;
      latency = ms;
    }
  }

  // The ADB control channel starts lazily on the first press, so that press pays a
  // multi-second cold start. Warm it when the active route will use ADB.
  let warmedSerial = "";
  async function warmChannel(serial: string) {
    warmedSerial = serial;
    try {
      const r = await api.remoteWarm(serial);
      if (serial !== session.serial || latency !== null) return;
      transport = r.transport;
      if (r.transport !== "channel") remoteMessage = r.message;
    } catch (e) {
      warmedSerial = "";
      remoteMessage = String(e);
    }
  }

  $effect(() => {
    const serial = session.serial;
    const live = session.liveness === "live";
    if (route.via !== "adb" || forceShell || !live || !serial) {
      warmedSerial = "";
      return;
    }
    if (warmedSerial !== serial) void warmChannel(serial);
  });

  $effect(() => {
    const aliveRoute = route;
    if (aliveRoute.via === "none") return;
    const tvKey =
      aliveRoute.via === "remote2"
        ? `r2:${aliveRoute.tvId}:${aliveRoute.generation}`
        : `adb:${aliveRoute.serial}:${aliveRoute.generation}`;
    return startRemoteVolume(
      () => {
        const cur = route;
        const curKey =
          cur.via === "remote2"
            ? `r2:${cur.tvId}:${cur.generation}`
            : cur.via === "adb"
              ? `adb:${cur.serial}:${cur.generation}`
              : "";
        return !destroyed && curKey === tvKey;
      },
      (key, repeat) => sendKey(key, repeat),
    );
  });

  function isRemote2DisconnectedMsg(message: string): boolean {
    return /^REMOTE2_(?:LOST|NOT_READY)\b/.test(message);
  }

  // An ADB target whose verified link is this TV also sends over Remote v2.
  function isShowingRemoteTv(tvId: Remote2Id): boolean {
    if (effectiveTarget.kind === "remote2") return effectiveTarget.id === tvId;
    return linkedRemoteTv(effectiveTarget, sessionView, remote2.saved)?.id === tvId;
  }

  function dispatchRemote2Key(
    tvId: Remote2Id,
    gen: number,
    key: string,
    action: Remote2KeyAction,
    repeat = false,
    holdToken?: { sent: boolean },
  ): boolean {
    if (destroyed) return false;
    // Reserve 1 slot for a matching release (`up`) so an accepted `down` can
    // never be stranded without its release when the queue nears capacity.
    if (action !== "up") {
      const limit = action === "down" ? 7 : 8;
      if (queuedWork >= limit || (repeat && queuedWork > 0)) return false;
    }
    const origTarget: RemoteTarget = { kind: "remote2", id: tvId };
    const origR2Epoch = remote2.epoch;
    const origAdbSerial = session.isConnected ? session.serial : "";
    const origAdbGen = session.generation;
    enqueue(async () => {
      if (destroyed) return;
      if (action === "up") {
        if (holdToken && !holdToken.sent) return;
        if (
          remote2.status.liveness !== "live" ||
          remote2.status.tvId !== tvId ||
          remote2.status.generation !== gen
        ) {
          return;
        }
      } else if (
        route.via !== "remote2" ||
        route.tvId !== tvId ||
        route.generation !== gen
      ) {
        return;
      }
      if (holdToken && action === "down") holdToken.sent = true;
      const r = await api.remote2SendKey(tvId, gen, key, action);
      const sameOriginTarget = () =>
        !destroyed && isShowingRemoteTv(tvId) && remote2.epoch === origR2Epoch;
      if (!sameOriginTarget()) return;
      if (r.ok) {
        remoteMessage = "";
        return;
      }
      if (
        action !== "up" &&
        origAdbSerial !== "" &&
        session.isConnected &&
        session.serial === origAdbSerial &&
        session.generation === origAdbGen &&
        canFallbackAfterRemote2Error(
          r.delivered,
          origTarget,
          sessionView,
          remote2.saved,
          preferences.remoteTransportPref,
        )
      ) {
        const start = performance.now();
        const fallback = await api.sendKey(origAdbSerial, key, forceShell);
        if (
          !sameOriginTarget() ||
          session.generation !== origAdbGen ||
          session.serial !== origAdbSerial
        ) {
          return;
        }
        noteResult(fallback.transport, Math.round(performance.now() - start));
        remoteMessage = fallback.ok ? "" : fallback.message;
        if (fallback.transport !== "channel") stopRepeat();
        return;
      }
      remoteMessage = r.message;
      if (isRemote2DisconnectedMsg(r.message)) void remote2.refreshStatus();
    });
    return true;
  }

  function dispatchAdbKey(
    serial: string,
    gen: number,
    key: string,
    shell: boolean,
    repeat = false,
  ) {
    if (!session.isConnected || destroyed || queuedWork >= 8 || (repeat && queuedWork > 0)) return;
    const origR2Epoch = remote2.epoch;
    enqueue(async () => {
      if (
        destroyed ||
        gen !== session.generation ||
        !session.isConnected ||
        !hasAdbFeatures ||
        remote2.epoch !== origR2Epoch
      ) {
        return;
      }
      const start = performance.now();
      const r = await api.sendKey(serial, key, shell);
      if (destroyed || gen !== session.generation || !hasAdbFeatures || remote2.epoch !== origR2Epoch) {
        return;
      }
      noteResult(r.transport, Math.round(performance.now() - start));
      remoteMessage = r.ok ? "" : r.message;
      if (r.transport !== "channel") stopRepeat();
    });
  }

  function sendKey(key: string, repeat = false) {
    if (destroyed) return;
    if (route.via === "remote2") {
      dispatchRemote2Key(route.tvId, route.generation, key, "short", repeat);
    } else if (route.via === "adb") {
      dispatchAdbKey(route.serial, route.generation, key, route.forceShell, repeat);
    } else if (route.reason === "connecting" && !repeat) {
      queueConnectingPress(key, "short");
    }
  }

  // D-pad hold: real down/up on Remote v2, repeat loop on fast ADB scrcpy channel.
  let repeatTimer: ReturnType<typeof setTimeout> | null = null;
  let repeatInterval: ReturnType<typeof setInterval> | null = null;
  let heldR2Key = $state<{
    key: string;
    tvId: Remote2Id;
    gen: number;
    sent: boolean;
  } | null>(null);
  function stopRepeat() {
    if (repeatTimer) {
      clearTimeout(repeatTimer);
      repeatTimer = null;
    }
    if (repeatInterval) {
      clearInterval(repeatInterval);
      repeatInterval = null;
    }
  }
  function clearHeldKey(teardown: boolean) {
    stopRepeat();
    if (heldR2Key) {
      const held = heldR2Key;
      heldR2Key = null;
      if (teardown) {
        enqueue(async () => {
          if (!held.sent) return;
          if (
            remote2.activeId !== held.tvId ||
            remote2.status.liveness !== "live" ||
            remote2.status.tvId !== held.tvId ||
            remote2.status.generation !== held.gen
          ) {
            return;
          }
          await api.remote2SendKey(held.tvId, held.gen, held.key, "up").catch(() => {});
        });
      } else {
        dispatchRemote2Key(held.tvId, held.gen, held.key, "up", false, held);
      }
    }
  }
  function releaseHold() {
    clearHeldKey(false);
  }

  let lastPointerPress = -Infinity;
  function pressStart(key: string) {
    lastPointerPress = performance.now();
    if (route.via === "remote2") {
      releaseHold();
      const token = { key, tvId: route.tvId, gen: route.generation, sent: false };
      if (dispatchRemote2Key(route.tvId, route.generation, key, "down", false, token)) {
        heldR2Key = token;
      }
      return;
    }
    sendKey(key);
    if (route.via !== "adb" || transport !== "channel") return;
    stopRepeat();
    repeatTimer = setTimeout(() => {
      repeatInterval = setInterval(() => sendKey(key, true), 140);
    }, 400);
  }

  // Keyboard, TalkBack and Switch Access activate a button with a click and no
  // pointer press (detail 0). A touch already sent its key on pointerdown.
  function activateDir(e: MouseEvent, key: string) {
    if (e.detail !== 0 || performance.now() - lastPointerPress < 500) return;
    sendKey(key);
  }

  function focusOnOpen(node: HTMLElement) {
    let inner = 0;
    const outer = requestAnimationFrame(() => {
      inner = requestAnimationFrame(() => node.focus({ preventScroll: true }));
    });
    return {
      destroy() {
        cancelAnimationFrame(outer);
        cancelAnimationFrame(inner);
      },
    };
  }

  function closeKeyboard() {
    showKeyboardModal = false;
  }

  let viewportTop = $state(0);
  let viewportHeight = $state<number | null>(null);
  $effect(() => {
    if (!showKeyboardModal || typeof window === "undefined") {
      viewportTop = 0;
      viewportHeight = null;
      return;
    }
    const vv = window.visualViewport;
    if (!vv) return;
    const update = () => {
      viewportTop = vv.offsetTop;
      viewportHeight = vv.height;
    };
    update();
    vv.addEventListener("resize", update);
    vv.addEventListener("scroll", update);
    return () => {
      vv.removeEventListener("resize", update);
      vv.removeEventListener("scroll", update);
    };
  });

  let modalBody = $state<HTMLElement>();
  let modalContent = $state<HTMLElement>();
  let modalOverflowing = $state(false);
  $effect(() => {
    if (!modalBody || !modalContent) return;
    const scroller = modalBody;
    const update = () => (modalOverflowing = scroller.scrollHeight > scroller.clientHeight + 1);
    const observer = new ResizeObserver(update);
    observer.observe(scroller);
    observer.observe(modalContent);
    update();
    return () => observer.disconnect();
  });

  function toggleForceShell() {
    releaseHold();
    forceShell = !forceShell;
    try {
      localStorage.setItem(FORCE_SHELL_KEY, forceShell ? "1" : "0");
    } catch {
      // non-fatal
    }
    transport = null;
    latency = null;
  }

  type TvRef =
    | { via: "adb"; serial: string; epoch: number; r2Epoch: number }
    | { via: "remote2"; tvId: Remote2Id; gen: number; r2Epoch: number };
  let keyboardTarget: TvRef | null = null;
  function isSameTv(target: TvRef | null): target is TvRef {
    if (!target || destroyed) return false;
    if (target.via === "remote2") {
      return (
        isShowingRemoteTv(target.tvId) && remote2.epoch === target.r2Epoch
      );
    }
    return (
      remote2.epoch === target.r2Epoch &&
      sameTv({ serial: target.serial, epoch: target.epoch }) &&
      (effectiveTarget.kind === "adb" ||
        (effectiveTarget.kind === "remote2" &&
          linkedRemoteTv(effectiveTarget, sessionView, remote2.saved) !== null))
    );
  }

  async function handleSendText() {
    if (!textToSend || sending) return;
    const target = keyboardTarget;
    if (!isSameTv(target)) {
      modalError = "Not connected to the TV this was opened for. Nothing was sent.";
      return;
    }
    if (target.via === "adb" && !session.isConnected) {
      modalError =
        "The TV isn't responding. Nothing was sent; your text is kept, so send it again once it reconnects.";
      return;
    }
    if (target.via === "remote2" && !remote2.live) {
      modalError =
        "The TV isn't responding. Nothing was sent; your text is kept, so send it again once it reconnects.";
      return;
    }
    sending = true;
    modalError = "";
    try {
      if (target.via === "remote2") {
        const liveGen = remote2.status.generation;
        const r = await api.remote2SendText(target.tvId, liveGen, textToSend);
        if (!isSameTv(target)) return;
        if (r.ok) {
          textToSend = "";
          showKeyboardModal = false;
        } else {
          modalError = r.message;
        }
      } else {
        const start = performance.now();
        const r = await api.sendText(target.serial, textToSend, forceShell);
        if (!isSameTv(target)) return;
        noteResult(r.transport, Math.round(performance.now() - start));
        if (r.ok) {
          textToSend = "";
          showKeyboardModal = false;
        } else {
          modalError = r.message;
        }
      }
    } catch (e) {
      if (isSameTv(target)) modalError = String(e);
    } finally {
      sending = false;
    }
  }

  function openKeyboard() {
    if (route.via === "remote2") {
      if (!remote2.status.textField) {
        remoteMessage = "Select a text field on the TV first.";
        return;
      }
      keyboardTarget = {
        via: "remote2",
        tvId: route.tvId,
        gen: route.generation,
        r2Epoch: remote2.epoch,
      };
      modalError = "";
      showKeyboardModal = true;
      return;
    }
    if (route.via !== "adb") {
      remoteMessage =
        route.reason === "connecting" ? "Connecting to the TV…" : "Not connected to a TV.";
      return;
    }
    keyboardTarget = {
      via: "adb",
      serial: route.serial,
      epoch: session.deviceEpoch,
      r2Epoch: remote2.epoch,
    };
    modalError = "";
    showKeyboardModal = true;
  }

  let watchedSessionEpoch = session.deviceEpoch;
  let watchedR2Epoch = remote2.epoch;
  $effect(() => {
    const adbEpoch = session.deviceEpoch;
    const r2Epoch = remote2.epoch;
    if (adbEpoch === watchedSessionEpoch && r2Epoch === watchedR2Epoch) return;
    watchedSessionEpoch = adbEpoch;
    watchedR2Epoch = r2Epoch;
    if (showKeyboardModal) remoteMessage = "The TV connection changed, so Send text was closed.";
    showKeyboardModal = false;
    powerConfirm = false;
    keyboardTarget = null;
    textToSend = "";
    modalError = "";
    clearConnectQueue();
    releaseHold();
  });

  function onPowerPress() {
    if (route.via === "remote2" && remote2.status.power === "standby") {
      sendKey("power");
      return;
    }
    powerConfirm = true;
  }

  function confirmPower() {
    powerConfirm = false;
    sendKey("power");
  }

  async function wakeTv() {
    if (route.via === "remote2" || route.via === "adb") {
      sendKey("wakeup");
      return;
    }
    const targetMatchesRetainedAdb =
      effectiveTarget.kind === "adb" ||
      (effectiveTarget.kind === "remote2" &&
        linkedRemoteTv(effectiveTarget, sessionView, remote2.saved) !== null);
    if (!targetMatchesRetainedAdb || !session.connectedDevice || destroyed) {
      remoteMessage = "Not connected to a TV.";
      return;
    }
    const r2Epoch = remote2.epoch;
    const adbEpoch = session.deviceEpoch;
    const woke = await session.wakeCurrentSavedTv();
    if (destroyed || remote2.epoch !== r2Epoch || session.deviceEpoch !== adbEpoch) return;
    if (woke) {
      remoteMessage = "Sent Wake-on-LAN packet to the TV.";
      void session.reconnect({ allowWake: false });
      if (effectiveTarget.kind === "remote2") {
        void remote2.resume();
      }
    } else {
      remoteMessage = "The TV isn't responding, and no MAC address is saved to wake it.";
    }
  }

  function onConnection(target: { serial: string; generation: number }): boolean {
    return (
      !destroyed &&
      session.isConnected &&
      session.serial === target.serial &&
      session.generation === target.generation
    );
  }

  function openSettings() {
    if (route.via === "remote2") {
      sendKey("settings");
      return;
    }
    if (route.via !== "adb" || destroyed || queuedWork >= 8) return;
    const target = {
      serial: route.serial,
      generation: route.generation,
      r2Epoch: remote2.epoch,
    };
    enqueue(async () => {
      if (!onConnection(target) || !hasAdbFeatures || remote2.epoch !== target.r2Epoch) return;
      const r = await api.openSettings(target.serial);
      if (!onConnection(target) || !hasAdbFeatures || remote2.epoch !== target.r2Epoch) return;
      remoteMessage = r.ok ? "" : r.message;
    });
  }

  // Pins stay strictly keyed by verified identity: ADB hardware id or `r2:<fp>`.
  const pinScopeId = $derived.by(() => {
    if (effectiveTarget.kind === "remote2") {
      const savedTv = remote2.saved.find((t) => t.id === effectiveTarget.id);
      const linkedHw = normalizeHardwareId(savedTv?.adbLink?.hardwareId);
      return linkedHw ?? effectiveTarget.id;
    }
    if (effectiveTarget.kind === "adb") {
      return session.connectedDevice?.properties?.serial_number ?? null;
    }
    return null;
  });

  // The Open app sheet: the TV's launchable apps by name, and the pinned
  // shortcuts filed under the TV's hardware id (never its address).
  let appsOpen = $state(false);
  let apps = $state<LaunchableApp[] | null>(null);
  let savedApps = $state.raw<TvAppList | null>(null);
  let appsLoading = $state(false);
  let appsError = $state("");
  let appsMessage = $state("");
  let appsRequest = 0;
  let pins = $state<string[]>([]);

  function labelFor(pkg: string): string {
    const app = (apps ?? savedApps?.apps)?.find((a) => a.package === pkg);
    if (app) return appLabel(app);
    return commonAppName(pkg) ?? pkg;
  }

  function storage(): Storage | null {
    try {
      return localStorage;
    } catch {
      return null;
    }
  }

  async function loadApps() {
    if (!hasAdbFeatures || !session.isConnected) return;
    const target = { serial: session.serial, generation: session.generation };
    const hardwareId = session.connectedDevice?.properties?.serial_number;
    const request = ++appsRequest;
    appsLoading = true;
    appsError = "";
    try {
      const list = await api.listLaunchableApps(target.serial);
      if (request !== appsRequest || !onConnection(target)) return;
      apps = list;
      void keepTvApps(storage(), target.serial, hardwareId, list).then(() => {
        savedApps = savedTvApps(storage(), pinScopeId);
      });
    } catch (e) {
      if (request !== appsRequest || !onConnection(target)) return;
      appsError = String(e);
    } finally {
      if (request === appsRequest) appsLoading = false;
    }
  }

  function openApps() {
    appsOpen = true;
    appsMessage = "";
    if (hasAdbFeatures && !apps && !appsLoading) void loadApps();
  }

  function launch(pkg: string) {
    if (destroyed || queuedWork >= 8) return;
    if (route.via === "remote2") {
      const tvId = route.tvId;
      const gen = route.generation;
      const origR2Epoch = remote2.epoch;
      const label = labelFor(pkg);
      appsMessage = "";
      enqueue(async () => {
        if (destroyed || route.via !== "remote2" || route.tvId !== tvId || route.generation !== gen) {
          return;
        }
        const r = await api.remote2LaunchApp(tvId, gen, pkg);
        if (
          destroyed ||
          !isShowingRemoteTv(tvId) ||
          remote2.epoch !== origR2Epoch
        ) {
          return;
        }
        const msg = r.ok ? `Asked the TV to open ${label}.` : r.message;
        appsMessage = msg;
        remoteMessage = r.ok ? "" : msg;
        if (!r.ok && isRemote2DisconnectedMsg(r.message)) void remote2.refreshStatus();
      });
      return;
    }
    if (route.via !== "adb") {
      appsMessage = remoteMessage =
        route.reason === "connecting" ? "Connecting to the TV…" : "Not connected to a TV.";
      return;
    }
    const target = {
      serial: route.serial,
      generation: route.generation,
      r2Epoch: remote2.epoch,
    };
    const label = labelFor(pkg);
    appsMessage = "";
    enqueue(async () => {
      if (!onConnection(target) || !hasAdbFeatures || remote2.epoch !== target.r2Epoch) return;
      let message: string;
      let ok = false;
      try {
        const r = await api.launchApp(target.serial, pkg);
        ok = r.ok;
        const said = r.message.split("\n").find((line) => /Error|Exception/.test(line)) ?? r.message;
        message = r.ok ? `Opened ${label}.` : `Couldn't open ${label}. ${said}`.trim();
      } catch (e) {
        message = `Couldn't open ${label}. ${String(e)}`;
      }
      if (!onConnection(target) || !hasAdbFeatures || remote2.epoch !== target.r2Epoch) return;
      appsMessage = message;
      remoteMessage = ok ? "" : message;
    });
  }

  function pin(pkg: string) {
    const store = storage();
    if (!store) return;
    const result = togglePin(store, pinScopeId, pins, pkg);
    pins = result.pins;
    appsMessage = pinMessage(result, pkg, labelFor(pkg));
  }

  $effect(() => {
    const id = pinScopeId;
    const remoteId = linkedRemote?.id;
    const linkedHw = normalizeHardwareId(linkedRemote?.adbLink?.hardwareId);
    void session.serial;
    void remote2.epoch;
    untrack(() => {
      const store = storage();
      if (store && remoteId && linkedHw) {
        migratePins(store, remoteId, linkedHw);
      }
      pins = store ? pinnedApps(store, id) : [];
      savedApps = savedTvApps(store, id);
      appsRequest++;
      apps = null;
      appsLoading = false;
      appsError = "";
      appsMessage = "";
      appsOpen = false;
    });
  });

  $effect(() => {
    if (hasAdbFeatures && session.isConnected && pins.length > 0 && apps === null && !appsLoading && !appsError) {
      untrack(() => void loadApps());
    }
  });

  // Screen view (experimental, ADB only)
  const FRAME_GAP_MS = 300;
  const MAX_FRAME_FAILURES = 3;
  let frameSrc = $state<string | null>(null);
  let framePaused = $state(false);
  let frameStopped = $state(false);
  let frameError = $state("");
  let pageHidden = $state(typeof document !== "undefined" && document.hidden);
  let frameInFlight: Promise<unknown> = Promise.resolve();

  const frameLive = $derived(
    hasAdbFeatures &&
      preferences.remoteScreenView &&
      !framePaused &&
      !frameStopped &&
      !pageHidden &&
      session.isConnected &&
      session.liveness === "live",
  );

  $effect(() => {
    if (!frameLive) return;
    const serial = session.serial;
    const generation = session.generation;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let failures = 0;
    const current = () =>
      !cancelled &&
      !destroyed &&
      session.generation === generation &&
      session.serial === serial;
    async function tick() {
      await frameInFlight;
      if (!current()) return;
      const request = api.captureScreenFrame(serial);
      frameInFlight = request.catch(() => undefined);
      try {
        const frame = await request;
        if (!current()) return;
        frameSrc = `data:image/png;base64,${frame.base64}`;
        frameError = "";
        failures = 0;
      } catch (e) {
        if (!current()) return;
        failures += 1;
        if (failures >= MAX_FRAME_FAILURES) {
          frameError = String(e);
          frameStopped = true;
          return;
        }
      }
      timer = setTimeout(tick, FRAME_GAP_MS);
    }
    void tick();
    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
    };
  });

  let frameTv = session.deviceEpoch;
  $effect(() => {
    const key = session.deviceEpoch;
    if (key === frameTv) return;
    frameTv = key;
    frameSrc = null;
    frameError = "";
    frameStopped = false;
  });

  function retryFrames() {
    frameError = "";
    framePaused = false;
    frameStopped = false;
  }

  const frameStatus = $derived(
    framePaused
      ? "Paused"
      : frameStopped
        ? "Stopped"
        : !session.isConnected || session.liveness !== "live"
          ? "Waiting for the TV"
          : pageHidden
            ? "Paused while the app is in the background"
            : frameSrc
              ? "Live"
              : "Loading the TV screen…",
  );

  onDestroy(() => {
    clearHeldKey(true);
    destroyed = true;
    clearConnectQueue();
  });
</script>

<svelte:document onvisibilitychange={() => (pageHidden = document.hidden)} />

<div class="screen" class:remote-only={!session.connectedDevice}>
  <div class="topline">
    <h3 class="header-title">Remote</h3>
    <div class="header-actions">
      {#if queuedWork > 0}
        <span class="queued-badge" aria-live="polite">
          <span class="pdot blink"></span>queued: {queuedWork}
        </span>
      {/if}
      {#if hasAdbFeatures}
        <FindRemoteButton />
      {/if}
    </div>
  </div>

  <div class="remote-context-bar">
    <button
      type="button"
      class="tv-switcher-pill"
      data-testid="remote-switcher-pill"
      disabled={session.applyInProgress}
      aria-haspopup="dialog"
      aria-expanded={switcherOpen}
      aria-label={`Switch TV (${targetLabel})`}
      onclick={() => (switcherOpen = true)}
    >
      <span
        class="s-dot"
        class:live={isRouteLive}
        class:connecting={isRouteConnecting}
        class:lost={route.via === "none" && route.reason === "lost"}
        aria-hidden="true"
      ></span>
      <span class="s-name">{targetLabel}</span>
      <span class="msr s-chev" aria-hidden="true">expand_more</span>
    </button>

    <button
      type="button"
      class="mode-pill"
      class:remote-live={route.via === "remote2"}
      class:adb-live={route.via === "adb"}
      class:compat={route.via === "adb" && transport === "shell"}
      class:connecting={isRouteConnecting}
      class:lost={route.via === "none" && route.reason === "lost"}
      data-testid="connection-mode-pill"
      disabled={session.applyInProgress}
      aria-haspopup="dialog"
      aria-expanded={modeSheetOpen}
      aria-label={modePillLabel}
      onclick={() => (modeSheetOpen = true)}
    >
      <span class="mode-prefix">Mode:</span>
      <span class="l-dot" aria-hidden="true"></span>
      <span class="mode-text">{modePillText}</span>
      <span class="msr mode-swap" aria-hidden="true">sync_alt</span>
    </button>
  </div>

  {#if remote2ConnectingBanner}
    <div class="r2-lost-banner connecting" data-testid="remote2-connecting-banner" role="status">
      <div class="r2-lost-copy">
        <span class="r2-connecting-title">
          <span class="msr r2-connecting-icon" aria-hidden="true">wifi_find</span>
          Connecting to {targetLabel}…
        </span>
        <span class="r2-lost-detail">Looking for the TV on your network.</span>
      </div>
      <div class="r2-lost-actions">
        <button class="ghost small" disabled>Retrying…</button>
        <button class="ghost small" onclick={() => (switcherOpen = true)}>Switch TV</button>
      </div>
    </div>
  {:else if remote2Lost}
    <div class="r2-lost-banner" data-testid="remote2-lost-banner" role="alert">
      <div class="r2-lost-copy">
        <span class="r2-lost-title">Remote disconnected</span>
        <span class="r2-lost-detail">{remote2LostDetail}</span>
        {#if remote2NetworkHint}
          <span
            class="r2-network-hint"
            data-network-hint={remote2NetworkHint.kind}
            data-cellular-notice={remote2NetworkHint.kind === "cellular_only" ? "" : undefined}
          >{remote2NetworkHint.message}</span>
        {/if}
      </div>
      <div class="r2-lost-actions">
        <button class="ghost small" onclick={retryRemote2}>Retry</button>
        {#if hasAdbFeatures}
          <button class="ghost small" onclick={useAdbMode}>Use ADB</button>
        {/if}
        <button class="ghost small" onclick={() => (switcherOpen = true)}>Switch TV</button>
      </div>
    </div>
  {/if}

  {#if route.via === "adb" && !modePromptDismissed}
    <div class="mode-prompt" data-testid="mode-switch-prompt" role="status">
      <span class="mode-prompt-text">
        {linkedRemote
          ? "Remote mode is paired for this TV."
          : "Remote mode works without ADB."}
      </span>
      <div class="mode-prompt-actions">
        <button
          type="button"
          class="mode-prompt-btn"
          onclick={() => {
            if (linkedRemote) {
              useRemoteMode("auto");
            } else {
              openPairRemoteForCurrentTv();
            }
          }}
        >
          {linkedRemote ? "Switch to Remote" : "Set up Remote"}
        </button>
        <button
          type="button"
          class="mode-prompt-dismiss"
          aria-label="Dismiss mode prompt"
          onclick={dismissModePrompt}
        >
          <span class="msr" aria-hidden="true">close</span>
        </button>
      </div>
    </div>
  {/if}

  {#if preferences.remoteScreenView && hasAdbFeatures}
    <section class="screen-view" aria-label="TV screen" data-testid="screen-view">
      <div class="screen-frame">
        {#if frameSrc}
          <img src={frameSrc} alt="The TV screen, refreshed about once a second" />
        {:else}
          <span class="msr screen-placeholder" aria-hidden="true">tv</span>
        {/if}
      </div>
      {#if frameStopped}
        <div class="screen-error" role="alert">
          <p class="mono">Screen view stopped: {frameError}</p>
          <button class="screen-btn" onclick={retryFrames}>
            <span class="msr" aria-hidden="true">refresh</span>Retry
          </button>
        </div>
      {:else}
        <div class="screen-bar">
          <span class="screen-status" class:live={frameStatus === "Live"}>
            <span class="screen-dot" aria-hidden="true"></span>{frameStatus}
          </span>
          <button class="screen-btn" onclick={() => (framePaused = !framePaused)}>
            <span class="msr" aria-hidden="true">{framePaused ? "play_arrow" : "pause"}</span>{framePaused ? "Resume" : "Pause"}
          </button>
        </div>
      {/if}
    </section>
  {/if}

  <div class="remote-layout">
    <div class="nav-row">
      <button class="remote-btn" onclick={() => sendKey("back")}>
        <span class="msr">arrow_back</span>Back
      </button>
      <button class="remote-btn" onclick={() => sendKey("home")}>
        <span class="msr">home</span>Home
      </button>
      <button class="remote-btn" onclick={() => sendKey("recents")} aria-label="Recents">
        <span class="msr" aria-hidden="true">apps</span>Recents
      </button>
    </div>

    <div class="dpad-container">
      <div class="dpad-ring">
        <button class="dpad-dir up" onpointerdown={() => pressStart("up")} onpointerup={releaseHold} onpointerleave={releaseHold} onpointercancel={releaseHold} onclick={(e) => activateDir(e, "up")} aria-label="Up">
          <span class="msr">keyboard_arrow_up</span>
        </button>
        <button class="dpad-dir down" onpointerdown={() => pressStart("down")} onpointerup={releaseHold} onpointerleave={releaseHold} onpointercancel={releaseHold} onclick={(e) => activateDir(e, "down")} aria-label="Down">
          <span class="msr">keyboard_arrow_down</span>
        </button>
        <button class="dpad-dir left" onpointerdown={() => pressStart("left")} onpointerup={releaseHold} onpointerleave={releaseHold} onpointercancel={releaseHold} onclick={(e) => activateDir(e, "left")} aria-label="Left">
          <span class="msr">keyboard_arrow_left</span>
        </button>
        <button class="dpad-dir right" onpointerdown={() => pressStart("right")} onpointerup={releaseHold} onpointerleave={releaseHold} onpointercancel={releaseHold} onclick={(e) => activateDir(e, "right")} aria-label="Right">
          <span class="msr">keyboard_arrow_right</span>
        </button>
        <button class="dpad-center" onclick={() => sendKey("select")}>OK</button>
      </div>
    </div>
    <HelpSheet title="Remote controls">
      <span class="helper-text">Tap direction to move · hold to repeat · center to select. Recents switches between recent TV apps, Settings opens Android TV Settings, and Wake turns on a sleeping screen without toggling an awake TV off like Power. The phone's volume buttons control this TV while Remote is open.</span>
    </HelpSheet>

    <div class="media-row">
      <button class="media-btn" onclick={() => sendKey("rewind")} aria-label="Rewind">
        <span class="msr">fast_rewind</span>
      </button>
      <button class="media-btn play-btn" onclick={() => sendKey("play_pause")} aria-label="Play/Pause">
        <span class="msr fill">play_arrow</span>
      </button>
      <button class="media-btn" onclick={() => sendKey("fast_forward")} aria-label="Fast forward">
        <span class="msr">fast_forward</span>
      </button>
    </div>

    <div class="secondary-controls">
      <button class="control-btn" onclick={() => sendKey("volume_up")} aria-label="Volume up">
        <span class="msr">volume_up</span>
      </button>
      <button class="control-btn" onclick={() => sendKey("volume_down")} aria-label="Volume down">
        <span class="msr">volume_down</span>
      </button>
      <button class="control-btn" onclick={() => sendKey("mute")} aria-label="Mute">
        <span class="msr">volume_off</span>
      </button>
    </div>

    <div class="secondary-controls keyboard-controls">
      <button class="control-btn util-btn" onclick={openKeyboard} aria-label="Keyboard input">
        <span class="msr" aria-hidden="true">keyboard</span>
        <span class="util-label" aria-hidden="true">Type</span>
      </button>
      <button class="control-btn util-btn" onclick={() => sendKey("tab")} aria-label="Tab key">
        <span class="util-glyph" aria-hidden="true">⇥</span>
        <span class="util-label" aria-hidden="true">Tab</span>
      </button>
      <button class="control-btn util-btn" onclick={openSettings} aria-label="Settings">
        <span class="msr" aria-hidden="true">settings</span>
        <span class="util-label" aria-hidden="true">Settings</span>
      </button>
      <button class="control-btn util-btn" onclick={wakeTv} aria-label="Wake the TV">
        <span class="msr" aria-hidden="true">bolt</span>
        <span class="util-label" aria-hidden="true">Wake</span>
      </button>
      <button class="control-btn util-btn danger" onclick={onPowerPress} aria-label="Power">
        <span class="msr" aria-hidden="true">power_settings_new</span>
        <span class="util-label" aria-hidden="true">Power</span>
      </button>
    </div>

    <PinnedAppsDock
      {pins}
      scopeId={pinScopeId}
      adbSerial={hasAdbFeatures && session.isConnected ? session.serial : null}
      adbGeneration={session.generation}
      {labelFor}
      {appsOpen}
      onLaunch={launch}
      onOpenApps={openApps}
    />

    {#if hasAdbFeatures}
      <label class="compat-toggle">
        <input type="checkbox" checked={forceShell} onchange={toggleForceShell} />
        Compatibility mode (slower, universal)
      </label>
    {/if}

    {#if remoteMessage}
      <p class="remote-message mono">{remoteMessage}</p>
    {/if}
  </div>

  {#if appsOpen}
    <AppsSheet
      {apps}
      {savedApps}
      loading={appsLoading}
      error={appsError}
      {pins}
      message={appsMessage}
      remoteOnly={!hasAdbFeatures}
      scopeId={pinScopeId}
      onOpen={launch}
      onPin={pin}
      onRefresh={loadApps}
      onClose={() => (appsOpen = false)}
      onSwitchToAdb={handleSwitchToAdbAction}
    />
  {/if}

  <ConnectionModeSheet
    open={modeSheetOpen}
    {targetLabel}
    {effectiveTarget}
    {route}
    {hasAdbFeatures}
    {linkedRemote}
    {matchedSavedAdb}
    {savedAdbDevices}
    unlinkedSameHostRemote={linkedRemote ? null : unlinkedSameHostRemote}
    onClose={() => (modeSheetOpen = false)}
    onUseRemoteMode={useRemoteMode}
    onUseAdbMode={useAdbMode}
    onConnectSavedAdb={connectSavedAdbDevice}
    onPairRemote={openPairRemoteForCurrentTv}
    onAddAdb={() => router.push("addtv")}
    onVerifyLink={verifyLinkForRemote}
  />

  <TvSwitcherSheet
    open={switcherOpen}
    currentTarget={effectiveTarget}
    onClose={() => (switcherOpen = false)}
    onAddRemote={() => router.push("remotesetup")}
    onAddAdb={() => router.push("addtv")}
    onDisconnectRemote={async () => {
      await remote2.deactivate(true);
      setFullLaunchMode();
      router.reset("onboarding");
    }}
    onConnectError={(msg) => (remoteMessage = msg)}
  />

  {#if showKeyboardModal}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="modal-overlay"
      style:top={viewportHeight !== null ? `${viewportTop}px` : undefined}
      style:height={viewportHeight !== null ? `${viewportHeight}px` : undefined}
      style:bottom={viewportHeight !== null ? "auto" : undefined}
      use:modal={{ onClose: closeKeyboard }}
      onclick={closeKeyboard}
    >
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="modal-card"
        role="dialog"
        aria-modal="true"
        aria-labelledby="send-text-title"
        aria-describedby="send-text-lede"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
      >
        <div class="modal-body" bind:this={modalBody}>
          <div bind:this={modalContent}>
            <div class="modal-head">
              <h3 id="send-text-title">Send text to TV</h3>
              <button class="modal-close" type="button" aria-label="Close Send text" onclick={closeKeyboard}>
                <span class="msr" aria-hidden="true">close</span>
              </button>
            </div>
            <p class="modal-lede" id="send-text-lede">Type text to send to the focused field on the TV.</p>
            <input
              type="text"
              bind:value={textToSend}
              placeholder="Enter text…"
              class="modal-input"
              aria-label="Text to send"
              use:focusOnOpen
              onkeydown={(e) => e.key === "Enter" && handleSendText()}
            />
            {#if modalError}
              <p class="modal-error" role="alert">{modalError}</p>
            {/if}
          </div>
        </div>
        <div class="modal-actions" class:divided={modalOverflowing}>
          <button class="primary small" disabled={!textToSend || sending} onclick={handleSendText}>
            {sending ? "Sending…" : "Send text"}
          </button>
          <button class="ghost small" onclick={closeKeyboard}>Cancel</button>
        </div>
      </div>
    </div>
  {/if}

  <ConfirmDialog
    open={powerConfirm}
    danger
    icon="power_settings_new"
    title="Send the power button?"
    message="Power toggles the TV: it wakes a sleeping TV and puts an awake one to sleep. Use Wake if you only want to turn the screen on."
    confirmLabel="Send power"
    onConfirm={confirmPower}
    onCancel={() => (powerConfirm = false)}
  />

  <div class="spacer"></div>
  {#if session.connectedDevice}
    <BottomTabs active="remote" {navigate} />
  {:else}
    <div class="remote-only-footer" data-testid="remote-adb-switch">
      <button
        type="button"
        class="ghost small adb-tools-chip"
        disabled={adbSwitching}
        onclick={handleSwitchToAdbAction}
      >
        <span class="msr" aria-hidden="true">cast</span>
        {#if adbSwitching}
          Switching to ADB…
        {:else if matchedSavedAdb || savedAdbDevices.length > 0}
          Switch to ADB mode
        {:else}
          Connect with ADB for full tools
        {/if}
      </button>
    </div>
  {/if}
</div>

<style>
  .screen.remote-only {
    padding-bottom: calc(env(safe-area-inset-bottom) + 20px);
  }
  .screen:not(.remote-only) {
    padding-bottom: calc(env(safe-area-inset-bottom) + 92px);
  }
  .topline {
    margin-bottom: 10px;
    align-items: center;
  }
  .header-title {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .remote-context-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    margin-bottom: 10px;
  }
  .tv-switcher-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    min-width: 0;
    flex: 0 1 auto;
    min-height: 44px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    box-sizing: border-box;
  }
  .tv-switcher-pill:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .s-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
    flex: none;
  }
  .s-dot.live {
    background: var(--teal);
  }
  .s-dot.connecting {
    background: var(--amber);
    animation: r2-pulse 1.1s ease-in-out infinite;
  }
  .s-dot.lost {
    background: var(--danger);
  }
  .s-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .s-chev {
    font-size: 16px;
    color: var(--muted);
    flex: none;
  }
  .mode-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 44px;
    max-width: 100%;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    box-sizing: border-box;
    flex: 0 0 auto;
  }
  .mode-pill:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .mode-pill.remote-live,
  .mode-pill.adb-live {
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 10%, transparent);
    border-color: color-mix(in srgb, var(--teal) 28%, transparent);
  }
  .mode-pill.compat {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 6%, transparent);
    border-color: var(--line);
  }
  .mode-pill.connecting {
    color: var(--amber);
    background: color-mix(in srgb, var(--amber) 10%, transparent);
    border-color: color-mix(in srgb, var(--amber) 30%, transparent);
  }
  .mode-pill.connecting .l-dot {
    animation: r2-pulse 1.1s ease-in-out infinite;
  }
  .mode-pill.lost {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    border-color: color-mix(in srgb, var(--danger) 30%, transparent);
  }
  .mode-prefix {
    color: var(--muted);
    font-weight: 500;
  }
  .mode-text {
    white-space: nowrap;
  }
  .mode-swap {
    font-size: 15px;
    opacity: 0.85;
  }
  .mode-prompt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px 10px;
    padding: 8px 10px;
    border-radius: 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    margin-bottom: 10px;
  }
  .mode-prompt-text {
    flex: 1 1 160px;
    min-width: 0;
    font-size: 12px;
    line-height: 1.3;
    color: var(--text-soft);
  }
  .mode-prompt-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .mode-prompt-btn {
    min-height: 36px;
    padding: 0 11px;
    border-radius: 10px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    background: var(--surface);
    color: var(--accent);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .mode-prompt-dismiss {
    width: 36px;
    height: 36px;
    border-radius: 999px;
    border: 0;
    background: transparent;
    color: var(--muted);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .mode-prompt-dismiss .msr {
    font-size: 18px;
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .r2-lost-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 14px;
    border: 1px solid var(--danger);
    background: rgba(251, 107, 95, 0.08);
    margin-bottom: 10px;
  }
  .r2-lost-banner.connecting {
    border-color: color-mix(in srgb, var(--amber) 45%, transparent);
    background: color-mix(in srgb, var(--amber) 8%, transparent);
  }
  .r2-lost-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1 1 180px;
  }
  .r2-lost-title {
    font-size: 13px;
    font-weight: 700;
    color: var(--danger);
  }
  .r2-connecting-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 700;
    color: var(--amber);
  }
  .r2-connecting-icon {
    font-size: 17px;
    animation: r2-pulse 1.1s ease-in-out infinite;
  }
  .r2-lost-detail {
    font-size: 12px;
    color: var(--text-soft);
  }
  .r2-network-hint {
    font-size: 12px;
    color: var(--amber);
    margin-top: 2px;
  }
  .r2-lost-actions {
    display: flex;
    gap: 8px;
    flex: none;
  }
  .r2-lost-actions button {
    white-space: nowrap;
  }
  .remote-only-footer {
    display: flex;
    justify-content: center;
    width: 100%;
    padding: 4px 0 0;
  }
  .adb-tools-chip {
    width: 100%;
    min-height: 44px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .adb-tools-chip .msr {
    font-size: 18px;
  }

  .queued-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 6%, transparent);
    border: 1px solid var(--line);
    padding: 5px 10px;
    border-radius: 999px;
  }
  .l-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
    box-shadow: 0 0 8px currentColor;
  }
  @keyframes r2-pulse {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .s-dot.connecting,
    .r2-connecting-icon,
    .mode-pill.connecting .l-dot {
      animation: none;
    }
  }

  /* Closer to the header than the remote is: the picture belongs to this TV. */
  .screen-view {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    margin-top: -14px;
  }
  .screen-frame {
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: #000;
  }
  .screen-frame img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .screen-placeholder {
    font-size: 36px;
    color: var(--dim);
  }
  .screen-bar,
  .screen-error {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 12px;
  }
  .screen-status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .screen-dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--dim);
  }
  .screen-status.live .screen-dot {
    background: var(--teal);
  }
  .screen-error p {
    flex: 1 1 12rem;
    margin: 0;
    font-size: 12px;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  .screen-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 44px;
    margin-left: auto;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .screen-btn:active {
    background: var(--surface-2);
  }
  .screen-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .screen-btn .msr {
    font-size: 18px;
  }

  .remote-layout {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .nav-row {
    display: flex;
    gap: 10px;
    width: 100%;
  }
  .remote-btn {
    flex: 1;
    height: 44px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    cursor: pointer;
  }
  .remote-btn:active {
    background: var(--surface-2);
  }
  .remote-btn .msr {
    font-size: 20px;
  }

  .dpad-container {
    margin-top: 2px;
  }
  .dpad-ring {
    position: relative;
    width: clamp(192px, min(54vw, 24vh), 224px);
    height: clamp(192px, min(54vw, 24vh), 224px);
    border-radius: 50%;
    background: radial-gradient(circle at 50% 45%, #1d2128, #121418);
    border: 1px solid var(--line);
    box-shadow: inset 0 2px 30px rgba(0, 0, 0, 0.5);
    display: grid;
    place-items: center;
  }
  .dpad-dir {
    position: absolute;
    background: transparent;
    border: none;
    cursor: pointer;
    padding: 8px;
    color: var(--muted);
    display: grid;
    place-items: center;
    touch-action: none;
  }
  .dpad-dir:active {
    color: var(--accent);
  }
  .dpad-dir .msr {
    font-size: 28px;
  }
  .dpad-dir.up { top: 8px; left: 50%; transform: translateX(-50%); }
  .dpad-dir.down { bottom: 8px; left: 50%; transform: translateX(-50%); }
  .dpad-dir.left { left: 8px; top: 50%; transform: translateY(-50%); }
  .dpad-dir.right { right: 8px; top: 50%; transform: translateY(-50%); }

  .dpad-center {
    width: clamp(76px, 21vw, 90px);
    height: clamp(76px, 21vw, 90px);
    border-radius: 50%;
    background: linear-gradient(160deg, #20252d, #171a1f);
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    color: var(--accent);
    font-family: var(--sans);
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.06em;
    cursor: pointer;
    box-shadow: 0 0 30px color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .dpad-center:active {
    background: #20252d;
  }

  .helper-text {
    text-align: center;
    font-size: 11px;
    color: var(--dim);
    margin-top: 2px;
  }

  .media-row {
    display: flex;
    gap: 8px;
    width: 100%;
  }
  .media-btn {
    flex: 1;
    height: 46px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
    color: var(--text-soft);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .media-btn:active {
    background: var(--surface-2);
  }
  .media-btn.play-btn {
    flex: 1.3;
    color: var(--text);
  }
  .media-btn .msr {
    font-size: 24px;
  }
  .media-btn.play-btn .msr {
    font-size: 26px;
  }

  .secondary-controls {
    display: flex;
    gap: 8px;
    width: 100%;
  }
  @media (max-width: 310px) {
    .keyboard-controls {
      display: grid;
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  .modal-error {
    margin: 10px 0 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--danger);
  }
  .control-btn {
    flex: 1;
    height: 46px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
    color: var(--text-soft);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .control-btn:active {
    background: var(--surface-2);
  }
  .control-btn.danger {
    border-color: rgba(251, 107, 95, 0.25);
    background: rgba(251, 107, 95, 0.08);
    color: var(--danger);
  }
  .control-btn .msr {
    font-size: 22px;
  }
  .keyboard-controls .control-btn.util-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    min-height: 48px;
    height: auto;
    padding: 5px 2px;
    min-width: 0;
  }
  .keyboard-controls .control-btn.util-btn .msr {
    font-size: 19px;
  }
  .util-glyph {
    font-size: 16px;
    line-height: 19px;
    font-weight: 600;
  }
  .util-label {
    font-family: var(--sans);
    font-size: 10px;
    font-weight: 600;
    line-height: 1.1;
    white-space: nowrap;
  }

  .compat-toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 16px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
  }
  .compat-toggle input {
    accent-color: var(--accent);
    width: 16px;
    height: 16px;
    min-height: 0;
    margin: 0;
    padding: 0;
    flex: none;
  }
  .remote-message {
    margin-top: 12px;
    font-size: 12px;
    color: var(--danger);
    text-align: center;
  }

  .modal-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.7);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: max(16px, env(safe-area-inset-top)) max(16px, env(safe-area-inset-right))
      max(16px, env(safe-area-inset-bottom)) max(16px, env(safe-area-inset-left));
    box-sizing: border-box;
    overscroll-behavior: contain;
    z-index: 200;
  }
  .modal-card {
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 20px;
    width: 100%;
    max-width: 320px;
    max-height: 100%;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-shadow: 0 15px 40px rgba(0, 0, 0, 0.6);
    box-sizing: border-box;
  }
  .modal-body {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 24px 24px 12px;
  }
  .modal-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    margin: -6px -10px 8px 0;
  }
  .modal-close {
    flex: none;
    width: 44px;
    height: 44px;
    border: 0;
    border-radius: 12px;
    background: transparent;
    color: var(--muted);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .modal-close:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 0;
  }
  .modal-close .msr {
    font-size: 20px;
  }
  .modal-card h3 {
    margin: 10px 0 0;
    font-size: 18px;
    font-weight: 700;
  }
  .modal-lede {
    margin: 0 0 16px;
    font-size: 13px;
    color: var(--muted);
    line-height: 1.4;
  }
  .modal-input {
    width: 100%;
    min-height: 48px;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 0 12px;
    color: var(--text);
    box-sizing: border-box;
    margin: 0;
    font-family: var(--sans);
  }
  .modal-input:focus {
    outline: 2px solid var(--accent);
    border-color: transparent;
  }
  .modal-actions {
    flex: none;
    display: flex;
    gap: 10px;
    padding: 8px 24px 24px;
    border-top: 1px solid transparent;
  }
  .modal-actions.divided {
    border-top-color: var(--line);
    padding-top: 16px;
  }
</style>
