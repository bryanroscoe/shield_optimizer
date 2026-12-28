<script lang="ts">
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import { onDestroy, tick, untrack } from "svelte";
  import type { DeviceType, LaunchableApp, SendTextResult } from "$lib/types";
  import Icon from "$lib/components/Icon.svelte";
  import ErrorNotice from "$lib/components/ErrorNotice.svelte";
  import ScreenView from "$lib/components/ScreenView.svelte";
  import VolumeRouteNote from "$lib/components/VolumeRouteNote.svelte";
  import { uiPrefs } from "$lib/ui-prefs.svelte";
  import { api } from "$lib/api";
  import { getRemoteForceShell, setRemoteForceShell } from "$lib/prefs";
  import { appLabel, filterApps, MAX_PINS, pinnedApps, togglePin } from "../../../shared/remote-shortcuts";

  let {
    serial,
    active = true,
    deviceType = "unknown",
    hardwareId = null,
  }: { serial: string; active?: boolean; deviceType?: DeviceType; hardwareId?: string | null } = $props();

  // The locator activity exists only on Shield builds, so the control appears
  // only for a device that reported itself as a Shield, as on the phone.
  let isShield = $derived(deviceType === "shield");
  let findBusy = $state(false);
  let findMessage = $state<{ ok: boolean; text: string } | null>(null);
  let findTimer: ReturnType<typeof setTimeout> | null = null;

  async function findRemote() {
    if (findBusy) return;
    const target = serial;
    findBusy = true;
    findMessage = null;
    if (findTimer) clearTimeout(findTimer);
    try {
      const res = await api.findRemote(target);
      if (serial !== target) return;
      findMessage = res.ok
        ? { ok: true, text: "Ringing your Shield remote. Listen for the beep." }
        : { ok: false, text: `${res.message || "Couldn't ring the remote."} Check that the TV is on.` };
    } catch (error) {
      if (serial !== target) return;
      findMessage = { ok: false, text: `${String(error)} Check that the TV is on.` };
    } finally {
      findBusy = false;
    }
    if (findMessage?.ok) findTimer = setTimeout(() => (findMessage = null), 5000);
  }

  // Escape hatch: force the slow but universal `input` transport, skipping the
  // fast scrcpy channel. Persisted across sessions.
  let forceShell = $state(getRemoteForceShell());

  function toggleForceShell() {
    invalidate();
    forceShell = !forceShell;
    setRemoteForceShell(forceShell);
    // Reset the cue so it reflects the next send's actual transport.
    transport = null;
  }

  /// Rolling echo of what live typing has sent (display only).
  let remoteEcho = $state("");
  let remoteMessage = $state("");
  let remoteCaptureFocused = $state(false);
  /// Transport the backend last reported: "channel" = instant scrcpy socket,
  /// "shell" = slow `input` fallback (~700 ms/press), null until the first
  /// send. Drives the status cue, typing batch window, and hold-to-repeat.
  let transport = $state<"channel" | "shell" | null>(null);
  // Keystrokes are sent strictly in order through one promise chain — a
  // backspace must never overtake the characters typed before it.
  const MAX_PENDING_ACTIONS = 128;
  const MAX_PENDING_BYTES = 64 * 1024;
  let pendingActions = 0;
  let pendingBytes = 0;
  const encoder = new TextEncoder();
  let remoteQueue: Promise<void> = Promise.resolve();
  let remoteBuffer = "";
  let remoteFlushTimer: ReturnType<typeof setTimeout> | null = null;

  let epoch = 0;
  let logicalSession: { serial: string; epoch: number; promise: Promise<string> } | null = null;

  function closeSession(session: typeof logicalSession) {
    if (!session) return;
    const closingEpoch = epoch;
    void session.promise.then(generation => api.remoteClose(session.serial, generation), () => undefined).catch(error => {
      if (epoch === closingEpoch && serial === session.serial) {
        remoteMessage = [remoteMessage, `Couldn't confirm the remote disconnected: ${String(error)}`].filter(Boolean).join(" ");
      }
    });
  }

  function invalidate() {
    epoch++;
    remoteQueue = Promise.resolve();
    remoteBuffer = "";
    if (remoteFlushTimer) clearTimeout(remoteFlushTimer);
    remoteFlushTimer = null;
    stopRepeat();
    closeSession(logicalSession);
    logicalSession = null;
    transport = null;
  }

  function sessionFor(target: string, version: number) {
    if (!logicalSession || logicalSession.epoch !== version) {
      const session = { serial: target, epoch: version, promise: api.remoteOpen(target).then(r => r.generation) };
      logicalSession = session;
    }
    return logicalSession.promise;
  }

  function rejectInput(message: string) {
    invalidate();
    remoteMessage = message;
  }

  function remoteEnqueue(work: (target: string, mode: boolean, generation: string) => Promise<SendTextResult>, bytes = 0) {
    if (!active) return;
    if (pendingActions >= MAX_PENDING_ACTIONS || pendingBytes + bytes > MAX_PENDING_BYTES) {
      rejectInput("Too many presses queued. Unsent input was dropped; check the TV before sending more.");
      return;
    }
    pendingActions++;
    pendingBytes += bytes;
    const version = epoch;
    const target = serial;
    const mode = forceShell;
    remoteQueue = remoteQueue.then(async () => {
      if (!active || epoch !== version) return;
      const generation = await sessionFor(target, version);
      if (!active || epoch !== version) return;
      const result = await work(target, mode, generation);
      if (!active || epoch !== version) return;
      if (result.transport === "channel" || result.transport === "shell") transport = result.transport;
      remoteMessage = result.ok ? "" : result.message;
      if (!result.ok) invalidate();
    }).catch(error => {
      if (!active || epoch !== version) return;
      remoteMessage = String(error);
      invalidate();
    }).finally(() => {
      pendingActions--;
      pendingBytes -= bytes;
    });
  }

  function remoteFlushBuffer() {
    if (remoteFlushTimer) clearTimeout(remoteFlushTimer);
    remoteFlushTimer = null;
    if (!remoteBuffer) return;
    const chunk = remoteBuffer;
    remoteBuffer = "";
    remoteEnqueue((target, mode, generation) => api.sendText(target, chunk, mode, generation), encoder.encode(chunk).length);
  }

  function sendRemoteKey(key: string) {
    remoteFlushBuffer();
    remoteEnqueue((target, mode, generation) => api.sendKey(target, key, mode, generation));
  }

  /// Send pasted text as whole lines rather than synthesised keystrokes.
  ///
  /// One `input text` per line is a single round trip instead of one per
  /// character, which matters most for long URLs, usernames and passwords
  /// that are miserable to type on a remote (#91).
  ///
  /// Newlines become explicit Enter presses, in order, because `input text`
  /// cannot carry them — sending them literally would silently drop them and
  /// paste something different from what was on the clipboard.
  function sendPastedText(raw: string) {
    if (raw.length > MAX_PENDING_BYTES) {
      rejectInput("That paste is too long for Remote. Nothing from it was sent, and unsent input was dropped.");
      return;
    }
    const text = raw.replace(/\r\n?/g, "\n");
    if (!text) return;
    const lines = text.split("\n");
    const actions = lines.filter(line => line.length > 0).length + lines.length - 1;
    const bytes = encoder.encode(text).length + encoder.encode(remoteBuffer).length;
    if (pendingActions + actions + (remoteBuffer ? 1 : 0) > MAX_PENDING_ACTIONS || pendingBytes + bytes > MAX_PENDING_BYTES) {
      rejectInput("That paste is too long for Remote. Nothing from it was sent, and unsent input was dropped.");
      return;
    }
    remoteFlushBuffer();
    lines.forEach((line, i) => {
      if (line) {
        remoteEnqueue((target, mode, generation) => api.sendText(target, line, mode, generation), encoder.encode(line).length);
      }
      if (i < lines.length - 1) sendRemoteKey("enter");
    });
    // Echo shows a newline as a return glyph so a multi-line paste is legible.
    remoteEcho = Array.from(remoteEcho + text.replace(/\n/g, "\u23ce")).slice(-60).join("");
  }

  /// The capture is a non-editable div, but a focused one still receives paste
  /// with `clipboardData` populated — verified in both Chromium and WebKit,
  /// the latter being what Tauri uses on macOS. No clipboard permission and no
  /// plugin needed for this path.
  function remotePaste(event: ClipboardEvent) {
    event.preventDefault();
    const text = event.clipboardData?.getData("text") ?? "";
    if (!text) return;
    remoteMessage = "";
    sendPastedText(text);
  }

  /// The button exists because a dashed box that silently accepts Cmd+V is not
  /// something anyone would guess at. Reading the clipboard directly can be
  /// refused, so say what to do instead rather than failing silently.
  async function pasteFromClipboard() {
    remoteMessage = "";
    const version = epoch;
    try {
      const text = await navigator.clipboard.readText();
      if (!active || epoch !== version) return;
      if (!text) {
        remoteMessage = "Clipboard is empty.";
        return;
      }
      sendPastedText(text);
    } catch {
      if (!active || epoch !== version) return;
      remoteMessage =
        "Couldn't read the clipboard. Click the typing box, then press \u2318V / Ctrl+V.";
    }
  }

  // Settings opens via an intent (am start), not a keycode — the Shield's gear
  // button is an intent launch, and KEYCODE_SETTINGS/MENU no-op when injected.
  function openSettings() {
    remoteFlushBuffer();
    remoteEnqueue((target, _mode, generation) => api.openSettings(target, generation));
  }

  function openVolumeSetup(shieldSetup: boolean) {
    if (!shieldSetup) return openSettings();
    remoteFlushBuffer();
    remoteEnqueue((target, _mode, generation) => api.openVolumeSetup(target, generation));
  }

  // The Open app picker: the TV's launchable apps by name, and up to three pinned
  // shortcuts filed under the TV's hardware id (never its address).
  let appsOpen = $state(false);
  let apps = $state<LaunchableApp[] | null>(null);
  let appsLoading = $state(false);
  let appsError = $state("");
  let appsQuery = $state("");
  let appsMessage = $state("");
  let appsRequest = 0;
  let pins = $state<string[]>([]);
  let pinNote = $state("");
  let filteredApps = $derived(apps ? filterApps(apps, appsQuery) : []);

  function labelFor(pkg: string): string {
    const app = apps?.find((a) => a.package === pkg);
    return app ? appLabel(app) : pkg;
  }

  async function loadApps() {
    const target = serial;
    const request = ++appsRequest;
    appsLoading = true;
    appsError = "";
    try {
      const list = await api.listLaunchableApps(target);
      if (serial !== target || request !== appsRequest) return;
      apps = list;
    } catch (error) {
      if (serial !== target || request !== appsRequest) return;
      appsError = String(error);
    } finally {
      if (serial === target && request === appsRequest) appsLoading = false;
    }
  }

  let appsKey = $state<HTMLButtonElement | null>(null);

  function toggleApps() {
    appsOpen = !appsOpen;
    appsMessage = "";
    if (appsOpen && !apps && !appsLoading) void loadApps();
  }

  /// Closing from inside the panel puts focus back on Open app, so keyboard
  /// users aren't dropped at the top of the page.
  function closeApps() {
    appsOpen = false;
    appsMessage = "";
    void tick().then(() => appsKey?.focus());
  }

  function appsKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.preventDefault();
    closeApps();
  }

  function launch(pkg: string) {
    const label = labelFor(pkg);
    appsMessage = "";
    remoteFlushBuffer();
    remoteEnqueue(async (target, _mode, generation) => {
      const result = await api.launchApp(target, pkg, generation);
      if (result.ok) {
        if (serial === target) appsMessage = `Opened ${label}.`;
        return result;
      }
      const said = result.message.split("\n").find((line) => /Error|Exception/.test(line)) ?? result.message;
      return { ...result, message: `Couldn't open ${label}. ${said}`.trim() };
    });
  }

  function storage(): Storage | null {
    try {
      return localStorage;
    } catch {
      return null;
    }
  }

  function pin(pkg: string) {
    const store = storage();
    const result = store ? togglePin(store, hardwareId, pins, pkg) : { pins, saved: false };
    pins = result.pins;
    pinNote = !result.saved && hardwareId === null ? "This TV has no hardware id, so pins last until you leave this page." : "";
  }

  // Pins belong to one TV: reload them whenever the TV changes.
  $effect(() => {
    const id = hardwareId;
    void serial;
    untrack(() => {
      const store = storage();
      pins = store ? pinnedApps(store, id) : [];
      pinNote = "";
      appsRequest++;
      apps = null;
      appsLoading = false;
      appsError = "";
      appsMessage = "";
      appsQuery = "";
      appsOpen = false;
    });
  });

  // Pinned shortcuts show names, so read the list once the tab is in use.
  $effect(() => {
    if (active && pins.length > 0 && apps === null && !appsLoading && !appsError) untrack(() => void loadApps());
  });

  // Hold-to-repeat for the D-pad: first repeat after 400 ms, then ~7/s. Only
  // armed on the instant channel — on the slow shell transport the queue
  // would pile up far behind the finger, so a hold is just one press there.
  let repeatTimer: ReturnType<typeof setTimeout> | null = null;
  let repeatInterval: ReturnType<typeof setInterval> | null = null;

  function stopRepeat() {
    if (repeatTimer) { clearTimeout(repeatTimer); repeatTimer = null; }
    if (repeatInterval) { clearInterval(repeatInterval); repeatInterval = null; }
  }

  function pressStart(key: string) {
    stopRepeat();
    sendRemoteKey(key);
    if (transport !== "channel") return;
    repeatTimer = setTimeout(() => {
      repeatInterval = setInterval(() => sendRemoteKey(key), 140);
    }, 400);
  }

  function remoteKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey || e.isComposing || !active) return;
    if (e.key === "Backspace") {
      e.preventDefault();
      remoteEcho = Array.from(remoteEcho).slice(0, -1).join("");
      sendRemoteKey("delete");
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      remoteEcho = "";
      sendRemoteKey("enter");
      return;
    }
    if (Array.from(e.key).length === 1) {
      // The channel injects full UTF-8; the shell fallback re-checks and
      // rejects non-ASCII with a clear message, so don't pre-filter here.
      e.preventDefault();
      if (!appendBuffered(e.key)) return;
      remoteEcho = Array.from(remoteEcho + e.key).slice(-60).join("");
      // Channel sends are ~ms, so flush almost immediately — characters land
      // on the TV as you type. The shell fallback pays ~700 ms per call, so
      // batch rapid typing into one `input text` per pause instead.
      if (remoteFlushTimer) clearTimeout(remoteFlushTimer);
      remoteFlushTimer = setTimeout(remoteFlushBuffer, transport === "shell" ? 250 : 30);
    }
  }

  function appendBuffered(text: string) {
    if (text.length > MAX_PENDING_BYTES || pendingBytes + encoder.encode(remoteBuffer).length + encoder.encode(text).length > MAX_PENDING_BYTES) {
      rejectInput("Text is too long for the remote queue. Unsent text was dropped; check the TV before sending more.");
      return false;
    }
    remoteBuffer += text;
    return true;
  }

  function compositionEnd(event: CompositionEvent) {
    if (!active || !event.data) return;
    if (!appendBuffered(event.data)) return;
    remoteEcho = Array.from(remoteEcho + event.data).slice(-60).join("");
    remoteFlushBuffer();
  }

  $effect(() => {
    const target = serial;
    const visible = active;
    // A same-address refresh that reports another TV drops queued presses and
    // launches too, so nothing meant for one TV reaches the next.
    const identity = hardwareId;
    untrack(() => {
      invalidate();
      remoteEcho = "";
      remoteMessage = "";
      remoteCaptureFocused = false;
    });
    return () => { void target; void visible; void identity; invalidate(); };
  });

  onDestroy(() => {
    invalidate();
    if (findTimer) clearTimeout(findTimer);
  });
</script>

<svelte:window onblur={invalidate} />
<svelte:document onvisibilitychange={() => { if (document.hidden) invalidate(); }} />

<div class="card" role="tabpanel" tabindex={0} id="tabpanel-remote" aria-labelledby="tab-remote">
  <div class="remote-header">
    <h2><Icon name="settings_remote" size={20} /> Remote</h2>
    <div class="header-actions">
      {#if transport}
        <span class="transport" class:live={transport === "channel"}
          title={transport === "channel"
            ? "Fast channel: presses reach the TV in milliseconds, and holding a D-pad button repeats."
            : "Compatibility mode: about 0.7s per press."}>
          {transport === "channel" ? "● instant" : "○ compatible (slower)"}
        </span>
      {/if}
      {#if isShield}
        <button
          class="small-action find-remote"
          onclick={findRemote}
          disabled={findBusy}
          data-tip="Makes the Shield remote beep. The TV must be on."
          data-tip-align="end"
        ><Icon name="settings_remote" size={14} /> {findBusy ? "Ringing…" : "Find remote"}</button>
      {/if}
    </div>
  </div>
  {#if isShield}
    <p class="find-status small" class:warn-text={findMessage && !findMessage.ok} role="status">{findMessage?.text ?? ""}</p>
  {/if}
  <div class="remote-layout" class:with-screen={uiPrefs.screenView}>
    <div class="remote-side">
      {#if uiPrefs.screenView}
        <div class="remote-screen">
          <ScreenView {serial} {active} {hardwareId} />
        </div>
      {/if}
      <div class="remote-typing">
        <div class="typing-header">
          <h3>Live typing</h3>
          <button class="small-action" onclick={() => sendRemoteKey("tab")} aria-label="Tab key" title="Move focus to the next TV field">Tab</button>
        </div>
        <p class="muted small">Sends typing to the focused TV app.</p>
        <HelpDetails label="Typing help">
          <p class="muted small">
            Click the box and type. ⌘V / Ctrl+V pastes.
          </p>
        </HelpDetails>
        <div
          class="type-capture"
          class:focused={remoteCaptureFocused}
          tabindex="0"
          role="textbox"
          aria-label="Live typing capture: keystrokes and pasted text are sent to the TV"
          onkeydown={remoteKeydown}
          oncompositionend={compositionEnd}
          onpaste={remotePaste}
          onfocus={() => (remoteCaptureFocused = true)}
          onblur={() => (remoteCaptureFocused = false)}
        >
          <!-- Inside the box, because pasting is a thing you do *to* this box.
               `preventDefault` on mousedown keeps the click from pulling focus
               off the capture — otherwise pasting would end the typing session
               it exists to serve. -->
          <button
            class="small-action paste-action"
            onclick={pasteFromClipboard}
            onmousedown={(e) => e.preventDefault()}
            data-tip="Send the clipboard to the TV"
            data-tip-align="end"
          ><Icon name="content_paste" size={13} /> Paste</button>
          {#if remoteEcho}
            <span class="mono">{remoteEcho}</span><span class="caret">▏</span>
          {:else if remoteCaptureFocused}
            <span class="muted">Type now. Sending to the TV…</span><span class="caret">▏</span>
          {:else}
            <span class="muted">Click here, then type</span>
          {/if}
        </div>
        {#if remoteMessage}
          <p class="warn-text small mono">{remoteMessage}</p>
        {/if}
      </div>
    </div>
    <div class="remote-pad">
      <!-- Row order follows mobile board 6.1: nav trio, then the disc as the
           anchor, then transport, volume, and the system trio last. -->
      <div class="remote-row nav-row">
        <button onclick={() => sendRemoteKey("back")} title="Back"><Icon name="arrow_back" size={16} /> Back</button>
        <button onclick={() => sendRemoteKey("home")} title="Home"><Icon name="home" size={16} /> Home</button>
        <button onclick={() => sendRemoteKey("recents")} title="Recent apps / app switcher"><Icon name="apps" size={16} /> Recents</button>
      </div>
      <!-- D-pad uses pointerdown/up (not click) so holding a direction
           auto-repeats on the fast channel; pointerleave/cancel stop the
           repeat if the cursor slides off mid-hold. -->
      <!-- Four wedges, not a 3x3 grid, so the disc has no dead corners: each
           direction is a quarter of the circle, clipped to a triangle.
           `clip-path` clips hit testing too, so the wedges meet exactly and
           there is nowhere inside the disc that is not a direction. -->
      <div class="dpad">
        <button class="dir up" onpointerdown={() => pressStart("up")} onclick={(event) => { if (event.detail === 0) sendRemoteKey("up"); }} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} title="D-pad up (hold to repeat)" aria-label="D-pad up"><Icon name="keyboard_arrow_up" size={24} /></button>
        <button class="dir right" onpointerdown={() => pressStart("right")} onclick={(event) => { if (event.detail === 0) sendRemoteKey("right"); }} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} title="D-pad right (hold to repeat)" aria-label="D-pad right"><Icon name="keyboard_arrow_right" size={24} /></button>
        <button class="dir down" onpointerdown={() => pressStart("down")} onclick={(event) => { if (event.detail === 0) sendRemoteKey("down"); }} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} title="D-pad down (hold to repeat)" aria-label="D-pad down"><Icon name="keyboard_arrow_down" size={24} /></button>
        <button class="dir left" onpointerdown={() => pressStart("left")} onclick={(event) => { if (event.detail === 0) sendRemoteKey("left"); }} onpointerup={stopRepeat} onpointerleave={stopRepeat} onpointercancel={stopRepeat} title="D-pad left (hold to repeat)" aria-label="D-pad left"><Icon name="keyboard_arrow_left" size={24} /></button>
        <button class="ok" onclick={() => sendRemoteKey("select")} title="Select / OK">OK</button>
      </div>
      <!-- On screen rather than in the status pill's tooltip: it changes with
           the transport, and it is the one thing you need to know before you
           hold a direction down. -->
      {#if transport}
        <p class="pad-caption">
          {transport === "channel"
            ? "Hold a direction to repeat"
            : "Each press takes about 0.7s"}
        </p>
      {/if}
      <div class="remote-keys">
      <div class="remote-row transport-row">
        <button onclick={() => sendRemoteKey("rewind")} title="Rewind" data-tip="Rewind" aria-label="Rewind"><Icon name="fast_rewind" size={18} /></button>
        <button onclick={() => sendRemoteKey("play_pause")} title="Play / Pause" data-tip="Play / Pause" aria-label="Play or pause"><Icon name="play_pause" size={20} /></button>
        <button onclick={() => sendRemoteKey("fast_forward")} title="Fast forward" data-tip="Fast forward" aria-label="Fast forward"><Icon name="fast_forward" size={18} /></button>
      </div>
      <div class="remote-row">
        <button onclick={() => sendRemoteKey("volume_down")} title="Volume down" data-tip="Volume down" aria-label="Volume down"><Icon name="volume_down" size={18} /></button>
        <button onclick={() => sendRemoteKey("mute")} title="Mute" data-tip="Mute" aria-label="Mute"><Icon name="volume_off" size={18} /></button>
        <button onclick={() => sendRemoteKey("volume_up")} title="Volume up" data-tip="Volume up" aria-label="Volume up"><Icon name="volume_up" size={18} /></button>
      </div>
      <VolumeRouteNote {serial} {active} {hardwareId} onOpen={openVolumeSetup} />
      <div class="remote-row">
        <button onclick={openSettings} title="Open TV Settings"><Icon name="settings" size={16} /> Settings</button>
        <button onclick={() => sendRemoteKey("wakeup")} title="Wake the TV">Wake</button>
        <button class="power" onclick={() => sendRemoteKey("power")} title="Power toggle (sleep / wake)"><Icon name="power_settings_new" size={16} /> Power</button>
      </div>
      </div>
      <div class="shortcut-row" data-shortcuts>
        {#each pins as pkg (pkg)}
          <button class="shortcut" onclick={() => launch(pkg)} title={`Open ${labelFor(pkg)}`}>{labelFor(pkg)}</button>
        {/each}
        <button
          class="apps-key"
          bind:this={appsKey}
          onclick={toggleApps}
          aria-expanded={appsOpen}
          aria-controls="remote-apps-panel"
        ><Icon name="play_circle" size={16} /> Open app</button>
      </div>
      <!-- A setting about how this remote talks to the TV, so it sits with the
           remote and with the caption it changes — not in the card header,
           where it would look like a page-level control. -->
      <label class="compat-toggle" title="Use the slower, universal input if the fast channel isn't working on this TV.">
        <input type="checkbox" checked={forceShell} onchange={toggleForceShell} />
        Compatibility mode
      </label>
    </div>
  </div>
  {#if appsOpen}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <section class="apps-panel" id="remote-apps-panel" aria-labelledby="remote-apps-heading" onkeydown={appsKeydown}>
      <div class="apps-head">
        <h3 id="remote-apps-heading">Apps on this TV</h3>
        <span class="muted small">{pins.length} of {MAX_PINS} pinned</span>
        <div class="apps-head-actions">
          <button class="small-action" onclick={loadApps} disabled={appsLoading}><Icon name="refresh" size={14} /> Refresh</button>
          <button class="small-action" onclick={closeApps}>Close</button>
        </div>
      </div>
      <input class="apps-search" type="search" placeholder="Search apps" aria-label="Search apps" bind:value={appsQuery} />
      {#if appsLoading && !apps}
        <p class="muted small" role="status">Reading the TV's apps…</p>
      {:else if appsError}
        <ErrorNotice error={appsError} action="List apps" />
      {:else if apps && apps.length === 0}
        <p class="muted small">The TV didn't list any apps it can open.</p>
      {:else if apps}
        {#if filteredApps.length === 0}
          <p class="muted small">No app matches "{appsQuery.trim()}".</p>
        {/if}
        <ul class="apps-list">
          {#each filteredApps as app (app.package)}
            {@const pinned = pins.includes(app.package)}
            <li class="app-item" data-app={app.package}>
              <div class="app-text">
                <span class="app-name">{appLabel(app)}</span>
                {#if app.name}<span class="mono muted small">{app.package}</span>{/if}
              </div>
              <div class="app-actions">
                <button class="small-action" onclick={() => launch(app.package)} aria-label={`Open ${appLabel(app)}`}>Open</button>
                <button
                  class="small-action"
                  onclick={() => pin(app.package)}
                  aria-pressed={pinned}
                  aria-label={`${pinned ? "Unpin" : "Pin"} ${appLabel(app)}`}
                  disabled={!pinned && pins.length >= MAX_PINS}
                  title={!pinned && pins.length >= MAX_PINS ? `Unpin one first: the remote holds ${MAX_PINS}` : undefined}
                ><Icon name="bookmark" size={14} /> {pinned ? "Unpin" : "Pin"}</button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
      {#if pinNote}<p class="muted small">{pinNote}</p>{/if}
      <p class="small apps-status" role="status">{appsMessage}</p>
    </section>
  {/if}
</div>

<style>
  /* Shared scoped utilities duplicated from the page; global rules
     (.muted, button) live in the layout and are inherited. */
  .remote-header {
    display: flex;
    align-items: baseline;
    gap: 0.8rem;
    flex-wrap: wrap;
  }
  .header-actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
  }
  .find-remote {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .find-status {
    margin: 0.35rem 0 0.75rem;
  }
  /* Kept in the accessibility tree while empty so the result is announced. */
  .find-status:empty {
    margin: 0;
  }
  .transport {
    font-size: 0.74rem;
    color: var(--fg-muted);
    cursor: default;
  }
  .compat-toggle {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    margin-top: 0.2rem;
    font-size: 0.78rem;
    color: var(--fg-muted);
    cursor: pointer;
  }
  .compat-toggle input {
    accent-color: var(--accent-strong);
    cursor: pointer;
  }
  .transport.live {
    color: var(--ok);
  }
  .small {
    font-size: 0.82rem;
  }
  .mono {
    font-family: var(--mono);
  }
  .warn-text {
    color: var(--warn);
  }

  /* Bounded and centred rather than stretched. Nothing on this screen scales
     with the viewport — a capture box that echoes about sixty characters has
     no business being 1200px wide — so letting the row fill a wide card would
     leave the remote in a narrow rail beside several hundred pixels of nothing. */
  .remote-layout {
    display: flex;
    gap: 3rem;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: center;
    max-width: 900px;
    margin-inline: auto;
  }
  /* The pad reads first and the typing box second: the remote is the thing
     this screen is, and the left edge is where a reader starts. DOM order
     stays typing-then-pad so Tab still reaches the capture box before fifteen
     buttons and the paste path is untouched. */
  .remote-typing {
    order: 2;
  }
  .remote-pad {
    order: 1;
  }
  @media (max-width: 760px) {
    /* Stacked, the order that matters is reading order again. */
    .remote-typing,
    .remote-pad {
      order: 0;
    }
  }
  .remote-typing {
    /* ~60ch of mono: the echo's own length. */
    flex: 0 1 480px;
    max-width: 480px;
    min-width: 280px;
  }
  /* Without the screen view this wrapper is invisible to layout. With it, the
     picture sits beside the pad above the typing box, so the screen and the
     buttons that change it are seen together; stacked, the picture comes
     first and the pad straight after it. */
  .remote-side {
    display: contents;
  }
  .remote-layout.with-screen {
    display: grid;
    /* The pad keeps its 340px, and grows only when larger text widens the disc. */
    grid-template-columns: minmax(340px, max-content) minmax(280px, 640px);
    grid-template-areas: "pad side";
    align-items: start;
    column-gap: 3rem;
    max-width: 1060px;
  }
  .remote-layout.with-screen .remote-side {
    display: flex;
    flex-direction: column;
    grid-area: side;
    min-width: 0;
  }
  .remote-layout.with-screen .remote-pad {
    grid-area: pad;
    max-width: none;
  }
  .remote-layout.with-screen .remote-typing {
    flex: none;
    max-width: none;
    min-width: 0;
  }
  @media (max-width: 900px) {
    .remote-layout.with-screen {
      grid-template-columns: minmax(0, 640px);
      grid-template-areas: "screen" "pad" "typing";
      row-gap: 1.5rem;
    }
    .remote-layout.with-screen .remote-side {
      display: contents;
    }
    .remote-layout.with-screen .remote-screen {
      grid-area: screen;
    }
    .remote-layout.with-screen .remote-typing {
      grid-area: typing;
    }
    .remote-layout.with-screen .remote-pad {
      justify-self: center;
    }
  }
  .typing-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .typing-header h3 {
    margin: 0;
  }
  /* Same shape as the small actions in the Files and Install APK tabs; Svelte
     scopes styles per component, so it is redeclared rather than inherited. */
  .small-action {
    padding: 0.2rem 0.6rem;
    font-size: 0.78rem;
  }
  .type-capture {
    /* Five lines, so a pasted URL or a multi-line paste has somewhere to go
       and the column reads as a surface rather than a single input. */
    position: relative;
    min-height: 9rem;
    overflow-wrap: anywhere;
    padding: 0.8rem;
    /* Room for the Paste button in the corner so the echo never runs under it. */
    padding-right: 5.2rem;
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    cursor: text;
    background: var(--bg-inset);
  }
  .paste-action {
    position: absolute;
    top: 0.5rem;
    right: 0.5rem;
    padding: 0.15rem 0.45rem;
    font-size: 0.72rem;
  }
  .type-capture.focused {
    border-style: solid;
    border-color: var(--accent);
  }
  .type-capture .caret {
    color: var(--accent);
    animation: caret-blink 1s steps(1) infinite;
  }
  @keyframes caret-blink { 50% { opacity: 0; } }
  /* The width mobile board 6.1 gives the remote. Fixed, because a remote is a
     physical object — it should not get wider just because the window did. */
  .remote-pad {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.9rem;
    flex: 0 0 340px;
    max-width: 340px;
  }
  .pad-caption {
    margin: -0.2rem 0 0;
    font-size: 0.76rem;
    color: var(--fg-muted);
    text-align: center;
  }
  /* A D-pad should look like one control, not four loose rectangles. The
     ring is a single disc; the four directions are transparent wedges laid
     over it, with OK as a raised centre. */
  .dpad {
    position: relative;
    width: 16rem;
    height: 16rem;
    border-radius: 50%;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    overflow: hidden;
  }
  .dpad .dir {
    position: absolute;
    inset: 0;
    display: flex;
    padding: 0.9rem;
    border: none;
    border-radius: 0;
    background: none;
    color: var(--fg-secondary);
  }
  .dpad .dir.up {
    clip-path: polygon(0 0, 100% 0, 50% 50%);
    align-items: flex-start;
    justify-content: center;
  }
  .dpad .dir.right {
    clip-path: polygon(100% 0, 100% 100%, 50% 50%);
    align-items: center;
    justify-content: flex-end;
  }
  .dpad .dir.down {
    clip-path: polygon(100% 100%, 0 100%, 50% 50%);
    align-items: flex-end;
    justify-content: center;
  }
  .dpad .dir.left {
    clip-path: polygon(0 100%, 0 0, 50% 50%);
    align-items: center;
    justify-content: flex-start;
  }
  .dpad .dir:hover {
    background: var(--bg-button-hover);
    color: var(--fg-primary);
  }
  .dpad .dir:active {
    background: var(--accent-surface);
    color: var(--accent);
  }
  /* Sits above the wedges and takes their clicks back in the middle. */
  .dpad .ok {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: 6.5rem;
    height: 6.5rem;
    border-radius: 50%;
    background: var(--bg-button);
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    color: var(--accent);
    font-weight: 700;
    font-size: 1.05rem;
  }
  .dpad .ok:hover {
    background: var(--accent-strong);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  /* One grid for every key row, so the columns line up down the stack
     instead of each row sizing itself. */
  .remote-keys {
    display: grid;
    gap: 0.4rem;
    width: 100%;
  }
  .remote-row {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0.4rem;
    width: 100%;
  }
  /* Play is the one you reach for, so it gets the extra width — as on 6.1. */
  .remote-row.transport-row {
    grid-template-columns: 1fr 1.3fr 1fr;
  }
  .remote-row.nav-row {
    margin-bottom: 0.2rem;
  }
  /* Destructive, so it carries the danger edge rather than a plain one. */
  .remote-row button.power {
    border-color: color-mix(in srgb, var(--danger) 30%, transparent);
    color: var(--danger);
  }
  .remote-row button.power:hover {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .dpad .ok,
  .remote-row button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.35rem;
  }
  .remote-row button {
    padding: 0.6rem 0.3rem;
    white-space: nowrap;
    border-radius: var(--radius-lg);
  }
  /* Pinned names wrap rather than clip: an app's name is the only label. */
  .shortcut-row {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.4rem;
    width: 100%;
  }
  .shortcut-row button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.35rem;
    max-width: 100%;
    padding: 0.5rem 0.8rem;
    border-radius: var(--radius-lg);
    overflow-wrap: break-word;
  }
  .apps-panel {
    max-width: 900px;
    margin: 1.5rem auto 0;
    padding-top: 1rem;
    border-top: 1px solid var(--border);
  }
  .apps-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem 0.8rem;
  }
  .apps-head h3 {
    margin: 0;
  }
  .apps-head-actions {
    display: flex;
    gap: 0.4rem;
    margin-left: auto;
  }
  .apps-head-actions button {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .apps-search {
    width: 100%;
    max-width: 420px;
    margin: 0.7rem 0 0.5rem;
  }
  .apps-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 420px;
    overflow-y: auto;
  }
  .app-item {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.3rem 0.8rem;
    padding: 0.45rem 0.2rem;
    border-bottom: 1px solid var(--border);
  }
  .app-text {
    display: flex;
    flex-direction: column;
    flex: 1 1 14rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .app-actions {
    display: flex;
    gap: 0.4rem;
    margin-left: auto;
  }
  .app-actions button {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }
  .apps-status:empty {
    margin: 0;
  }
</style>
