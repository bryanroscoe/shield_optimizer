<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import { normalizeHardwareId } from "../lib/identity";
  import { setFullLaunchMode, setRemoteLaunchMode } from "../lib/launchMode";
  import { phoneNetwork } from "../lib/phoneNetwork.svelte";
  import { remote2 } from "../lib/remote2.svelte";
  import { router, setLocalBack } from "../lib/router.svelte";
  import { session } from "../lib/session.svelte";
  import CellularOnlyNotice from "../components/CellularOnlyNotice.svelte";
  import type {
    Remote2DiscoveredTv,
    Remote2Id,
    Remote2SavedTv,
  } from "../lib/remote2Types";

  let {
    onCancel,
  }: {
    onCancel: () => void;
  } = $props();

  type Step = "find" | "code" | "done";
  let step = $state<Step>("find");

  let scanning = $state(false);
  let discovered = $state<Remote2DiscoveredTv[]>([]);
  let scanError = $state<string | null>(null);
  let manualHost = $state("");
  let manualPort = $state("6467");

  let targetHost = $state("");
  let targetPort = $state(6467);
  let targetAdvertisedName = $state<string | null>(null);
  let pairingId = $state("");
  let pairingStarting = $state(false);
  let pairingSubmitting = $state(false);
  let pairingError = $state("");
  let pairingSessionEnded = $state(false);
  let hexCode = $state("");
  let hexHint = $state("");
  let codeInput = $state<HTMLInputElement | null>(null);
  let codeFocused = $state(false);

  let pairedTv = $state<Remote2SavedTv | null>(null);
  let customName = $state("");
  let connectingDone = $state(false);
  // Track pairing attempts and unmount state outside reactive state so late
  // async completions after Back, Cancel, or navigation clean up instead of
  // reviving an abandoned session.
  let pairingAttempt = 0;
  let destroyed = false;

  const codeComplete = $derived(/^[0-9A-F]{6}$/.test(hexCode));
  const adbHardwareId = $derived(
    normalizeHardwareId(session.connectedDevice?.properties?.serial_number),
  );
  const adbAlreadyLinked = $derived(
    Boolean(adbHardwareId) &&
      remote2.saved.some(
        (t) => normalizeHardwareId(t.adbLink?.hardwareId) === adbHardwareId,
      ),
  );

  onMount(() => {
    void phoneNetwork.refresh();
    void remote2.load();
    const pending = remote2.consumePendingPairTarget();
    if (pending) {
      void startPairing(pending.host, pending.port ?? 6467, pending.name ?? null);
    } else {
      void scan();
    }
  });

  function savedNameFor(id: string | null): string | null {
    if (!id) return null;
    return remote2.saved.find((t) => t.id === id)?.name ?? null;
  }

  async function scan() {
    scanning = true;
    scanError = null;
    void phoneNetwork.refresh();
    try {
      const res = await api.remote2Discover();
      if (destroyed) return;
      discovered = res.tvs;
      scanError = res.error;
    } catch (e) {
      if (destroyed) return;
      scanError = String(e);
    } finally {
      if (!destroyed) scanning = false;
    }
  }

  async function startPairing(
    host: string,
    port = 6467,
    advertisedName: string | null = null,
  ) {
    const cleanHost = host.trim();
    if (!cleanHost || pairingStarting) return;
    const existingId = pairingId;
    const attempt = ++pairingAttempt;
    targetHost = cleanHost;
    targetPort = port;
    targetAdvertisedName = advertisedName;
    pairingStarting = true;
    pairingSubmitting = false;
    pairingError = "";
    pairingSessionEnded = false;
    hexCode = "";
    hexHint = "";
    pairingId = "";
    step = "code";
    if (existingId) {
      void api.remote2PairCancel(existingId).catch(() => {});
    }
    try {
      const res = await api.remote2PairStart(
        cleanHost,
        port,
        advertisedName,
      );
      if (destroyed || attempt !== pairingAttempt) {
        void api.remote2PairCancel(res.pairingId).catch(() => {});
        return;
      }
      pairingId = res.pairingId;
      requestAnimationFrame(() => {
        if (!destroyed && attempt === pairingAttempt) {
          codeInput?.focus();
        }
      });
    } catch (e) {
      if (destroyed || attempt !== pairingAttempt) return;
      const msg = String(e);
      if (msg.includes("REMOTE2_UNREACHABLE") || msg.includes("REMOTE2_UNSUPPORTED_TV")) {
        pairingError =
          "This TV doesn't offer the Google TV remote. Use ADB instead.";
      } else {
        pairingError = msg;
      }
      pairingSessionEnded = true;
    } finally {
      if (!destroyed && attempt === pairingAttempt) {
        pairingStarting = false;
      }
    }
  }

  async function cancelCurrentPairing() {
    pairingAttempt += 1;
    const id = pairingId;
    pairingId = "";
    if (!destroyed) {
      pairingStarting = false;
      pairingSubmitting = false;
    }
    if (id) {
      await api.remote2PairCancel(id).catch(() => {});
    }
  }

  async function backFromCode() {
    const cancelPromise = cancelCurrentPairing();
    pairingError = "";
    pairingSessionEnded = false;
    hexCode = "";
    hexHint = "";
    step = "find";
    if (discovered.length === 0 && !scanning) {
      void scan();
    }
    await cancelPromise;
  }

  function handleManualPair() {
    const parsedPort = Number.parseInt(manualPort.trim() || "6467", 10);
    const port =
      Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535
        ? parsedPort
        : 6467;
    void startPairing(manualHost, port, null);
  }

  function openSavedRemote(tvId: Remote2Id) {
    const saved = remote2.saved.find((t) => t.id === tvId);
    if (!saved) return;
    if (session.connectedDevice !== null) {
      setFullLaunchMode();
      void remote2.activate(saved.id);
      router.navigate("remote");
    } else {
      setRemoteLaunchMode(saved.id, saved.name, true);
      void remote2.activate(saved.id);
      router.reset("remote");
    }
  }

  function onHexInput(event: Event) {
    const el = event.currentTarget as HTMLInputElement;
    const upper = el.value.toUpperCase();
    const clean = upper.replace(/[^0-9A-F]/g, "").slice(0, 6);
    const nonSpace = upper.replace(/\s+/g, "").slice(0, 6);
    hexHint =
      clean.length < nonSpace.length
        ? "Pairing codes only use numbers 0–9 and letters A–F."
        : "";
    hexCode = clean;
    // Force DOM input value synchronously so invalid characters like "W"
    // never linger or desync Backspace.
    if (el.value !== clean) {
      el.value = clean;
    }
  }

  async function submitCode() {
    if (!codeComplete || !pairingId || pairingSubmitting) return;
    const attempt = pairingAttempt;
    const id = pairingId;
    pairingSubmitting = true;
    pairingError = "";
    try {
      const saved = await api.remote2PairFinish(
        id,
        hexCode,
        targetAdvertisedName,
      );
      if (destroyed || attempt !== pairingAttempt) {
        void remote2.load();
        return;
      }
      pairingId = "";
      pairedTv = saved;
      customName = targetAdvertisedName?.trim() || saved.name;
      await remote2.load();
      if (destroyed || attempt !== pairingAttempt) return;
      step = "done";
    } catch (e) {
      if (destroyed || attempt !== pairingAttempt) return;
      const msg = String(e);
      if (msg.includes("REMOTE2_BAD_CODE")) {
        pairingError = "That doesn't match the code on the TV.";
      } else if (
        msg.includes("REMOTE2_CODE_REJECTED") ||
        msg.includes("REMOTE2_PAIRING_CLOSED")
      ) {
        pairingError = "The TV ended pairing.";
        pairingId = "";
        pairingSessionEnded = true;
      } else {
        pairingError = msg;
      }
    } finally {
      if (!destroyed && attempt === pairingAttempt) {
        pairingSubmitting = false;
      }
    }
  }

  async function finishSetup() {
    if (!pairedTv || connectingDone) return;
    connectingDone = true;
    let activeTv = pairedTv;
    const nextName = customName.trim();
    if (nextName && nextName !== activeTv.name) {
      try {
        activeTv = await remote2.rename(activeTv.id, nextName);
      } catch {
        // Keep previously stored name on rename failure.
      }
    }
    if (destroyed) return;
    if (session.connectedDevice !== null) {
      setFullLaunchMode();
      void remote2.activate(activeTv.id);
      const hw = normalizeHardwareId(
        session.connectedDevice?.properties?.serial_number,
      );
      if (session.isConnected && session.serial && hw) {
        await remote2.verifyAdbLink(activeTv.id, session.serial).catch(() => {});
      }
      if (destroyed) return;
      router.navigate("remote");
    } else {
      setRemoteLaunchMode(activeTv.id, activeTv.name, true);
      void remote2.activate(activeTv.id);
      router.reset("remote");
    }
  }

  $effect(() => {
    const handler =
      step === "code"
        ? () => void backFromCode()
        : step === "find"
          ? onCancel
          : null;
    untrack(() => setLocalBack(handler));
  });

  onDestroy(() => {
    destroyed = true;
    setLocalBack(null);
    void cancelCurrentPairing();
  });
</script>

<div class="screen">
  <div class="topline">
    <button
      class="iconbtn"
      aria-label="Back"
      onclick={() => (step === "code" ? backFromCode() : onCancel())}
    >
      <span class="msr">arrow_back</span>
    </button>
    <span class="header-label">Remote setup</span>
    <span class="pill-step mono">
      {step === "find" ? "1 / 3" : step === "code" ? "2 / 3" : "3 / 3"}
    </span>
  </div>

  {#if step === "find"}
    <h1>Find your TV</h1>
    <p class="lede">No Developer options needed. Pick the TV you want to control.</p>
    <CellularOnlyNotice />

    {#if session.isConnected && session.host && !adbAlreadyLinked}
      <div class="adb-target-card" role="region" aria-label="Connected via ADB">
        <div class="adb-target-head">
          <span class="device-icon"><span class="msr">cast</span></span>
          <span class="device-body">
            <span class="adb-target-eyebrow">Connected via ADB</span>
            <span class="device-name">{session.deviceLabel}</span>
            <span class="mono device-addr">{session.host}</span>
          </span>
        </div>
        <button
          class="primary small"
          onclick={() => startPairing(session.host, 6467, session.deviceLabel)}
        >
          Pair this TV
        </button>
      </div>
    {/if}

    {#if scanError}
      <p class="inline-err" role="alert">{scanError}</p>
    {/if}

    {#if discovered.length > 0}
      <div class="devices">
        {#each discovered as tv (`${tv.host}:${tv.port}`)}
          {@const savedName = savedNameFor(tv.savedId)}
          {#if tv.savedId}
            {@const savedId = tv.savedId}
            <div class="device saved-row">
              <span class="device-icon"><span class="msr">tv</span></span>
              <span class="device-body">
                <span class="device-name">{tv.advertisedName ?? tv.host}</span>
                <span class="mono device-addr">{tv.host}</span>
                <span class="device-tag">Saved as {savedName ?? tv.host}</span>
              </span>
              <div class="saved-actions">
                <button class="primary small" onclick={() => openSavedRemote(savedId)}>
                  Open
                </button>
                <button
                  class="ghost small"
                  onclick={() => startPairing(tv.host, 6467, tv.advertisedName)}
                >
                  Re-pair
                </button>
              </div>
            </div>
          {:else}
            <button
              class="device"
              onclick={() => startPairing(tv.host, 6467, tv.advertisedName)}
            >
              <span class="device-icon"><span class="msr">tv</span></span>
              <span class="device-body">
                <span class="device-name">{tv.advertisedName ?? tv.host}</span>
                <span class="mono device-addr">{tv.host}</span>
                {#if tv.identity}
                  <span class="device-tag mono">{tv.identity.short}</span>
                {/if}
              </span>
              <span class="msr device-go">arrow_forward</span>
            </button>
          {/if}
        {/each}
      </div>
    {:else if !scanning}
      <div class="empty-help">
        <p class="empty-title">No Android TV Remote services found</p>
        <p class="empty-copy">
          Keep your phone and TV on the same Wi-Fi network, and make sure the
          Google TV / Android TV Remote Service is turned on.
        </p>
        <button class="ghost small" onclick={() => router.reset("onboarding")}>
          Use ADB instead
        </button>
      </div>
    {/if}

    <div class="actions">
      <button class="primary" disabled={scanning} onclick={scan}>
        <span class="msr">wifi_tethering</span>{scanning ? "Scanning…" : "Scan again"}
      </button>
    </div>

    <div class="manual-box">
      <p class="manual-title">Enter IP manually</p>
      <div class="manual-fields">
        <input
          class="mono"
          bind:value={manualHost}
          placeholder="192.168.1.42"
          aria-label="TV IP address"
          autocomplete="off"
        />
        <input
          class="mono port-input"
          bind:value={manualPort}
          placeholder="6467"
          aria-label="Pairing port"
          inputmode="numeric"
        />
      </div>
      <button
        class="ghost small"
        disabled={!manualHost.trim()}
        onclick={handleManualPair}
      >
        Pair by IP
      </button>
    </div>
  {:else if step === "code"}
    <h1>Enter TV pairing code</h1>
    <p class="lede">
      {#if pairingStarting}
        Preparing pairing with <span class="soft">{targetHost}</span>…
      {:else}
        Enter the 6-character code shown on <span class="soft">{targetHost}</span>.
      {/if}
    </p>
    <CellularOnlyNotice />

    <div class="code-row hex-code-row">
      <input
        bind:this={codeInput}
        class="code-input mono"
        type="text"
        inputmode="text"
        autocapitalize="characters"
        autocorrect="off"
        spellcheck="false"
        autocomplete="one-time-code"
        enterkeyhint="done"
        maxlength="6"
        aria-label="6-character hex pairing code"
        value={hexCode}
        oninput={onHexInput}
        onfocus={() => (codeFocused = true)}
        onblur={() => (codeFocused = false)}
        onkeydown={(e) => {
          if (e.key === "Enter" && codeComplete) void submitCode();
        }}
        disabled={pairingStarting || pairingSessionEnded}
      />
      {#each Array(6) as _, i (i)}
        {@const isActive =
          codeFocused &&
          ((i === hexCode.length && hexCode.length < 6) ||
            (hexCode.length === 6 && i === 5))}
        <div class="digit hex-digit" class:active={isActive} aria-hidden="true">
          {#if hexCode[i]}
            <span class="mono">{hexCode[i]}</span>
          {:else if codeFocused && i === hexCode.length}
            <span class="caret"></span>
          {/if}
        </div>
      {/each}
    </div>
    {#if hexHint}
      <p class="hex-hint" role="status">{hexHint}</p>
    {/if}

    {#if pairingError}
      <div class="error-box" role="alert">
        <p>{pairingError}</p>
        {#if pairingSessionEnded}
          <div class="error-actions">
            <button
              class="ghost small"
              onclick={() => startPairing(targetHost, targetPort, targetAdvertisedName)}
            >
              Start again
            </button>
            <button class="ghost small" onclick={() => router.reset("onboarding")}>
              Use ADB instead
            </button>
          </div>
        {/if}
      </div>
    {/if}

    <div class="spacer"></div>

    <button
      class="primary"
      disabled={!codeComplete || pairingStarting || pairingSubmitting || pairingSessionEnded}
      onclick={submitCode}
    >
      {pairingSubmitting ? "Pairing…" : "Pair"}
    </button>
    <button class="ghost-link" onclick={backFromCode}>Cancel</button>
  {:else}
    <div class="done-card">
      <div class="done-icon"><span class="msr">check_circle</span></div>
      <h1>Remote paired</h1>
      <p class="lede">This TV stays pinned to your phone for fast reconnects.</p>

      <label class="name-field">
        <span>TV name (optional)</span>
        <input
          type="text"
          bind:value={customName}
          placeholder="Living Room TV"
          aria-label="Remote TV name"
          onkeydown={(e) => e.key === "Enter" && finishSetup()}
        />
      </label>
    </div>

    <div class="spacer"></div>

    <button class="primary" disabled={connectingDone} onclick={finishSetup}>
      {connectingDone ? "Opening…" : "Open Remote"}
    </button>
  {/if}
</div>

<style>
  .screen {
    overflow-x: clip;
    padding-bottom: calc(env(safe-area-inset-bottom) + 24px);
  }
  .topline {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
  }
  .header-label {
    font-size: 16px;
    font-weight: 700;
    flex: 1;
  }
  .pill-step {
    font-size: 11px;
    color: var(--muted);
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 999px;
    padding: 4px 10px;
  }
  .inline-err,
  .error-box {
    background: var(--danger-soft, rgba(255, 102, 102, 0.12));
    border: 1px solid var(--danger);
    color: var(--danger);
    border-radius: 14px;
    padding: 12px 14px;
    font-size: 13px;
    margin: 12px 0;
  }
  .error-box p {
    margin: 0 0 8px 0;
  }
  .error-box p:last-child {
    margin-bottom: 0;
  }
  .error-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .devices {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 14px 0;
  }
  .device {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    font-family: var(--sans);
  }
  .device-icon {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    background: var(--surface-2);
    display: grid;
    place-items: center;
    color: var(--accent);
    flex: none;
  }
  .device-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .device-name {
    font-weight: 600;
    font-size: 14px;
  }
  .device-addr,
  .device-tag {
    font-size: 11px;
    color: var(--muted);
  }
  .empty-help {
    padding: 16px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin: 14px 0;
  }
  .empty-title {
    margin: 0 0 6px 0;
    font-weight: 600;
    font-size: 14px;
  }
  .empty-copy {
    margin: 0 0 12px 0;
    font-size: 13px;
    color: var(--text-soft);
    line-height: 1.45;
  }
  .actions {
    margin: 12px 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .manual-box {
    margin-top: 8px;
    padding: 14px;
    border-radius: 16px;
    background: var(--surface);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .manual-title {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-soft);
  }
  .manual-fields {
    display: flex;
    gap: 8px;
  }
  .manual-fields input {
    flex: 1;
    min-width: 0;
    min-height: 44px;
    padding: 0 12px;
    border-radius: 10px;
    background: var(--canvas);
    border: 1px solid var(--line);
    color: var(--text);
  }
  .manual-fields .port-input {
    flex: 0 0 84px;
  }
  .adb-target-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px;
    border-radius: 16px;
    background: var(--surface);
    border: 1.5px solid color-mix(in srgb, var(--accent) 35%, transparent);
    margin: 12px 0;
  }
  .adb-target-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .adb-target-eyebrow {
    font-family: var(--mono);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .device.saved-row {
    flex-wrap: wrap;
    cursor: default;
  }
  .saved-actions {
    display: flex;
    gap: 8px;
    width: 100%;
    padding-left: 52px;
    box-sizing: border-box;
  }
  .hex-code-row {
    gap: clamp(5px, 2vw, 9px);
    margin: 18px 0 12px;
  }
  .hex-digit {
    min-width: 0;
    height: 54px;
    font-size: 22px;
  }
  .hex-hint {
    margin: 0 0 12px;
    font-size: 12px;
    color: var(--amber);
    line-height: 1.4;
  }
  .done-card {
    padding: 20px;
    border-radius: 18px;
    background: var(--surface);
    border: 1px solid var(--line);
    margin-top: 12px;
  }
  .done-icon {
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--teal);
    display: grid;
    place-items: center;
    margin-bottom: 12px;
  }
  .name-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 14px;
    font-size: 12px;
    color: var(--text-soft);
  }
  .name-field input {
    min-height: 44px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--canvas);
    color: var(--text);
    font-size: 14px;
  }
  .ghost-link {
    background: transparent;
    border: none;
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 13px;
    padding: 10px;
    cursor: pointer;
    align-self: center;
  }
</style>
