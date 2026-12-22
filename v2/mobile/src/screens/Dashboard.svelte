<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { remote2 } from "../lib/remote2.svelte";
  import { linkedAdb } from "../lib/remoteRoute";
  import { preferences } from "../lib/preferences.svelte";
  import { formatTemperature } from "../lib/healthPresentation";
  import { router } from "../lib/router.svelte";
  import { currentTarget, sameTv, targetState, type TvTarget } from "../lib/tvTarget";
  import { listSavedDevices, savedDeviceIsLiveConnection, savedDeviceKey } from "../lib/savedDevices";
  import type { Screen } from "../lib/router.svelte";
  import type { SavedDevice, ScreenshotResult } from "../lib/types";
  import BottomTabs from "../components/BottomTabs.svelte";
  import FindRemoteButton from "../components/FindRemoteButton.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import Toast from "../components/Toast.svelte";
  import SupportStatus from "../components/SupportStatus.svelte";
  import ErrorNotice from "../components/ErrorNotice.svelte";
  import ExportActions from "../components/ExportActions.svelte";
  import HelpSheet from "../components/HelpSheet.svelte";
  import { formatDeviceOsLabel } from "../../../shared/fire-os";

  let { onDisconnect, navigate }: {
    onDisconnect: () => void;
    navigate: (screen: Screen) => void;
  } = $props();

  let showDeviceMenu = $state(false);
  let busyAction = $state("");
  let rebootConfirm = $state(false);
  let disconnectConfirm = $state(false);
  let switchingKey = $state("");
  let savedTvs = $state<SavedDevice[]>([]);
  let screenshot = $state<ScreenshotResult | null>(null);

  let toastMessage = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(msg: string, type: "success" | "error" | "info" = "success") {
    toastMessage = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toastMessage = ""), 4000);
  }

  onMount(() => {
    savedTvs = listSavedDevices();
    session.checkLiveness();
  });

  $effect(() => {
    void session.serial;
    void session.generation;
    busyAction = "";
    screenshot = null;
  });

  // Stats belong to one connection, so load them whenever a connection goes
  // live: first visit, banner Retry, a recovery onto another TV. Loads that
  // are already cached or in flight return at once.
  $effect(() => {
    void session.generation;
    if (session.liveness !== "live" || !session.serial) return;
    untrack(() => {
      void session.loadHealth();
      void session.loadBloat();
    });
  });

  // Same rule as Devices: a saved row is hidden only when it is verifiably
  // the live connection, never because its address matches.
  const previousTvs = $derived(
    savedTvs.filter(
      (d) =>
        !session.connectedDevice ||
        !savedDeviceIsLiveConnection(
          d,
          savedTvs,
          session.host,
          session.connectPort,
          session.connectedDevice.properties?.serial_number,
        ),
    ),
  );

  function toggleDeviceMenu() {
    showDeviceMenu = !showDeviceMenu;
    if (showDeviceMenu) savedTvs = listSavedDevices();
  }

  const bloatKnown = $derived(
    session.bloatLoaded && !session.bloatLoading && !session.bloatError,
  );

  const ramFreeText = $derived(
    session.health?.ram?.free_mb != null
      ? `${(session.health.ram.free_mb / 1024).toFixed(1)} GB`
      : "—",
  );
  const storageUsedText = $derived(
    session.health?.storage?.used_percent != null
      ? `${session.health.storage.used_percent}%`
      : "—",
  );
  const tempText = $derived(
    session.health?.temperature_c != null
      ? formatTemperature(session.health.temperature_c, preferences.temperatureUnit, { whole: true, space: false })
      : "—",
  );

  function askDisconnect() {
    showDeviceMenu = false;
    disconnectConfirm = true;
  }

  function confirmDisconnect() {
    disconnectConfirm = false;
    onDisconnect();
  }

  let switchFailure = $state<{ title: string; error: unknown } | null>(null);

  async function switchDevice(device: SavedDevice) {
    // A screenshot or trim in flight belongs to this TV; finish it first.
    if (switchingKey || busyAction) return;
    showDeviceMenu = false;
    switchingKey = savedDeviceKey(device);
    switchFailure = null;
    try {
      const result = await session.connectSaved(device, undefined, { allowWake: true });
      if (result.ok) {
        savedTvs = listSavedDevices();
        const keepLiveLinkedRemote =
          remote2.target.kind === "remote2" &&
          remote2.live &&
          linkedAdb(
            remote2.target,
            {
              isConnected: session.isConnected,
              liveness: session.liveness,
              serial: session.serial,
              generation: session.generation,
              hardwareId: session.connectedDevice?.properties?.serial_number,
            },
            remote2.saved,
          );
        if (!keepLiveLinkedRemote) remote2.setTarget({ kind: "adb" });
        // The global identity-note toast in App.svelte owns showing a
        // mismatch; suppress only the now-misleading success toast here.
        if (!session.identityNote) {
          showToast(`Connected to ${session.deviceLabel}.`, "success");
        }
      } else {
        switchFailure = { title: `Couldn't connect to ${device.name}`, error: result.message || "Couldn't connect." };
      }
    } catch (error) {
      switchFailure = { title: `Couldn't connect to ${device.name}`, error };
    } finally {
      switchingKey = "";
    }
  }

  async function retryHealth() {
    await Promise.all([session.loadHealth(true), session.loadBloat(true)]);
  }

  async function retryBloat() {
    await session.loadBloat(true);
  }

  // Results from a connection that has since been replaced (a switch, a
  // reconnect) describe another TV or a dead socket; they are dropped.
  async function handleTrimCaches() {
    if (busyAction || !session.isConnected) return;
    busyAction = "trim_caches";
    const generation = session.generation;
    try {
      const result = await api.trimCaches(session.serial);
      if (generation !== session.generation) return;
      showToast(result.message || (result.ok ? "App caches cleared." : "Couldn't clear app caches."), result.ok ? "success" : "error");
      if (result.ok) {
        session.invalidateHealth();
        session.loadHealth(true);
      }
    } catch (e) {
      if (generation === session.generation) showToast(String(e), "error");
    } finally {
      if (generation === session.generation) busyAction = "";
    }
  }

  async function handleTrimMemory() {
    if (busyAction || !session.isConnected) return;
    busyAction = "trim_memory";
    const generation = session.generation;
    try {
      const result = await api.trimMemory(session.serial);
      if (generation !== session.generation) return;
      showToast(result.message || (result.ok ? "Background RAM trimmed." : "Couldn't trim background RAM."), result.ok ? "success" : "error");
      if (result.ok) {
        session.invalidateHealth();
        session.loadHealth(true);
      }
    } catch (e) {
      if (generation === session.generation) showToast(String(e), "error");
    } finally {
      if (generation === session.generation) busyAction = "";
    }
  }

  async function handleScreenshot() {
    if (busyAction) return;
    busyAction = "screenshot";
    const generation = session.generation;
    try {
      const shot = await api.takeScreenshot(session.serial);
      if (generation === session.generation) screenshot = shot;
    } catch (e) {
      if (generation === session.generation) showToast(String(e), "error");
    } finally {
      busyAction = "";
    }
  }

  // The reboot is bound to the connection the confirm was opened on.
  let rebootFor: TvTarget | null = null;
  function askReboot() {
    if (!session.isConnected) return;
    rebootFor = currentTarget();
    rebootConfirm = true;
  }

  async function doReboot() {
    rebootConfirm = false;
    const target = rebootFor;
    rebootFor = null;
    if (busyAction || !target) return;
    const state = targetState(target);
    if (state !== "current") {
      showToast(
        state === "reconnected"
          ? "The TV reconnected, so the reboot wasn't sent. Confirm Reboot again."
          : state === "offline"
            ? "The TV isn't responding. Nothing was sent."
            : "The TV connection changed. Nothing was sent.",
        "error",
      );
      return;
    }
    busyAction = "reboot";
    // A TV usually drops the socket as it goes down, so the reply can land
    // after a reconnect started. The result is always shown, naming the TV
    // once the session is on another one; only the disconnect that follows
    // is limited to the TV it was sent to.
    const named = (text: string) => (sameTv(target) ? text : `${target.label}: ${text}`);
    try {
      const r = await api.rebootDevice(target.serial, "normal");
      showToast(named(r.ok ? "Reboot command sent." : r.message || "Reboot failed."), r.ok ? "success" : "error");
      if (r.ok && (await session.finishReboot(target))) router.reset("onboarding");
    } catch (e) {
      showToast(named(String(e)), "error");
    } finally {
      busyAction = "";
    }
  }
  // Surfaced next to the address so the TV's OS version is visible without
  // opening Diagnostics. Empty when the TV hasn't reported it — never guessed.
  const osLabel = $derived(
    formatDeviceOsLabel(session.connectedDevice?.properties),
  );
</script>

<div class="screen">
  <div class="topline">
    <div class="device-menu-wrap">
      <button class="device-selector" onclick={toggleDeviceMenu}>
        <span
          class="d-dot"
          class:lost={session.liveness === "lost" || session.liveness === "idle"}
          class:pending={session.liveness === "reconnecting" || session.liveness === "connecting"}
        ></span>
        <div class="device-details">
          <span class="device-name">{session.deviceLabel}</span>
          <span class="mono device-ip">{session.host}{osLabel ? ` · ${osLabel}` : ""}</span>
        </div>
        <span class="msr">expand_more</span>
      </button>

      {#if showDeviceMenu}
        <button class="dropdown-backdrop" aria-label="Close menu" onclick={() => (showDeviceMenu = false)}></button>
        <div class="device-dropdown">
          {#if previousTvs.length > 0}
            <span class="dropdown-label">Previous TVs</span>
            {#each previousTvs as device (savedDeviceKey(device))}
              <button
                class="dropdown-item saved-tv"
                disabled={switchingKey !== "" || busyAction !== ""}
                onclick={() => switchDevice(device)}
              >
                <span class="msr">tv</span>
                <span class="dropdown-device-copy">
                  <span>{device.name}</span>
                  <span class="mono">{device.host}:{device.connectPort}</span>
                </span>
              </button>
            {/each}
            <span class="dropdown-divider"></span>
          {/if}
          <button class="dropdown-item" onclick={() => { showDeviceMenu = false; navigate("devices"); }}>
            <span class="msr">devices_other</span>Manage devices
          </button>
          <button class="dropdown-item danger" onclick={askDisconnect}>
            <span class="msr">power_settings_new</span>Disconnect
          </button>
        </div>
      {/if}
    </div>

    <div class="header-actions">
      <button class="iconbtn" onclick={() => navigate("more")} aria-label="More">
        <span class="msr">settings</span>
      </button>
      <FindRemoteButton />
    </div>
  </div>

  {#if switchFailure}
    <ErrorNotice
      error={switchFailure.error}
      title={switchFailure.title}
      action="Connect to TV"
      support={null}
      onDismiss={() => (switchFailure = null)}
    />
  {/if}

  {#if session.connectedDevice}
    <SupportStatus support={session.support} />
  {/if}

  {#if session.healthLoading && !session.health && !session.healthError}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Loading stats…</span>
    </div>
  {:else}
    <!-- Optimize call to action. Its count comes from the recommended-app
         read, not from health, so it stays usable when health fails. -->
    <div class="health-card">
      <div class="cta-top">
        <div class="review-count">
          <span class="mono count-value">{session.bloatLoading ? "…" : bloatKnown ? session.bloatCount : "—"}</span>
          <span class="count-label">Enabled</span>
        </div>

        <div class="health-details">
          <span class="health-title">Review apps</span>
          <span class="health-desc">
            {#if session.bloatLoading}
              Checking installed recommended apps…
            {:else if !bloatKnown}
              {session.bloatError || "App status unavailable."}
            {:else if session.bloatCount > 0}
              {session.bloatCount} of {session.bloatTotal} installed recommended apps are enabled.
            {:else if session.bloatTotal > 0}
              No recommended apps are enabled. You can still review optional apps.
            {:else}
              No apps from the recommended list are installed. You can still review optional apps.
            {/if}
          </span>
          {#if !session.bloatLoading && !bloatKnown}
            <button class="optimize-link" onclick={retryBloat}>
              Retry<span class="msr" aria-hidden="true">refresh</span>
            </button>
          {/if}
        </div>
      </div>

      <button class="cta-btn" onclick={() => navigate("optimize")}>
        <span class="msr" aria-hidden="true">auto_fix_high</span>
        <span class="cta-label">Review app choices</span>
        <span class="msr cta-arrow" aria-hidden="true">arrow_forward</span>
      </button>
    </div>

    {#if session.healthError}
      <div class="health-error">
        <ErrorNotice error={session.healthError} title="Couldn't read device health" action="Read device health" />
        <button class="rb-btn" onclick={retryHealth}>Retry</button>
      </div>
    {:else}
      <!-- One strip for the three readings; it opens Diagnostics. -->
      <button class="stats-strip" onclick={() => navigate("diagnostics")}>
        <span class="stat">
          <span class="mono stat-value">{ramFreeText}</span>
          <span class="stat-desc">RAM free</span>
        </span>
        <span class="stat">
          <span class="mono stat-value">{storageUsedText}</span>
          <span class="stat-desc">Storage used</span>
        </span>
        <span class="stat">
          <span class="mono stat-value">{tempText}</span>
          <span class="stat-desc">Temp</span>
        </span>
      </button>
    {/if}

    <span class="section-label">Tune</span>
    <div class="tune-grid">
      <button class="tune-tile" onclick={() => navigate("tweaks")}>
        <span class="tune-title"><span class="msr tune-icon" aria-hidden="true">tune</span>Tweaks</span>
        <span class="tune-desc">CEC, frame rate, audio, screensaver, DNS</span>
      </button>
      <button class="tune-tile" onclick={() => navigate("launcher")}>
        <span class="tune-title">
          <span class="msr tune-icon" aria-hidden="true">home</span>Launcher
          {#if !session.isPro}<span class="pro-marker">PRO</span>{/if}
        </span>
        <span class="tune-desc">Set a custom home screen</span>
      </button>
    </div>

    <!-- Quick Actions -->
    <div class="quick-actions-section">
      <span class="section-label">Quick actions</span>
      <div class="actions-grid">
        <button class="action-btn" disabled={busyAction !== "" || !session.isConnected} onclick={handleTrimCaches}>
          {#if busyAction === "trim_caches"}
            <span class="pdot blink"></span><span class="action-text">Clearing…</span>
          {:else}
            <span class="msr action-icon">cleaning_services</span><span class="action-text">Clear caches</span>
          {/if}
        </button>

        <button class="action-btn" disabled={busyAction !== "" || !session.isConnected} onclick={handleTrimMemory}>
          {#if busyAction === "trim_memory"}
            <span class="pdot blink"></span><span class="action-text">Trimming…</span>
          {:else}
            <span class="msr action-icon">sync_alt</span><span class="action-text">Trim RAM</span>
          {/if}
        </button>

        <button class="action-btn" disabled={busyAction !== ""} onclick={handleScreenshot}>
          {#if busyAction === "screenshot"}
            <span class="pdot blink"></span><span class="action-text">Capturing…</span>
          {:else}
            <span class="msr action-icon">screenshot_monitor</span><span class="action-text">Screenshot</span>
          {/if}
        </button>

        <button class="action-btn" disabled={busyAction !== "" || !session.isConnected} onclick={askReboot}>
          {#if busyAction === "reboot"}
            <span class="pdot blink"></span><span class="action-text">Rebooting…</span>
          {:else}
            <span class="msr action-icon">restart_alt</span><span class="action-text">Reboot</span>
          {/if}
        </button>
      </div>
    </div>

    <div class="bottom-help">
      <HelpSheet title="Re-enabling apps">
        <p>Apps your TV needs can't be disabled. Re-enable one app from Apps, or every disabled app with Emergency recovery in More. Both are always free.</p>
      </HelpSheet>
    </div>
  {/if}

  <ConfirmDialog
    open={rebootConfirm}
    icon="restart_alt"
    danger
    title="Reboot the TV?"
    message="The TV will restart and this connection will drop. You can reconnect once it's back."
    confirmLabel="Reboot"
    onConfirm={doReboot}
    onCancel={() => {
      rebootConfirm = false;
      rebootFor = null;
    }}
  />

  <ConfirmDialog
    open={disconnectConfirm}
    icon="power_settings_new"
    title="Disconnect from {session.deviceLabel}?"
    message="The app stops talking to this TV until you connect again. Nothing on the TV changes."
    confirmLabel="Disconnect"
    onConfirm={confirmDisconnect}
    onCancel={() => (disconnectConfirm = false)}
  />

  {#if screenshot}
    <div class="shot-sheet" role="dialog" aria-label="Screenshot">
      <div class="shot-head">
        <span class="shot-title">TV screenshot</span>
        <button class="iconbtn" aria-label="Close screenshot preview" onclick={() => (screenshot = null)}>
          <span class="msr">close</span>
        </button>
      </div>
      <img class="shot-img" src={`data:image/png;base64,${screenshot.base64}`} alt="Current TV screen" />
      <p class="shot-note mono">Private app location: {screenshot.path}</p>
      <p class="shot-note">Saved in ATV Optimizer's private storage on this phone, not in Gallery or Downloads.</p>
      <ExportActions path={screenshot.path} label="screenshot" />
      <HelpSheet title="About saving and sharing">
        <p>
          Save a copy opens Android's file picker. The copy goes only where you choose, and
          canceling saves nothing. Share opens Android's share sheet and lets the app you pick
          read a copy. Android doesn't tell ATV Optimizer whether that app finished.
        </p>
        <p>
          The copy is named tv-screenshot with the date and time, without the TV's address.
          Nothing leaves the phone unless you choose Save a copy or Share. A shared copy is
          cleared from the app's cache once it is an hour old, the next time you share or open
          the app.
        </p>
      </HelpSheet>
    </div>
  {/if}

  <Toast message={toastMessage} type={toastType} />

  <div class="spacer"></div>
  <BottomTabs active="dashboard" {navigate} />
</div>

<style>
  .topline {
    margin-bottom: 16px;
  }
  .header-actions {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  /* Device Menu & Selector */
  .device-menu-wrap {
    position: relative;
  }
  .device-selector {
    display: flex;
    align-items: center;
    gap: 10px;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 9px 14px 9px 11px;
    cursor: pointer;
    text-align: left;
    color: var(--text);
  }
  .device-selector:active {
    opacity: 0.9;
  }
  .d-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--teal);
    box-shadow: 0 0 8px var(--teal);
    flex-shrink: 0;
  }
  .d-dot.lost {
    background: var(--danger);
    box-shadow: 0 0 8px var(--danger);
  }
  .d-dot.pending {
    background: var(--accent);
    box-shadow: 0 0 8px var(--accent);
    animation: dot-pulse 1s ease-in-out infinite;
  }
  @keyframes dot-pulse {
    50% {
      opacity: 0.35;
    }
  }
  .device-details {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
  }
  .device-name {
    font-size: 14px;
    font-weight: 600;
  }
  .device-ip {
    font-size: 10px;
    color: var(--muted);
  }
  .device-selector .msr {
    font-size: 20px;
    color: var(--muted);
    margin-left: 2px;
  }
  .device-dropdown {
    position: absolute;
    top: 54px;
    left: 0;
    width: min(260px, 78vw);
    max-height: min(65vh, 520px);
    overflow-y: auto;
    background: var(--surface-2);
    border: 1px solid var(--line);
    border-radius: 12px;
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.5);
    z-index: 20;
  }
  .dropdown-backdrop {
    position: fixed;
    inset: 0;
    background: transparent;
    border: none;
    z-index: 15;
  }
  .shot-sheet {
    position: fixed;
    inset: 0;
    z-index: 300;
    background: var(--bg, #0b0d10);
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: calc(env(safe-area-inset-top) + 16px) 16px calc(env(safe-area-inset-bottom) + 16px);
    overflow-y: auto;
  }
  .shot-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .shot-title {
    font-size: 16px;
    font-weight: 700;
  }
  .shot-img {
    width: 100%;
    box-sizing: border-box;
    border-radius: 12px;
    border: 1px solid var(--line);
    background: #000;
  }
  .shot-note {
    margin: 0;
    font-size: .875rem;
    line-height: 1.5;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .dropdown-item {
    width: 100%;
    background: transparent;
    border: none;
    padding: 12px 16px;
    text-align: left;
    font-family: var(--sans);
    font-size: 14px;
    font-weight: 500;
    color: var(--text);
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .dropdown-item:active {
    background: rgba(255, 255, 255, 0.05);
  }
  .dropdown-item:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .dropdown-label {
    display: block;
    padding: 10px 16px 5px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .dropdown-device-copy {
    min-width: 0;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
  }
  .dropdown-device-copy > span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dropdown-device-copy .mono {
    color: var(--muted);
    font-size: 9px;
  }
  .dropdown-divider {
    display: block;
    height: 1px;
    background: var(--line);
  }
  .dropdown-item.danger,
  .dropdown-item.danger .msr {
    color: var(--danger);
  }


  /* Error card (health load failed) */
  .rb-btn {
    flex: none;
    background: var(--accent);
    color: var(--accent-ink);
    border: none;
    border-radius: 10px;
    padding: 8px 14px;
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 700;
    min-height: 36px;
  }
  .health-error {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 8px;
  }
  .health-error .rb-btn {
    align-self: flex-end;
    min-height: 44px;
  }

  /* Optimize CTA card */
  .health-card {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px;
    border-radius: 18px;
    background: linear-gradient(160deg, color-mix(in srgb, var(--accent) 10%, #141519), #141519);
    border: 1px solid color-mix(in srgb, var(--accent) 18%, transparent);
    margin-bottom: 8px;
  }
  /* At large text sizes the copy drops below the count instead of pushing
     the title out of the card. */
  .cta-top {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    align-items: center;
  }
  .review-count {
    width: 64px;
    min-height: 64px;
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    border-radius: 14px;
    background: color-mix(in srgb, var(--accent) 11%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent);
  }
  .count-value {
    font-size: 24px;
    font-weight: 600;
    color: var(--accent);
    line-height: 1;
  }
  .count-label {
    font-size: 9px;
    color: var(--muted);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    margin-top: 2px;
  }
  .health-details {
    flex: 1 1 150px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    overflow-wrap: break-word;
  }
  .health-title {
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .health-desc {
    font-size: 13px;
    color: var(--text-soft);
    line-height: 1.4;
  }
  .optimize-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent);
    background: transparent;
    border: none;
    cursor: pointer;
    padding: 0;
    text-align: left;
    margin-top: 2px;
    align-self: flex-start;
  }
  .optimize-link .msr {
    font-size: 15px;
  }
  .cta-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    min-height: 48px;
    padding: 0 16px;
    border: none;
    border-radius: 14px;
    background: var(--accent);
    color: var(--accent-ink);
    font-family: var(--sans);
    font-size: 15px;
    font-weight: 700;
    cursor: pointer;
    text-align: left;
  }
  .cta-btn:active {
    opacity: 0.9;
  }
  .cta-btn .msr {
    font-size: 20px;
  }
  .cta-label {
    flex: 1;
  }
  .pro-marker {
    padding: 2px 5px;
    border-radius: 5px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent);
    font-family: var(--mono);
    font-size: 8px;
    font-weight: 700;
    letter-spacing: 0.06em;
  }

  /* Tune tiles */
  .tune-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .tune-tile {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 12px;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
    cursor: pointer;
    text-align: left;
    font-family: var(--sans);
    color: var(--text);
  }
  .tune-tile:active {
    background: var(--surface-2);
  }
  .tune-icon {
    font-size: 18px;
    color: var(--accent);
  }
  .tune-title {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 14px;
    font-weight: 600;
  }
  .tune-desc {
    font-size: 11px;
    line-height: 1.35;
    color: var(--muted);
  }

  /* Device readings: one card, three cells split by hairlines. */
  .stats-strip {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    width: 100%;
    margin: 4px 0 0;
    padding: 0;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
    cursor: pointer;
    text-align: left;
    font-family: var(--sans);
    color: var(--text);
  }
  .stats-strip:active {
    background: var(--surface-2);
  }
  .stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 10px;
  }
  .stat + .stat {
    border-left: 1px solid var(--line);
  }
  .stat-value {
    font-size: 17px;
    font-weight: 600;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
  .stat-desc {
    font-size: 12px;
    line-height: 1.3;
    color: var(--muted);
  }

  /* Quick Actions */
  .quick-actions-section {
    display: flex;
    flex-direction: column;
  }
  .quick-actions-section .section-label {
    margin-bottom: 12px;
  }
  .actions-grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 10px;
  }
  .action-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-height: 60px;
    padding: 9px 6px;
    text-align: center;
    border-radius: 14px;
    background: var(--surface);
    border: 1px solid var(--line);
    cursor: pointer;
    font-family: var(--sans);
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
  }
  .action-btn:active {
    background: var(--surface-2);
  }
  .action-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
  .action-icon {
    font-size: 20px;
    color: var(--text-soft);
  }
  .action-text {
    font-size: 12px;
    font-weight: 600;
  }
  .bottom-help {
    display: flex;
    margin-top: 6px;
  }
</style>
