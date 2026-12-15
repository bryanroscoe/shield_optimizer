<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { sameTv } from "../lib/tvTarget";
  import type { Screen } from "../lib/router.svelte";
  import BottomTabs from "../components/BottomTabs.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import FindRemoteButton from "../components/FindRemoteButton.svelte";
  import AppsSheet from "../components/AppsSheet.svelte";
  import { startRemoteVolume } from "../lib/remote-volume";
  import { modal } from "../lib/modal";
  import { preferences } from "../lib/preferences.svelte";
  import type { LaunchableApp } from "../lib/types";
  import { appLabel, pinnedApps, togglePin } from "../../../shared/remote-shortcuts";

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

  function noteResult(t: "channel" | "shell" | "none", ms: number) {
    if (t === "channel" || t === "shell") {
      transport = t;
      latency = ms;
    }
  }

  // The control channel starts lazily on the first press, so that press pays a
  // multi-second cold start. Warm it as soon as the screen has a live
  // connection: best-effort, never awaited by the input path, and the badge
  // reports the transport the next press will really use.
  let warmedSerial = "";
  async function warmChannel(serial: string) {
    warmedSerial = serial;
    try {
      const r = await api.remoteWarm(serial);
      // A real press that landed while we were warming owns the badge.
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
    // Compat mode never opens a channel; re-arm so unticking it warms again.
    if (forceShell || !live || !serial) {
      warmedSerial = "";
      return;
    }
    if (warmedSerial !== serial) void warmChannel(serial);
  });

  $effect(() => {
    const generation = session.generation;
    const serial = session.serial;
    if (!session.isConnected || session.liveness !== "live") return;
    return startRemoteVolume(
      () => session.isConnected && session.liveness === "live" && session.generation === generation && session.serial === serial,
      sendKey,
    );
  });

  function sendKey(key: string, repeat = false) {
    // A repeat tick is disposable. Never let interval ticks accumulate behind
    // a slow/falling-back request after the user's finger has moved on.
    if (!session.isConnected || destroyed || queuedWork >= 8 || (repeat && queuedWork > 0)) return;
    const serial = session.serial;
    const generation = session.generation;
    const shell = forceShell;
    enqueue(async () => {
      if (destroyed || generation !== session.generation || !session.isConnected) return;
      const start = performance.now();
      const r = await api.sendKey(serial, key, shell);
      if (destroyed || generation !== session.generation) return;
      noteResult(r.transport, Math.round(performance.now() - start));
      remoteMessage = r.ok ? "" : r.message;
      if (r.transport !== "channel") stopRepeat();
    });
  }

  // Hold-to-repeat for the D-pad — only armed on the fast channel, where a
  // hold won't pile the queue up far behind the finger.
  let repeatTimer: ReturnType<typeof setTimeout> | null = null;
  let repeatInterval: ReturnType<typeof setInterval> | null = null;
  function stopRepeat() {
    if (repeatTimer) { clearTimeout(repeatTimer); repeatTimer = null; }
    if (repeatInterval) { clearInterval(repeatInterval); repeatInterval = null; }
  }
  let lastPointerPress = -Infinity;
  function pressStart(key: string) {
    lastPointerPress = performance.now();
    sendKey(key);
    if (transport !== "channel") return;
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

  // After modal()'s own initial focus, so typing can start at once.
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

  // Keep Send text centered inside the live visual viewport above the soft
  // keyboard, so the input and Send/Cancel buttons aren't pushed underneath it.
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

  // As in ConfirmDialog: at large text the content scrolls inside the card
  // and Send/Cancel stay pinned, with a divider once anything is cut off.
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
    stopRepeat();
    forceShell = !forceShell;
    try {
      localStorage.setItem(FORCE_SHELL_KEY, forceShell ? "1" : "0");
    } catch {
      // non-fatal
    }
    transport = null;
    latency = null;
  }

  // Send Text targets the TV it was opened on, never a TV that took its place
  // while the dialog was up. A silent reconnect to that same TV (a liveness
  // blip) keeps the dialog and what was typed; sending still needs a live link.
  type TvRef = { serial: string; epoch: number };
  let keyboardTarget: TvRef | null = null;
  function isSameTv(target: TvRef | null): target is TvRef {
    return target !== null && !destroyed && sameTv(target);
  }

  async function handleSendText() {
    if (!textToSend || sending) return;
    const target = keyboardTarget;
    if (!isSameTv(target)) {
      modalError = "Not connected to the TV this was opened for. Nothing was sent.";
      return;
    }
    if (!session.isConnected) {
      modalError = "The TV isn't responding. Nothing was sent; your text is kept, so send it again once it reconnects.";
      return;
    }
    sending = true;
    modalError = "";
    try {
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
    } catch (e) {
      if (isSameTv(target)) modalError = String(e);
    } finally {
      sending = false;
    }
  }

  function openKeyboard() {
    if (!session.isConnected) {
      remoteMessage = "Not connected to a TV.";
      return;
    }
    keyboardTarget = { serial: session.serial, epoch: session.deviceEpoch };
    modalError = "";
    showKeyboardModal = true;
  }

  // Switching to another TV (or to none) closes what was opened for the old
  // one. A reconnect to the same verified TV does not: it would throw away
  // text the person typed (a long Wi-Fi password) over a harmless blip.
  let watched = session.deviceEpoch;
  $effect(() => {
    const key = session.deviceEpoch;
    if (key === watched) return;
    watched = key;
    if (showKeyboardModal) remoteMessage = "The TV connection changed, so Send text was closed.";
    showKeyboardModal = false;
    powerConfirm = false;
    keyboardTarget = null;
    textToSend = "";
    modalError = "";
  });

  function confirmPower() {
    powerConfirm = false;
    sendKey("power");
  }

  async function wakeTv() {
    if (session.isConnected) {
      sendKey("wakeup");
      return;
    }
    if (!session.connectedDevice || destroyed) {
      remoteMessage = "Not connected to a TV.";
      return;
    }
    const woke = await session.wakeCurrentSavedTv();
    if (destroyed) return;
    if (woke) {
      remoteMessage = "Sent Wake-on-LAN packet to the TV.";
      void session.reconnect({ allowWake: false });
    } else {
      remoteMessage = "The TV isn't responding, and no MAC address is saved to wake it.";
    }
  }

  // A queued Settings press runs only on the exact connection it was pressed on.
  function onConnection(target: { serial: string; generation: number }): boolean {
    return !destroyed && session.isConnected && session.serial === target.serial && session.generation === target.generation;
  }

  function openSettings() {
    if (!session.isConnected || destroyed || queuedWork >= 8) return;
    const target = { serial: session.serial, generation: session.generation };
    enqueue(async () => {
      if (!onConnection(target)) return;
      const r = await api.openSettings(target.serial);
      if (!onConnection(target)) return;
      remoteMessage = r.ok ? "" : r.message;
    });
  }

  // The Apps key: the TV's launchable apps by name, and up to three pinned
  // shortcuts filed under the TV's hardware id (never its address).
  const hardwareId = $derived(session.connectedDevice?.properties?.serial_number ?? null);
  let appsOpen = $state(false);
  let apps = $state<LaunchableApp[] | null>(null);
  let appsLoading = $state(false);
  let appsError = $state("");
  let appsMessage = $state("");
  let appsRequest = 0;
  let pins = $state<string[]>([]);

  function labelFor(pkg: string): string {
    const app = apps?.find((a) => a.package === pkg);
    return app ? appLabel(app) : pkg;
  }

  function storage(): Storage | null {
    try {
      return localStorage;
    } catch {
      return null;
    }
  }

  async function loadApps() {
    if (!session.isConnected) return;
    const target = { serial: session.serial, generation: session.generation };
    const request = ++appsRequest;
    appsLoading = true;
    appsError = "";
    try {
      const list = await api.listLaunchableApps(target.serial);
      if (request !== appsRequest || !onConnection(target)) return;
      apps = list;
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
    if (!apps && !appsLoading) void loadApps();
  }

  function launch(pkg: string) {
    if (!session.isConnected || destroyed || queuedWork >= 8) return;
    const target = { serial: session.serial, generation: session.generation };
    const label = labelFor(pkg);
    appsMessage = "";
    enqueue(async () => {
      if (!onConnection(target)) return;
      let message: string;
      let ok = false;
      try {
        const r = await api.launchApp(target.serial, pkg);
        ok = r.ok;
        const said = r.message.split("\n").find((line) => /Error|Exception/.test(line)) ?? r.message;
        message = r.ok ? `Opened ${label}.` : `Couldn't open ${label}. ${said}`.trim();
      } catch (e) {
        // A dropped connection rejects: say so where the press was made (the
        // sheet when it is open, the Remote otherwise), never on another TV.
        message = `Couldn't open ${label}. ${String(e)}`;
      }
      if (!onConnection(target)) return;
      appsMessage = message;
      remoteMessage = ok ? "" : message;
    });
  }

  function pin(pkg: string) {
    const store = storage();
    pins = store ? togglePin(store, hardwareId, pins, pkg).pins : pins;
  }

  // Pins belong to one TV: reload them, and drop the list, when it changes.
  $effect(() => {
    const id = hardwareId;
    void session.serial;
    untrack(() => {
      const store = storage();
      pins = store ? pinnedApps(store, id) : [];
      appsRequest++;
      apps = null;
      appsLoading = false;
      appsError = "";
      appsMessage = "";
      appsOpen = false;
    });
  });

  // Pinned shortcuts show names, so read the list once the screen has a TV.
  $effect(() => {
    if (session.isConnected && pins.length > 0 && apps === null && !appsLoading && !appsError) untrack(() => void loadApps());
  });

  // Screen view (experimental, More › Settings): one screencap at a time, a
  // short gap after each, so a slow TV sets the pace and frames never pile up.
  // It runs only while Remote is open on a live connection, the phone app is
  // in front, and the person hasn't paused it. Three failures in a row stop it.
  const FRAME_GAP_MS = 300;
  const MAX_FRAME_FAILURES = 3;
  let frameSrc = $state<string | null>(null);
  let framePaused = $state(false);
  let frameStopped = $state(false);
  let frameError = $state("");
  let pageHidden = $state(typeof document !== "undefined" && document.hidden);
  // The request a cancelled loop left behind; the next loop waits it out.
  let frameInFlight: Promise<unknown> = Promise.resolve();

  const frameLive = $derived(
    preferences.remoteScreenView && !framePaused && !frameStopped && !pageHidden &&
      session.isConnected && session.liveness === "live",
  );

  $effect(() => {
    if (!frameLive) return;
    const serial = session.serial;
    const generation = session.generation;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let failures = 0;
    const current = () => !cancelled && !destroyed && session.generation === generation && session.serial === serial;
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

  // Another TV (or none) never shows the old TV's picture or its error.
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
    destroyed = true;
    stopRepeat();
  });
</script>

<svelte:document onvisibilitychange={() => (pageHidden = document.hidden)} />

<div class="screen">
  <div class="topline">
    <div class="header-info">
      <h3 class="header-title">Remote</h3>
      <span class="device-subtitle">{session.deviceLabel}</span>
    </div>
    <div class="header-actions">
      {#if queuedWork > 0}
        <span class="queued-badge" aria-live="polite">
          <span class="pdot blink"></span>queued: {queuedWork}
        </span>
      {/if}
      {#if transport}
        <span class="mono latency-badge" class:compat={transport === "shell"}>
          <span class="l-dot"></span>{transport !== "channel"
            ? "compat"
            : latency === null
              ? "ready"
              : `${latency} ms`}
        </span>
      {/if}
      <FindRemoteButton />
    </div>
  </div>

  {#if preferences.remoteScreenView}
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
        <span class="msr">menu</span>
      </button>
    </div>

    <div class="dpad-container">
      <div class="dpad-ring">
        <button class="dpad-dir up" onpointerdown={() => pressStart("up")} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} onclick={(e) => activateDir(e, "up")} aria-label="Up">
          <span class="msr">keyboard_arrow_up</span>
        </button>
        <button class="dpad-dir down" onpointerdown={() => pressStart("down")} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} onclick={(e) => activateDir(e, "down")} aria-label="Down">
          <span class="msr">keyboard_arrow_down</span>
        </button>
        <button class="dpad-dir left" onpointerdown={() => pressStart("left")} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} onclick={(e) => activateDir(e, "left")} aria-label="Left">
          <span class="msr">keyboard_arrow_left</span>
        </button>
        <button class="dpad-dir right" onpointerdown={() => pressStart("right")} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} onclick={(e) => activateDir(e, "right")} aria-label="Right">
          <span class="msr">keyboard_arrow_right</span>
        </button>
        <button class="dpad-center" onclick={() => sendKey("select")}>OK</button>
      </div>
    </div>
    <HelpSheet title="Remote controls">
      <span class="helper-text">Tap direction to move · hold to repeat · center to select. The phone’s volume buttons control this TV while Remote is open.</span>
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
      <button class="control-btn" onclick={openKeyboard} aria-label="Keyboard input">
        <span class="msr">keyboard</span>
      </button>
      <button class="control-btn" onclick={() => sendKey("tab")} aria-label="Tab key">Tab</button>
      <button class="control-btn" onclick={openSettings} aria-label="Settings">
        <span class="msr">settings</span>
      </button>
      <button class="control-btn" onclick={wakeTv} aria-label="Wake the TV">
        <span class="msr">light_mode</span>
      </button>
      <button class="control-btn danger" onclick={() => (powerConfirm = true)} aria-label="Power">
        <span class="msr">power_settings_new</span>
      </button>
    </div>

    <div class="shortcut-row" data-shortcuts>
      {#each pins as pkg (pkg)}
        <button class="shortcut-btn" onclick={() => launch(pkg)} aria-label={`Open ${labelFor(pkg)}`}>{labelFor(pkg)}</button>
      {/each}
      <button class="shortcut-btn apps-key" onclick={openApps} aria-haspopup="dialog" aria-expanded={appsOpen}>
        <span class="msr" aria-hidden="true">smart_display</span>Open app
      </button>
    </div>

    <label class="compat-toggle">
      <input type="checkbox" checked={forceShell} onchange={toggleForceShell} />
      Compatibility mode (slower, universal)
    </label>

    {#if remoteMessage}
      <p class="remote-message mono">{remoteMessage}</p>
    {/if}
  </div>

  {#if appsOpen}
    <AppsSheet
      {apps}
      loading={appsLoading}
      error={appsError}
      {pins}
      message={appsMessage}
      onOpen={launch}
      onPin={pin}
      onRefresh={loadApps}
      onClose={() => (appsOpen = false)}
    />
  {/if}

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
  <BottomTabs active="remote" {navigate} />
</div>

<style>
  .header-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .header-title {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .device-subtitle {
    font-size: 12px;
    color: var(--muted);
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .latency-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 600;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 10%, transparent);
    border: 1px solid color-mix(in srgb, var(--teal) 22%, transparent);
    padding: 6px 11px;
    border-radius: 999px;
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
  .latency-badge.compat {
    color: var(--muted);
    background: color-mix(in srgb, var(--text) 6%, transparent);
    border-color: var(--line);
  }
  .l-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
    box-shadow: 0 0 8px currentColor;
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
    width: 100%;
    margin-top: 10px;
  }

  .nav-row {
    display: flex;
    gap: 10px;
    width: 100%;
    margin-bottom: 18px;
  }
  .remote-btn {
    flex: 1;
    height: 48px;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--surface);
    color: var(--text-soft);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .remote-btn:active {
    background: var(--surface-2);
  }
  .remote-btn .msr {
    font-size: 20px;
  }

  .dpad-container {
    display: grid;
    place-items: center;
    padding: 12px 0 6px;
  }
  .dpad-ring {
    position: relative;
    width: 262px;
    height: 262px;
    border-radius: 50%;
    background: radial-gradient(circle at 50% 40%, #1b1f26, #121418);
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
    padding: 10px;
    color: var(--muted);
    display: grid;
    place-items: center;
    touch-action: none;
  }
  .dpad-dir:active {
    color: var(--accent);
  }
  .dpad-dir .msr {
    font-size: 30px;
  }
  .dpad-dir.up { top: 12px; left: 50%; transform: translateX(-50%); }
  .dpad-dir.down { bottom: 12px; left: 50%; transform: translateX(-50%); }
  .dpad-dir.left { left: 12px; top: 50%; transform: translateY(-50%); }
  .dpad-dir.right { right: 12px; top: 50%; transform: translateY(-50%); }

  .dpad-center {
    width: 104px;
    height: 104px;
    border-radius: 50%;
    background: linear-gradient(160deg, #20252d, #171a1f);
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    color: var(--accent);
    font-family: var(--sans);
    font-size: 16px;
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
    margin-top: 6px;
  }

  .media-row {
    display: flex;
    gap: 10px;
    margin-top: 18px;
    width: 100%;
  }
  .media-btn {
    flex: 1;
    height: 54px;
    border: 1px solid var(--line);
    border-radius: 15px;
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
    font-size: 26px;
  }
  .media-btn.play-btn .msr {
    font-size: 28px;
  }

  .secondary-controls {
    display: flex;
    gap: 10px;
    margin-top: 10px;
    width: 100%;
  }
  /* Pinned names wrap rather than clip: an app's name is the only label. */
  .shortcut-row {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 10px;
    width: 100%;
  }
  .shortcut-btn {
    flex: 1 1 auto;
    min-width: min(100%, 88px);
    max-width: 100%;
    min-height: 48px;
    padding: 6px 10px;
    border: 1px solid var(--line);
    border-radius: 15px;
    background: var(--surface);
    color: var(--text);
    font-family: var(--sans);
    font-size: 0.875rem;
    font-weight: 600;
    overflow-wrap: break-word;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    cursor: pointer;
  }
  .shortcut-btn .msr {
    font-size: 20px;
  }
  .shortcut-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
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
    height: 50px;
    border: 1px solid var(--line);
    border-radius: 15px;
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
