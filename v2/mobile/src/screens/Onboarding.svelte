<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { version as appVersion } from "../../src-tauri/tauri.conf.json";
  import { api } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { router, setLocalBack } from "../lib/router.svelte";
  import { setRemoteLaunchMode } from "../lib/launchMode";
  import { remote2 } from "../lib/remote2.svelte";
  import { phoneNetwork } from "../lib/phoneNetwork.svelte";
  import { tvMode } from "../lib/tvMode.svelte";
  import type { Remote2SavedTv } from "../lib/remote2Types";
  import {
    autoConnectEnabled,
    lastUsedLabel,
    listSavedDevices,
    savedDeviceKey,
    savedHostHasMultipleIdentities,
    shouldAutoDialSavedDevices,
  } from "../lib/savedDevices";
  import { approvalPromptMayExplain, connectFailureGuidance, isSavedTvIdentityFailure } from "../lib/connectFailure";
  import { normalizeHardwareId } from "../lib/identity";
  import { buildDiscoveryRows } from "../lib/discoveryRows";
  import type { DiscoveryRow } from "../lib/discoveryRows";
  import { deviceTypeLabel } from "../lib/types";
  import type { ConnectResult, Discovery, SavedDevice } from "../lib/types";
  import BrandMark from "../components/BrandMark.svelte";
  import ErrorNotice from "../components/ErrorNotice.svelte";
  import HelpSheet from "../components/HelpSheet.svelte";
  import BrandSetupGuide from "../components/BrandSetupGuide.svelte";
  import SupportReports from "../components/SupportReports.svelte";
  import SupportStatus from "../components/SupportStatus.svelte";
  import TelemetryNotice from "../components/TelemetryNotice.svelte";
  import CellularOnlyNotice from "../components/CellularOnlyNotice.svelte";
  import PaywallSheet from "../components/PaywallSheet.svelte";

  let {
    intent = "launch",
    onConnected,
    onCancel,
  }: {
    /// "launch": app start — may auto-dial the single saved TV. "add": pushed
    /// from Devices to add another TV — never dials anything unasked.
    intent?: "launch" | "add";
    onConnected: () => void;
    onCancel?: () => void;
  } = $props();

  type Step = "reconnect" | "scan" | "pair" | "connecting" | "connected";
  let step = $state<Step>("scan");

  // Saved TVs. On launch the user picks one; with exactly one saved TV (and no
  // deliberate disconnect last time) we dial it for them, but always name it
  // on screen and offer Cancel. With several we never guess.
  let savedDevices = $state<SavedDevice[]>([]);
  let reconnectError = $state("");
  let approval = $state<ConnectResult["approval"]>();
  let autoDial = $state(false);
  let reconnectErrorKey = $state("");
  let connectingKey = $state("");
  let connectingName = $state("");
  // The generation of the connect this screen started and is still waiting
  // on, or 0. Only that attempt may be canceled from here: canceling by
  // "whatever is current" would drop a TV the user is already connected to.
  let pendingConnectGeneration = 0;
  let connectionAttempt = 0;
  const primarySaved = $derived(savedDevices[0] ?? null);

  // Buy Pro and Restore purchases need Google Play, not a TV, so they are
  // reachable before the first pairing and after a saved TV doesn't answer.
  let paywallOpen = $state(false);

  onMount(() => {
    void phoneNetwork.refresh();
    void remote2.load();
    savedDevices = listSavedDevices();
    if (intent !== "launch" || savedDevices.length === 0) return;
    step = "reconnect";
    if (shouldAutoDialSavedDevices(savedDevices, autoConnectEnabled())) {
      attemptReconnect(savedDevices[0], "automatic");
    }
  });

  async function openRemoteQuick() {
    cancelReconnect();
    cancelSelfConnect();
    const list = remote2.saved.length ? remote2.saved : await remote2.load();
    if (list.length > 0) {
      const first = list[0];
      setRemoteLaunchMode(first.id, first.name, true);
      router.reset("remote");
      void remote2.activate(first.id);
    } else {
      router.push("remotesetup");
    }
  }

  function openSavedRemote(tv: Remote2SavedTv) {
    cancelReconnect();
    setRemoteLaunchMode(tv.id, tv.name, true);
    router.reset("remote");
    void remote2.activate(tv.id);
  }

  async function attemptReconnect(d: SavedDevice, mode: "automatic" | "manual") {
    if (connectingKey) return;
    cancelSelfConnect();
    cancelPendingConnect();
    const attempt = ++connectionAttempt;
    reconnectError = "";
    approval = undefined;
    autoDial = mode === "automatic";
    reconnectErrorKey = "";
    connectingKey = savedDeviceKey(d);
    connectingName = d.name;
    try {
      const r = await session.connectSaved(
        d,
        (generation) => (pendingConnectGeneration = generation),
        autoDial ? { recovery: true } : { allowWake: true },
      );
      // Cancelled attempts resolve later; ignore them.
      if (attempt !== connectionAttempt) return;
      if (r.ok) {
        savedDevices = listSavedDevices();
        // Retire the pending marker before navigation unmounts this screen so
        // onDestroy does not cancel the connection we just established.
        pendingConnectGeneration = 0;
        connectingKey = "";
        onConnected();
      } else {
        reconnectError = r.message || "Couldn't reach that TV.";
        approval = r.approval;
        reconnectErrorKey = savedDeviceKey(d);
      }
    } catch (e) {
      if (attempt !== connectionAttempt) return;
      reconnectError = String(e);
      reconnectErrorKey = savedDeviceKey(d);
    } finally {
      if (attempt === connectionAttempt) {
        pendingConnectGeneration = 0;
        connectingKey = "";
      }
    }
  }

  /// Cancel the connect this screen is waiting on, if any. The user ended
  /// it, so nothing here is a failure: a failed cancel is already in the
  /// debug log via api.ts, and the session's generation guard ignores the
  /// abandoned connect if it lands anyway.
  function cancelPendingConnect() {
    const generation = pendingConnectGeneration;
    pendingConnectGeneration = 0;
    if (generation) void session.cancelConnect(generation).catch(() => {});
  }

  function cancelReconnect() {
    ++connectionAttempt;
    cancelPendingConnect();
    selfBusy = false;
    connectingKey = "";
    connectingName = "";
    reconnectError = "";
    reconnectErrorKey = "";
  }

  function goScan() {
    if (connectingKey) cancelReconnect();
    reconnectError = "";
    reconnectErrorKey = "";
    step = "scan";
  }

  // Connection target + inputs
  let host = $state("");
  let pairPort = $state(0);
  let connectPort = $state(5555);
  let manualHost = $state("");
  let manualPairPort = $state<number | undefined>();
  let manualConnectPort = $state<number | undefined>();
  let code = $state("");

  let busy = $state(false);
  let error = $state("");
  let discoveries = $state<Discovery[]>([]);
  let scanned = $state(false);
  let manual = $state(false);
  let needsPairing = $state(false);
  let pairedHost = $state("");
  const pairingSucceeded = $derived(pairedHost !== "" && pairedHost === host.trim());
  const manualPaired = $derived(pairedHost !== "" && pairedHost === manualHost.trim());
  const pairedDirections = "Paired. Scan for the TV or enter the connection port shown on its Wireless debugging screen.";
  let expectedId: string | undefined;
  let connectAfterPair = $state<number | null>(null);
  let notice = $state("");
  let scanGeneration = 0;

  let selfPort = $state(5555);
  let selfBusy = $state(false);
  let selfError = $state("");

  function cancelSelfConnect() {
    if (!selfBusy) return;
    ++connectionAttempt;
    cancelPendingConnect();
    selfBusy = false;
    selfError = "";
  }

  async function connectThisTv() {
    if (selfBusy || busy) return;
    if (!tvMode.selfAdbSupported) {
      selfError = tvMode.selfAdbNote;
      return;
    }
    const port = Number(selfPort);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      selfError = "Enter a valid local ADB port (1–65535), such as 5555.";
      return;
    }
    const attempt = ++connectionAttempt;
    selfBusy = true;
    selfError = "";
    try {
      const r = await session.connectSelf(port, (gen) => (pendingConnectGeneration = gen));
      if (attempt !== connectionAttempt) return;
      if (r.ok) {
        pendingConnectGeneration = 0;
        savedDevices = listSavedDevices();
        onConnected();
      } else {
        selfError = r.message || "Couldn't connect to local adbd on 127.0.0.1.";
      }
    } catch (e) {
      if (attempt === connectionAttempt) selfError = String(e);
    } finally {
      if (attempt === connectionAttempt) {
        pendingConnectGeneration = 0;
        selfBusy = false;
      }
    }
  }

  const codeReady = $derived(code.length === 6);
  const validPort = (port: number | undefined) => port !== undefined && Number.isInteger(port) && port > 0 && port <= 65535;
  const manualPortValid = $derived(manualConnectPort === undefined || validPort(manualConnectPort));

  const found = $derived(buildDiscoveryRows(discoveries, savedDevices, {
    connected: session.isConnected,
    host: session.host,
    connectPort: session.connectPort,
    hardwareId: session.connectedDevice?.properties?.serial_number,
  }));

  // This screen is reached to find a TV the phone has not used yet, so the
  // unrecognized ones lead and the familiar ones sit underneath.
  const newRows = $derived(found.filter((row) => row.status === "found"));
  const knownRows = $derived(found.filter((row) => row.status !== "found"));
  const newLabel = $derived(
    newRows.length === 1 ? "1 new device" : `${newRows.length} new devices`,
  );

  /// The single connect port a row offers when there is no choice to make.
  /// Those rows become one tap target with a forward arrow; rows that offer a
  /// connect/pair choice or several ports keep explicit buttons.
  function soloConnectPort(row: DiscoveryRow): number | null {
    if (row.source !== "discovery") return null;
    if (row.status === "connected") return null;
    if (row.pairingPorts.length > 0) return null;
    return row.connectPorts.length === 1 ? row.connectPorts[0] : null;
  }

  async function scan() {
    const generation = ++scanGeneration;
    void phoneNetwork.refresh();
    error = "";
    notice = pairingSucceeded ? pairedDirections : "";
    busy = true;
    try {
      const result = await api.wirelessDiscover();
      if (generation !== scanGeneration) return;
      discoveries = result.devices;
      scanned = true;
    } catch (e) {
      if (generation === scanGeneration) error = String(e);
    } finally {
      if (generation === scanGeneration) busy = false;
    }
  }

  function leaveScan() {
    ++scanGeneration;
    busy = false;
    cancelSelfConnect();
  }

  function selectedName(row: DiscoveryRow): string {
    if (row.advertisedName) return `${row.advertisedName} (advertised; saved as ${row.name})`;
    return row.name === "Name unavailable" ? "" : row.name;
  }

  function connectFound(row: DiscoveryRow, advertisedPort: number) {
    leaveScan();
    error = "";
    notice = "";
    host = row.host;
    connectingName = selectedName(row);
    connectPort = advertisedPort;
    connectAfterPair = null;
    needsPairing = false;
    expectedId = normalizeHardwareId(row.savedTarget?.hardwareId);
    startConnect();
  }

  function pairFound(row: DiscoveryRow, advertisedPort: number) {
    leaveScan();
    error = "";
    notice = "";
    host = row.host;
    connectingName = selectedName(row);
    pairPort = advertisedPort;
    connectAfterPair = row.connectPorts.length === 1 ? row.connectPorts[0] : null;
    if (connectAfterPair !== null) connectPort = connectAfterPair;
    code = "";
    needsPairing = true;
    pairedHost = "";
    expectedId = normalizeHardwareId(row.savedTarget?.hardwareId);
    step = "pair";
  }

  function retrySaved(row: DiscoveryRow) {
    if (!row.savedTarget) return;
    leaveScan();
    step = "reconnect";
    attemptReconnect(row.savedTarget, "manual");
  }

  function openDashboard() {
    leaveScan();
    onConnected();
  }

  function endpointLabel(row: DiscoveryRow): string {
    const endpoints: string[] = [];
    if (row.connectPorts.length > 0) {
      endpoints.push(`connect ${row.connectPorts.map((port) => `:${port}`).join(", ")}`);
    }
    if (row.pairingPorts.length > 0) {
      endpoints.push(`pair ${row.pairingPorts.map((port) => `:${port}`).join(", ")}`);
    }
    return [row.host, ...endpoints].join(" · ");
  }

  function setManualHost(next: string) {
    if (manualHost.trim() !== next.trim()) {
      manualPairPort = undefined;
      manualConnectPort = undefined;
    }
    manualHost = next;
  }

  function manualPair() {
    if (!manualHost.trim() || !validPort(manualPairPort) || !manualPortValid) return;
    leaveScan();
    error = "";
    notice = "";
    connectingName = "";
    code = "";
    host = manualHost;
    pairPort = Number(manualPairPort);
    connectAfterPair = manualConnectPort ?? null;
    needsPairing = true;
    pairedHost = "";
    expectedId = undefined;
    step = "pair";
  }

  function manualConnect() {
    if (!manualHost.trim() || !manualPortValid || (manualPaired && manualConnectPort === undefined)) return;
    leaveScan();
    error = "";
    notice = "";
    connectingName = "";
    connectAfterPair = null;
    needsPairing = false;
    host = manualHost;
    connectPort = manualConnectPort ?? 5555;
    expectedId = undefined;
    startConnect();
  }

  function onCodeInput(e: Event) {
    const el = e.currentTarget as HTMLInputElement;
    code = el.value.replace(/\D/g, "").slice(0, 6);
  }

  async function startConnect() {
    cancelSelfConnect();
    cancelPendingConnect();
    const attempt = ++connectionAttempt;
    error = "";
    notice = "";
    step = "connecting";
    busy = true;
    let pairing = needsPairing;
    try {
      if (needsPairing) {
        const paired = await session.pair(host.trim(), Number(pairPort), code);
        if (attempt !== connectionAttempt) return;
        // A pairing code is good for one try, right or wrong.
        code = "";
        if (!paired.ok) {
          error = paired.message;
          step = "pair";
          return;
        }
        needsPairing = false;
        pairedHost = host.trim();
        setManualHost(pairedHost);
        pairing = false;
        if (connectAfterPair === null) {
          notice = pairedDirections;
          discoveries = [];
          scanned = false;
          manual = false;
          step = "scan";
          return;
        }
        connectPort = connectAfterPair;
      }
      const result = await session.connect(host, Number(connectPort), (generation) => (pendingConnectGeneration = generation), expectedId);
      if (attempt !== connectionAttempt) return;
      if (!result.ok) {
        error = result.message;
        return;
      }
      savedDevices = listSavedDevices();
      step = "connected";
    } catch (e) {
      if (attempt !== connectionAttempt) return;
      error = String(e);
      if (pairing) {
        code = "";
        step = "pair";
      }
    } finally {
      if (attempt === connectionAttempt) {
        busy = false;
        pendingConnectGeneration = 0;
      }
    }
  }

  /// Stop waiting on a pairing or connect. A pairing already sent to the TV
  /// can't be recalled, so its result is ignored and a new code is needed.
  function cancelConnecting() {
    ++connectionAttempt;
    cancelPendingConnect();
    busy = false;
    selfBusy = false;
    error = "";
    code = "";
    step = needsPairing ? "pair" : "scan";
  }

  // Back steps back inside this screen while there is somewhere to go, so a
  // first-launch Back during pairing or the approval wait doesn't close the app.
  $effect(() => {
    const handler =
      step === "pair" ? backToScan
      : step === "connecting" ? (error ? backToScan : cancelConnecting)
      : step === "reconnect" && connectingKey ? cancelReconnect
      : step === "scan" && selfBusy ? cancelSelfConnect
      : null;
    untrack(() => setLocalBack(handler));
  });

  onDestroy(() => {
    ++scanGeneration;
    ++connectionAttempt;
    setLocalBack(null);
    cancelPendingConnect();
  });

  function backToScan() {
    ++connectionAttempt;
    cancelPendingConnect();
    busy = false;
    selfBusy = false;
    error = "";
    notice = pairingSucceeded ? pairedDirections : "";
    code = "";
    connectAfterPair = null;
    needsPairing = false;
    connectingName = "";
    step = "scan";
  }

  const connName = $derived(session.deviceLabel);
  const connectionTargetLabel = $derived(connectingName
    ? `${connectingName} (${host || session.host})`
    : host || session.host);
</script>

<div class="screen">
  <TelemetryNotice inline />
  {#if step === "reconnect"}
    <div class="topline">
      <div class="brand">
        <BrandMark size={30} />
        <span class="wordmark">ATV&nbsp;Optimizer</span>
      </div>
      <div class="topline-right">
        <button
          class="iconbtn"
          aria-label="Open remote"
          title="Open remote"
          onclick={openRemoteQuick}
        >
          <span class="msr">settings_remote</span>
        </button>
        <span class="statuspill" class:live={connectingKey !== ""}>
          <span class="pdot" class:blink={connectingKey !== ""}></span>{connectingKey ? "Connecting" : "Ready"}
        </span>
      </div>
    </div>

    <p class="eyebrow">Welcome back</p>
    <h1>
      {#if reconnectError}
        Couldn't reconnect
      {:else if connectingKey}
        Connecting to {connectingName}…
      {:else}
        Which TV?
      {/if}
    </h1>
    {#if !approval && !isSavedTvIdentityFailure(reconnectError)}
      <p class="lede">
        {#if reconnectError}
          <span class="soft">{connectingName || "That TV"}</span> isn't reachable right now.
        {:else if connectingKey}
          {savedDevices.length === 1
            ? "Reconnecting to your only saved TV. No code needed. Cancel to choose a different one."
            : "Connecting only to the saved entry you selected."}
        {:else}
          Nothing connects until you choose.
        {/if}
      </p>
    {/if}
    <CellularOnlyNotice />

    <div class="devices">
      {#each savedDevices as d, i (savedDeviceKey(d))}
        <button
          class="device"
          class:dialing={connectingKey === savedDeviceKey(d)}
          onclick={() => attemptReconnect(d, "manual")}
          disabled={connectingKey !== ""}
        >
          <span class="device-icon"><span class="msr">{d.deviceType === "shield" ? "cast" : "tv"}</span></span>
          <span class="device-body">
            <span class="device-name">{d.name}</span>
            <span class="mono device-addr">{d.host}:{d.connectPort} · {deviceTypeLabel(d.deviceType)} · {lastUsedLabel(d.lastUsed)}</span>
            {#if connectingKey === savedDeviceKey(d)}
              <span class="device-tag">Connecting…</span>
            {:else if reconnectError && reconnectErrorKey === savedDeviceKey(d)}
              <span class="device-tag warn">Couldn't reconnect</span>
            {:else if savedHostHasMultipleIdentities(savedDevices, d.host)}
              <span class="device-tag">Another saved TV shares this address</span>
            {:else if i === 0 && savedDevices.length > 1}
              <span class="device-tag">Last used</span>
            {/if}
          </span>
          {#if connectingKey !== savedDeviceKey(d)}<span class="msr device-go">arrow_forward</span>{/if}
        </button>
      {/each}
    </div>

    {#if reconnectError}
      {#if !autoDial && approvalPromptMayExplain(reconnectError)}
        <div class="callout accent" role="status">
          <span class="msr">tv_gen</span>
          <span>
            If the TV shows <span class="soft">"Allow debugging?"</span>, check
            <span class="soft">Always allow from this computer</span>, select
            <span class="soft">Allow</span>, and retry.
          </span>
        </div>
      {/if}
      <ErrorNotice
        error={reconnectError}
        guidance={approval === "required" ? "Tap the saved TV to request access, then choose Allow on the TV." : connectFailureGuidance(reconnectError)}
        action="Reconnect to a saved TV"
        support={null}
      />
    {/if}

    {#if remote2.saved.length > 0}
      <p class="section-label">Remotes</p>
      <div class="devices">
        {#each remote2.saved as tv (tv.id)}
          <button class="device" onclick={() => openSavedRemote(tv)}>
            <span class="device-icon"><span class="msr">settings_remote</span></span>
            <span class="device-body">
              <span class="device-name">{tv.name}</span>
              <span class="mono device-addr">{tv.lastHost} · {lastUsedLabel(tv.lastUsed)}</span>
              <span class="device-tag">Remote</span>
            </span>
            <span class="msr device-go">arrow_forward</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="spacer"></div>

    {#if connectingKey}
      <button class="ghost cancel" onclick={cancelReconnect}>Cancel</button>
    {/if}
    <button class="ghost-link" onclick={goScan}>Scan for a different TV</button>
    <div class="remote-entry">
      <button class="ghost small remote-entry-btn" onclick={openRemoteQuick}>
        <span class="msr">settings_remote</span>
        <span>
          <span class="remote-entry-title">Use as a remote</span>
          <span class="remote-entry-sub">No Developer options needed</span>
        </span>
      </button>
      <HelpSheet title="What works without ADB">
        <p class="card-desc">
          Navigation, playback, volume, app links, wake, power and typing work over Wi-Fi through
          Android TV Remote v2. The app list, screen view, debloating and tweaks still need ADB.
        </p>
      </HelpSheet>
    </div>
  {:else if step === "scan"}
    <div class="topline">
      <div class="brand">
        {#if intent === "add" && onCancel}
          <button class="iconbtn" aria-label="Back" onclick={onCancel}>
            <span class="msr">arrow_back</span>
          </button>
        {:else}
          <BrandMark size={30} />
        {/if}
        <span class="wordmark">{intent === "add" ? "Add a TV" : "ATV\u00a0Optimizer"}</span>
      </div>
      <div class="topline-right">
        <button
          class="iconbtn"
          aria-label="Open remote"
          title="Open remote"
          onclick={openRemoteQuick}
        >
          <span class="msr">settings_remote</span>
        </button>
        <span class="statuspill" class:live={busy}>
          <span class="pdot" class:blink={busy}></span>{busy ? "Scanning" : "Ready"}
        </span>
      </div>
    </div>

    <p class="eyebrow">Step 1 of 2</p>
    <h1>Find your TV</h1>
    <p class="lede">
      On the TV, turn on debugging in <span class="soft">Developer options</span>, then scan.
    </p>
    <HelpSheet title="How to turn on debugging">
      <BrandSetupGuide />
    </HelpSheet>
    <CellularOnlyNotice />

    {#if tvMode.active}
      <div class="self-adb-card" role="region" aria-label="Local on-TV connection">
        <div class="self-adb-head">
          <span class="msr" aria-hidden="true">tv</span>
          <div class="self-adb-copy">
            <span class="self-adb-title">This TV (local ADB)</span>
            <span class="mono self-adb-addr">{tvMode.selfAdbHost}:{selfPort || tvMode.selfAdbDefaultPort}</span>
          </div>
        </div>
        {#if tvMode.selfAdbSupported}
          <p class="self-adb-note">{tvMode.selfAdbNote}</p>
          <div class="self-adb-controls">
            <label class="self-adb-port-label">
              <span>Port</span>
              <input
                type="number"
                min="1"
                max="65535"
                inputmode="numeric"
                class="self-adb-port"
                aria-label="Local ADB port"
                bind:value={selfPort}
                disabled={selfBusy}
              />
            </label>
            <button
              type="button"
              class="primary small"
              onclick={connectThisTv}
              disabled={selfBusy || busy}
            >
              <span class="msr" aria-hidden="true">bolt</span>
              {selfBusy ? "Connecting to this TV…" : "Connect to this TV"}
            </button>
          </div>
        {:else}
          <p class="error" role="alert">{tvMode.selfAdbNote}</p>
        {/if}
        {#if selfError && tvMode.selfAdbSupported}
          <p class="error" role="alert">{selfError}</p>
        {/if}
      </div>
    {/if}

    <div class="radar" class:compact={scanned} aria-hidden="true">
      <span class="ring"></span>
      <span class="ring ring2"></span>
      <span class="radar-core"><span class="msr">tv_gen</span></span>
    </div>

    {#if scanned && found.length}
      {#snippet deviceBody(row: DiscoveryRow)}
        <span class="device-icon"><span class="msr">cast</span></span>
        <span class="device-body">
          <span class="device-name">{row.advertisedName ?? row.name}</span>
          {#if row.advertisedName}
            <span class="device-advertised">Advertised · saved as {row.name}</span>
          {/if}
          <span class="mono device-addr">{endpointLabel(row)}</span>
          {#if row.status === "connected"}
            <span class="device-tag">Connected on :{session.connectPort}</span>
          {:else if row.status === "saved-verified"}
            <span class="device-tag">
              {row.savedTarget ? `Last used ${lastUsedLabel(row.savedTarget.lastUsed)}` : "Used before"}
            </span>
          {:else if row.status === "saved-address"}
            <span class="device-tag">You have used this address before</span>
          {:else if row.status === "saved-other-port"}
            <span class="device-tag">Answered on a different port</span>
          {:else if row.status === "saved-missing"}
            <span class="device-tag">Didn't respond to this scan</span>
          {/if}
        </span>
      {/snippet}

      {#snippet deviceRow(row: DiscoveryRow)}
        {@const solo = soloConnectPort(row)}
        {#if solo !== null}
          <button class="device" onclick={() => connectFound(row, solo)}>
            {@render deviceBody(row)}
            <span class="msr device-go">arrow_forward</span>
          </button>
        {:else}
          <div class="device choices">
            {@render deviceBody(row)}
            <div class="manual-actions">
              {#if row.status === "connected"}
                <button class="primary small" onclick={openDashboard}>Open dashboard</button>
              {:else if row.source === "saved"}
                <button class="ghost small" onclick={() => retrySaved(row)}>Retry connection</button>
              {/if}
              {#if row.source === "discovery"}
                {#each row.connectPorts as port (`connect:${row.key}:${port}`)}
                  {#if row.status !== "connected" || port !== session.connectPort}
                    <button class="primary small" onclick={() => connectFound(row, port)}>
                      {row.status === "connected" || row.connectPorts.length > 1 ? `Connect :${port}` : "Connect"}
                    </button>
                  {/if}
                {/each}
                {#each row.pairingPorts as port (`pair:${row.key}:${port}`)}
                  <button class="ghost small" onclick={() => pairFound(row, port)}>
                    {row.status === "connected" || row.pairingPorts.length > 1 ? `Pair :${port}` : "Pair with code"}
                  </button>
                {/each}
              {/if}
            </div>
          </div>
        {/if}
      {/snippet}

      {#if newRows.length}
        <p class="section-label">{newLabel}</p>
        <div class="devices">
          {#each newRows as row (row.key)}{@render deviceRow(row)}{/each}
        </div>
      {/if}
      {#if knownRows.length}
        <p class="section-label">Already saved</p>
        <div class="devices">
          {#each knownRows as row (row.key)}{@render deviceRow(row)}{/each}
        </div>
      {/if}

    {:else if scanned}
      <p class="section-label">No TVs found</p>
      <details class="help-disclosure" open>
        <summary>Connection help</summary>
        <ul class="help-list">
          <li>Keep your phone and TV on the same Wi-Fi network, and keep the TV awake.</li>
          <li>
            Shield and older TVs use <span class="soft">Network debugging</span>, which may not show up here.
            Choose <span class="soft">Enter IP address manually</span> and connect on port 5555.
          </li>
          <li>
            Android 11 or later: on the TV, open <span class="soft">Wireless debugging › Pair device with
              pairing code</span>, then scan again or enter the IP address and port it shows.
          </li>
        </ul>
      </details>
    {/if}

    {#if notice}<p class="lede empty" role="status">{notice}</p>{/if}
    {#if error}<ErrorNotice {error} title="Scan failed" action="Scan for TVs" support={null} />{/if}

    <div class="spacer"></div>

    {#if intent === "launch" && savedDevices.length > 0}
      <button class="ghost-link" onclick={() => { leaveScan(); error = ""; notice = ""; step = "reconnect"; }}>
        Back to saved TVs
      </button>
    {/if}
    <button class="primary" disabled={busy} onclick={scan}>
      <span class="msr">wifi_tethering</span>{scanned ? "Scan again" : "Scan network"}
    </button>
    <div class="remote-entry">
      <button class="ghost small remote-entry-btn" onclick={openRemoteQuick}>
        <span class="msr">settings_remote</span>
        <span>
          <span class="remote-entry-title">Use as a remote</span>
          <span class="remote-entry-sub">No Developer options needed</span>
        </span>
      </button>
      <HelpSheet title="What works without ADB">
        <p class="card-desc">
          Navigation, playback, volume, app links, wake, power and typing work over Wi-Fi through
          Android TV Remote v2. The app list, screen view, debloating and tweaks still need ADB.
        </p>
      </HelpSheet>
    </div>
    <button class="ghost-link" onclick={() => (manual = !manual)}>
      {manual ? "Hide manual entry" : "Enter IP address manually"}
    </button>

    {#if manual}
      <div class="manual">
        <label>
          TV IP address
          <input class="mono" value={manualHost} oninput={(event) => setManualHost(event.currentTarget.value)} placeholder="192.168.1.42" inputmode="decimal" autocomplete="off" autocapitalize="off" spellcheck="false" />
        </label>
        <div class="grid2">
          <label>
            Pairing port
            <input class="mono" bind:value={manualPairPort} placeholder="Shown on TV" type="number" min="1" max="65535" />
          </label>
          <label>
            Connection port (optional for pairing)
            <input class="mono" bind:value={manualConnectPort} placeholder={manualPaired ? "Shown on TV" : "5555 for Network debugging"} type="number" min="1" max="65535" />
          </label>
        </div>
        <div class="manual-actions">
          <button class="primary small" disabled={!manualHost.trim() || !validPort(manualPairPort) || !manualPortValid} onclick={manualPair}>Pair with code</button>
          <button class="ghost small" disabled={!manualHost.trim() || !manualPortValid || (manualPaired && manualConnectPort === undefined)} onclick={manualConnect}>Connect (no code)</button>
        </div>
      </div>
    {/if}
  {:else if step === "pair"}
    <div class="pairhead">
      <button class="iconbtn" aria-label="Back" onclick={backToScan}>
        <span class="msr">arrow_back</span>
      </button>
      <span class="mono target">{host}</span>
    </div>

    <p class="eyebrow">Step 2 of 2</p>
    <h1>Enter pairing code</h1>
    <CellularOnlyNotice />
    <div class="callout accent" role="status">
      <span class="msr">info</span>
      <span>
        If code pairing fails, turn on
        <span class="soft">Network debugging</span> (Developer options) on the TV and use
        <span class="soft">Connect (no code)</span> instead. Shield TVs never need a code.
      </span>
    </div>

    <div class="code-row">
      <input
        class="code-input"
        value={code}
        oninput={onCodeInput}
        inputmode="numeric"
        maxlength="6"
        autocomplete="one-time-code"
        aria-label="6-digit pairing code"
      />
      {#each Array(6) as _, i (i)}
        <div class="digit" class:active={i === code.length && code.length < 6}>
          {#if code[i]}
            <span class="mono">{code[i]}</span>
          {:else if i === code.length}
            <span class="caret"></span>
          {/if}
        </div>
      {/each}
    </div>

    <div class="callout teal">
      <span class="msr">lock</span>
      <span>The pairing key stays on your phone and is never sent anywhere.</span>
    </div>

    {#if error}<ErrorNotice {error} title="Pairing failed" action="Pair with code" support={null} />{/if}

    <div class="spacer"></div>

    <button class="primary" disabled={!codeReady || busy} onclick={startConnect}>
      {connectAfterPair === null ? "Pair with code" : "Pair & connect"}
    </button>
  {:else if step === "connecting"}
    <div class="center">
      <div class="radar" aria-hidden="true">
        <span class="ring"></span>
        <span class="ring ring2"></span>
        <span class="radar-core"><span class="msr">cast</span></span>
      </div>

      <div class="connect-copy">
        <h1>{error ? "Couldn't connect" : "Connecting…"}</h1>
        {#if pairingSucceeded && error}<p class="lede">Paired. Check the connection port shown on the TV.</p>{/if}
        <p class="lede">
          {#if error}
            The connection to <span class="soft">{connectionTargetLabel}</span> didn't complete.
          {:else}
            Reaching <span class="soft">{connectionTargetLabel}</span>
          {/if}
        </p>
        {#if !error}
          <span class="handshake">
            <span class="hdot blink"></span>{needsPairing ? "Pairing…" : "Connecting…"}
          </span>
        {/if}
      </div>
      <CellularOnlyNotice />

      {#if error}
        {#if approvalPromptMayExplain(error)}
          <div class="callout accent" role="status">
            <span class="msr">tv_gen</span>
            <span>
              Try again, then look at the TV for <span class="soft">"Allow debugging?"</span>.
              Check <span class="soft">Always allow from this computer</span> and select
              <span class="soft">Allow</span> within 30 seconds.
            </span>
          </div>
        {/if}
        <ErrorNotice {error} guidance={connectFailureGuidance(error)} action="Connect to TV" support={null} />
      {:else}
        <div class="callout accent">
          <span class="msr">tv_gen</span>
          <span>
            Look at your TV. If <span class="soft">"Allow debugging?"</span> appears, check
            <span class="soft">Always allow from this computer</span>, then select
            <span class="soft">Allow</span>, so the TV doesn't ask again next time.
          </span>
        </div>
      {/if}
    </div>

    <div class="spacer"></div>

    {#if error}
      <button class="primary" disabled={busy} onclick={startConnect}>Try again</button>
      <button class="ghost-link" onclick={backToScan}>Back to scan</button>
    {:else}
      <button class="ghost cancel" onclick={cancelConnecting}>Cancel</button>
    {/if}
  {:else if step === "connected"}
    <div class="center connected">
      <div class="check-wrap" aria-hidden="true">
        <span class="check-halo"></span>
        <span class="check-circle"><span class="msr">check</span></span>
      </div>
      <div class="connect-copy">
        <h1>Connected</h1>
        <p class="lede">You're now controlling<br /><span class="soft strong">{connName}</span></p>
      </div>
      <div class="pills">
        {#if session.connectedDevice?.device_type}
          <span class="infopill"><span class="msr">memory</span>{session.connectedDevice.device_type}</span>
        {/if}
        <span class="infopill"><span class="msr">lan</span><span class="mono">{session.host}</span></span>
      </div>
      {#if session.connectedDevice}
        <div style="width: 100%; text-align: left"><SupportStatus support={session.support} /></div>
      {/if}
    </div>

    {#if error}<ErrorNotice {error} support={null} />{/if}

    <div class="spacer"></div>

    <button class="primary" onclick={onConnected}>
      Open dashboard<span class="msr">arrow_forward</span>
    </button>
  {/if}
  {#if intent === "launch" && (step === "scan" || step === "reconnect")}
    <button class="ghost-link pro-link" aria-haspopup="dialog" onclick={() => (paywallOpen = true)}>
      <span class="msr" aria-hidden="true">bolt</span>{session.isPro ? "Pro is active" : "Buy Pro or restore a purchase"}
    </button>
  {/if}
  {#if step !== "connected"}
    <HelpSheet title="Support and privacy">
      <p>App version <span class="mono">{appVersion}</span></p>
      <SupportReports reportBug />
    </HelpSheet>
  {/if}
</div>
<PaywallSheet open={paywallOpen} navigate={(screen) => router.push(screen)} onClose={() => (paywallOpen = false)} keyEntryInMore={false} />

<style>
  /* The radar rings scale past a narrow viewport (large text sizes); they
     fade out at the edge instead of scrolling the page sideways. */
  .screen {
    overflow-x: clip;
  }
  .self-adb-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 18px 20px;
    margin-bottom: 16px;
    border-radius: 16px;
    background: var(--surface);
    border: 1.5px solid color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .self-adb-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .self-adb-head .msr {
    font-size: 28px;
    color: var(--accent);
  }
  .self-adb-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .self-adb-title {
    font-size: 16px;
    font-weight: 700;
    color: var(--text);
  }
  .self-adb-addr {
    font-size: 12px;
    color: var(--muted);
  }
  .self-adb-note {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-soft);
  }
  .self-adb-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 12px;
  }
  .self-adb-port-label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .self-adb-port {
    width: 112px;
    min-height: 44px;
    padding: 8px 12px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--canvas);
    color: var(--text);
    font-family: var(--mono);
    font-size: 14px;
    box-sizing: border-box;
  }
  /* Stacked cards (the mobile-data warning, saved TVs, the error) keep a gap instead of touching. */
  .screen > :global(:is(.callout, .devices, .error-notice) + :is(.callout, .devices, .error-notice)) {
    margin-top: 12px;
  }
  /* In the centered connecting column a callout still reads as a left-aligned card. */
  .center > .callout {
    align-self: stretch;
    text-align: left;
  }
  /* Six boxes must fit a 275px-wide screen (150% text) without clipping. */
  .code-row {
    gap: clamp(5px, 2.4vw, 9px);
  }
  .digit {
    min-width: 0;
  }
  .ghost.cancel {
    width: 100%;
    min-height: 48px;
    font-size: 15px;
  }
  .device-tag.warn {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .help-list {
    margin: 0;
    padding-left: 18px;
    display: grid;
    gap: 6px;
  }
  .pro-link {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .pro-link .msr {
    font-size: 18px;
  }
  .device-advertised {
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .topline-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .remote-entry {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    margin-top: 8px;
  }
  .remote-entry-btn {
    display: flex;
    align-items: center;
    gap: 12px;
    justify-content: flex-start;
    text-align: left;
    min-height: 54px;
    padding: 10px 14px;
    border-radius: 14px;
  }
  .remote-entry-btn .msr {
    font-size: 22px;
    color: var(--accent);
    flex: none;
  }
  .remote-entry-title {
    display: block;
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .remote-entry-sub {
    display: block;
    font-size: 12px;
    color: var(--muted);
  }
</style>
