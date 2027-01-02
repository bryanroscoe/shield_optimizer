<script lang="ts">
  import { savedDialSession } from "$lib/saved-dial.svelte";
  import { onMount, tick } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Icon from "$lib/components/Icon.svelte";
  import ErrorNotice from "$lib/components/ErrorNotice.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import ThemeToggle from "$lib/components/ThemeToggle.svelte";
  import { api } from "$lib/api";
  import { confirmAction } from "$lib/confirm";
  import { externalUpdateHint, updateSourceName, useAppShell } from "$lib/app-shell";
  import { setBreadcrumbsEnabled } from "$lib/breadcrumbs";
  import { loadReports, reports, setReportsEnabled } from "$lib/reports.svelte";
  import {
    chooseAutoUpdate,
    choosePerformanceTuning,
    chooseScreenView,
    loadUiPrefs,
    uiPrefs,
  } from "$lib/ui-prefs.svelte";
  import {
    QUIT_ADB_TIP,
    refreshStopOnQuit,
    stopOnQuit,
    toggleStopOnQuit,
  } from "$lib/stop-adb-on-quit.svelte";
  import type { AdbEngine, AdbEngineStatus, AdbStatus, ScanNetworks } from "$lib/types";
  import { getScanNetwork, setScanNetwork } from "$lib/prefs";
  import { optionForSaved, scanNetworkOptions } from "$lib/scan-networks";
  import {
    formatSupportId,
    NOTICE_TEXT,
    TOGGLE_LABEL,
    type DiagnosticsUploadResult,
  } from "../../../shared/telemetry";

  const shell = useAppShell();
  const RELEASES_PAGE = "https://github.com/bryanroscoe/shield_optimizer/releases";

  const telemetry = $derived(reports.settings);
  const supportId = $derived(formatSupportId(telemetry?.support_id));
  let reportsError = $state<string | null>(null);

  async function toggleReports(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    reportsError = null;
    try {
      await setReportsEnabled(box.checked);
    } catch (err) {
      reportsError = String(err);
    }
    box.checked = reports.settings?.enabled ?? false;
  }

  /// Which ID the Copy button last copied, so only that one says "Copied".
  let copied = $state("");
  let copyError = $state("");
  async function copyId(id: string) {
    copyError = "";
    try {
      await navigator.clipboard.writeText(id);
      copied = id;
      setTimeout(() => {
        if (copied === id) copied = "";
      }, 2000);
    } catch (e) {
      copyError = `Couldn't reach the clipboard (${e}). Your Support ID is ${id}.`;
    }
  }

  let sendStage = $state<"idle" | "confirm" | "sending">("idle");
  let sent = $state<(DiagnosticsUploadResult & { shortId: string }) | null>(null);
  let sendError = $state<unknown>(null);

  function askToSend() {
    sendError = null;
    sendStage = "confirm";
  }

  async function sendLogs() {
    if (sendStage === "sending") return;
    sendStage = "sending";
    sendError = null;
    sent = null;
    try {
      const result = await api.uploadDiagnostics();
      sent = { ...result, shortId: formatSupportId(result.support_id) };
      void loadReports();
    } catch (e) {
      sendError = e;
    } finally {
      sendStage = "idle";
    }
  }

  function kilobytes(bytes: number): string {
    return bytes < 1024 ? `${bytes} bytes` : `${(bytes / 1024).toFixed(1)} KB`;
  }

  let adb = $state<AdbStatus | null>(null);
  const nativeAdb = $derived(adb?.backend === "direct");
  let adbError = $state<string | null>(null);
  let installBusy = $state(false);
  let installMessage = $state("");
  let restartBusy = $state(false);
  let restartMessage = $state("");

  async function loadAdb() {
    adbError = null;
    try {
      adb = await api.adbStatus();
    } catch (e) {
      adb = null;
      adbError = String(e);
    }
  }

  async function downloadAdb() {
    if (nativeAdb || engineBusy) return;
    installBusy = true;
    installMessage = "Downloading platform-tools from Google… (~12 MB)";
    try {
      const r = await api.installAdb();
      installMessage = r.message;
      if (r.ok) await loadAdb();
    } catch (e) {
      installMessage = String(e);
    } finally {
      installBusy = false;
    }
  }

  async function restartAdb() {
    if (nativeAdb) return;
    if (restartBusy) return;
    if (
      !(await confirmAction(
        "Restart the shared ADB server? This disconnects other tools using ADB on this computer. Current network connections will be retried.",
      ))
      || restartBusy
    )
      return;
    restartBusy = true;
    restartMessage = "";
    try {
      const r = await api.restartAdb();
      restartMessage = r.message;
      // The restart dropped every connection: Devices dials saved TVs again.
      if (r.server_ready) savedDialSession.redialDue = true;
      await loadAdb();
    } catch (e) {
      restartMessage = String(e);
    } finally {
      restartBusy = false;
    }
  }

  const ENGINES: { id: AdbEngine; label: string }[] = [
    { id: "builtin", label: "Built-in" },
    { id: "platform_tools", label: "Google platform-tools" },
  ];
  const engineLabel = (id: AdbEngine) => ENGINES.find((e) => e.id === id)?.label ?? id;

  let engine = $state<AdbEngineStatus | null>(null);
  let engineRead = $state(false);
  let engineError = $state<string | null>(null);
  let engineBusy = $state(false);
  /// What the radios show: the saved choice, or the one being applied.
  let engineChoice = $state<AdbEngine | null>(null);
  let engineMessage = $state("");
  let engineGroup = $state<HTMLDivElement | null>(null);
  const engineLocked = $derived(engine?.source === "env");
  const engineFellBack = $derived(!!engine?.active && engine.selected !== engine.active);

  let scanNetworks = $state<ScanNetworks | null>(null);
  let scanNetworksError = $state("");
  let scanNetwork = $state<string | null>(getScanNetwork());
  const scanNetworkChoices = $derived(scanNetworkOptions(scanNetworks?.networks ?? []));
  /// A saved choice the computer isn't on right now still shows, so the
  /// select never claims a different value than the one Scan LAN uses.
  const savedNetworkMissing = $derived(
    !!scanNetwork && !!scanNetworks && optionForSaved(scanNetworks.networks, scanNetwork) === null,
  );
  const scanNetworkValue = $derived(
    (scanNetworks && optionForSaved(scanNetworks.networks, scanNetwork)) ?? scanNetwork ?? "",
  );

  async function loadScanNetworks() {
    try {
      scanNetworks = await api.listScanNetworks();
      scanNetworksError = "";
    } catch (e) {
      scanNetworksError = String(e);
    }
  }

  function chooseScanNetwork(e: Event) {
    const value = (e.currentTarget as HTMLSelectElement).value;
    scanNetwork = value || null;
    setScanNetwork(scanNetwork);
  }

  async function loadEngine() {
    try {
      engine = await api.adbEngine();
      engineError = null;
    } catch (e) {
      engineError = String(e);
    } finally {
      engineRead = true;
      engineChoice = engine?.selected ?? null;
    }
  }

  async function chooseEngine(next: AdbEngine) {
    if (!engine || engineBusy || installBusy || engineLocked) return;
    const hadFocus = !!engineGroup?.contains(document.activeElement);
    const before = engine.active;
    engineBusy = true;
    engineChoice = next;
    engineError = null;
    engineMessage = "";
    try {
      engine = await api.setAdbEngine(next);
      if (engine.active !== before && engine.active) {
        savedDialSession.redialDue = true;
        engineMessage = `Now using ${engineLabel(engine.active)}. Connect TVs again from Devices if they don't appear.`;
      }
    } catch (e) {
      engineError = String(e);
    } finally {
      // Believe the backend, not the click.
      engineChoice = engine?.selected ?? null;
      engineBusy = false;
    }
    await loadAdb();
    if (hadFocus) {
      await tick();
      engineGroup?.querySelector<HTMLInputElement>("input:checked:not(:disabled)")?.focus();
    }
  }

  function clickStopOnQuit(e: MouseEvent) {
    // As on Devices: the box moves only when the reply says the setting did.
    (e.currentTarget as HTMLInputElement).checked = stopOnQuit.setting?.enabled ?? false;
    if (stopOnQuit.setting?.enabled) {
      void toggleStopOnQuit();
      return;
    }
    void confirmAction(
      "Stop the shared ADB server when this app quits? This also disconnects Android Studio, scrcpy and other tools using ADB.",
    ).then((ok) => {
      if (ok && !stopOnQuit.setting?.enabled) void toggleStopOnQuit();
    });
  }

  let debugLogging = $state(false);
  let logPath = $state("");
  let logsError = $state("");

  async function loadLogs() {
    const [debug, dir] = await Promise.allSettled([api.getDebugLogging(), api.logDirPath()]);
    if (debug.status === "fulfilled") debugLogging = debug.value;
    if (dir.status === "fulfilled") logPath = dir.value;
  }

  async function toggleDebugLogging(e: Event) {
    const box = e.currentTarget as HTMLInputElement;
    logsError = "";
    try {
      // Believe the backend, not the click.
      debugLogging = await api.setDebugLogging(box.checked);
    } catch (err) {
      logsError = String(err);
      debugLogging = await api.getDebugLogging().catch(() => debugLogging);
    }
    box.checked = debugLogging;
    setBreadcrumbsEnabled(debugLogging);
  }

  async function openLogsFolder() {
    logsError = "";
    try {
      await api.openLogDir();
    } catch (e) {
      logsError = String(e);
    }
  }

  onMount(() => {
    loadUiPrefs();
    void loadReports();
    void loadAdb();
    void loadEngine();
    void loadScanNetworks();
    void loadLogs();
    void refreshStopOnQuit();
  });
</script>

<section class="header-row">
  <div class="header-title">
    <h1>Settings</h1>
  </div>
</section>

<div class="settings">
  <section class="card" id="privacy" aria-labelledby="privacy-title">
    <h2 id="privacy-title"><Icon name="shield" size={18} /> Privacy &amp; diagnostics</h2>

    <div class="row">
      <div class="row-text">
        <HelpTip label={TOGGLE_LABEL} forId="reports-toggle">
          <p>{NOTICE_TEXT}</p>
          <p>Turning this off stops sending at once and discards anything not yet sent.</p>
        </HelpTip>
        {#if telemetry?.test_build && telemetry.available}
        <p class="row-note" role="status" data-test-build>
          Test build <span class="mono">{telemetry.test_build}</span>: anonymous usage reports are
          always off. Send logs still works and marks each upload as this test build.
        </p>
        {:else if telemetry?.test_build}
        <p class="row-note" role="status" data-test-build>
          Test build <span class="mono">{telemetry.test_build}</span>: this build doesn't send
          reports or logs.
        </p>
        {:else if !telemetry?.available}
        <p class="row-note" role="status">
          {#if telemetry && !telemetry.available}
            This build doesn't send reports.
          {:else if !telemetry && !reports.read}
            Checking…
          {:else if !telemetry}
            Couldn't read this setting.
            <button class="inline-link" onclick={loadReports}>Check again</button>
          {/if}
        </p>
        {/if}
      </div>
      <div class="row-control">
        <input
          id="reports-toggle"
          type="checkbox"
          checked={telemetry?.enabled ?? false}
          disabled={!telemetry?.available || !!telemetry?.test_build}
          onchange={toggleReports}
        />
      </div>
    </div>
    {#if reportsError}
      <ErrorNotice error={reportsError} action="Change report setting" />
    {/if}

    <div class="row">
      <div class="row-text">
        <HelpTip label="Support ID">
          Quote this ID when you report a problem so the developer can find your reports.
        </HelpTip>
      </div>
      <div class="row-control" aria-label="Support ID" role="group">
        {#if supportId}
          <code class="support-id" data-support-id>{supportId}</code>
          <button onclick={() => copyId(supportId)}>
            <Icon name="content_copy" size={14} />
            {copied === supportId ? "Copied" : "Copy"}
          </button>
        {:else}
          <span class="support-none">
            {#if !telemetry}
              {reports.read ? "Unknown" : "Checking…"}
            {:else if !telemetry.available}
              None in this build
            {:else if !telemetry.enabled}
              None while reports are off
            {:else}
              Not available yet
            {/if}
          </span>
        {/if}
      </div>
    </div>

    <div class="row">
      <div class="row-text">
        <HelpTip label="Send logs to developer">
          Sends this app's recent logs once, after you confirm, even if anonymous reports are off.
        </HelpTip>
      </div>
      <div class="row-control">
        <button onclick={askToSend} disabled={sendStage !== "idle"}>
          <Icon name="upload" size={14} /> Send logs…
        </button>
      </div>
    </div>
    {#if sendStage !== "idle"}
      <div class="send-confirm" role="group" aria-labelledby="send-title">
        <p id="send-title" class="send-title">Send logs to the developer?</p>
        <p class="row-help">
          This uploads a diagnostics bundle and this app's recent logs, with addresses, serial
          numbers, names and file paths removed, labeled with your Support ID. Nothing is sent
          until you click Send logs.
        </p>
        <div class="send-actions">
          <button onclick={() => (sendStage = "idle")} disabled={sendStage === "sending"}>
            Cancel
          </button>
          <button class="primary" onclick={sendLogs} disabled={sendStage === "sending"}>
            {sendStage === "sending" ? "Sending…" : "Send logs"}
          </button>
        </div>
      </div>
    {/if}
    {#if sent}
      <div class="callout callout-ok sent" role="status">
        <Icon name="check_circle" size={16} />
        <span>
          Sent {kilobytes(sent.bytes)}.
          {#if sent.shortId}
            Quote Support ID <code class="support-id small-id">{sent.shortId}</code> when you report
            the problem.
          {/if}
        </span>
        {#if sent.shortId}
          <button class="callout-link" onclick={() => copyId(sent!.shortId)}>
            {copied === sent.shortId ? "Copied" : "Copy ID"}
          </button>
        {/if}
      </div>
    {/if}
    {#if sendError}
      <ErrorNotice error={sendError} action="Send logs" />
    {/if}
    {#if copyError}
      <p class="row-note">{copyError}</p>
    {/if}
  </section>

  <section class="card" id="appearance" aria-labelledby="appearance-title">
    <h2 id="appearance-title"><Icon name="tune" size={18} /> Appearance</h2>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Theme">Auto follows your computer's light or dark setting.</HelpTip>
      </div>
      <div class="row-control">
        <ThemeToggle />
      </div>
    </div>
  </section>

  <section class="card" id="updates" aria-labelledby="updates-title">
    <h2 id="updates-title"><Icon name="download" size={18} /> Updates</h2>
    {#if shell.updateChannel === "self"}
    <div class="row">
      <div class="row-text">
        <HelpTip label="Auto-update" forId="auto-update">
          Downloads and installs updates automatically on launch.
        </HelpTip>
      </div>
      <div class="row-control">
        <input
          id="auto-update"
          type="checkbox"
          checked={uiPrefs.autoUpdate}
          onchange={(e) => chooseAutoUpdate((e.currentTarget as HTMLInputElement).checked)}
        />
      </div>
    </div>
    {/if}
    <div class="row">
      <div class="row-text">
        <span class="row-label">
          Version <span class="mono">{shell.currentVersion ? `v${shell.currentVersion}` : "unknown"}</span>
          {#if telemetry?.test_build}
            · <span data-test-build-version>Test build <span class="mono">{telemetry.test_build}</span></span>
          {/if}
        </span>
        <p class="row-help" role="status">
          {#if shell.updateInstalled}
            {shell.restartFailed
              ? `Quit and reopen the app to finish updating to v${shell.pendingVersion}.`
              : `v${shell.pendingVersion} is installed. Restart to start using it.`}
          {:else if shell.updateBusy}
            {shell.updateProgress}
          {:else if shell.pendingVersion}
            {shell.updateProgress ? `${shell.updateProgress} ` : ""}v{shell.pendingVersion} is available.
          {:else if shell.rollingOutVersion && shell.updateChannel === "self"}
            v{shell.rollingOutVersion} is rolling out. The in-app updater will offer it within a few
            minutes.
          {:else if shell.checkMessage}
            {shell.checkMessage}
          {:else if shell.rollingOutVersion}
            v{shell.rollingOutVersion} is out. {externalUpdateHint(shell.updateChannel)}
          {:else if shell.updateChannel !== "self"}
            Updates arrive through {updateSourceName(shell.updateChannel)}.
            {shell.checkMessage}
          {/if}
        </p>
      </div>
      <div class="row-control">
        {#if shell.updateInstalled && !shell.restartFailed}
          <button class="primary" onclick={() => shell.restartApp()}>
            <Icon name="restart_alt" size={14} /> Restart now
          </button>
        {:else if shell.pendingVersion && !shell.updateBusy && !shell.updateInstalled}
          <button class="primary" onclick={() => shell.openNotes()}>
            Update to v{shell.pendingVersion}…
          </button>
        {:else}
          <button
            onclick={() => shell.checkForUpdates()}
            disabled={shell.checking || shell.updateBusy || shell.updateInstalled}
          >
            <Icon name="refresh" size={14} /> {shell.checking ? "Checking…" : "Check for updates"}
          </button>
        {/if}
        <button onclick={() => shell.openHistory()}>
          <Icon name="history" size={14} /> What's new
        </button>
      </div>
    </div>
  </section>

  <section class="card" id="adb" aria-labelledby="adb-title">
    <h2 id="adb-title"><Icon name="terminal" size={18} /> ADB</h2>
    <div class="row">
      <div class="row-text">
        <HelpTip label="ADB engine">
          <p>
            Built-in connects to TVs directly, with no ADB server or download. It works over the
            network only, so USB devices need Google platform-tools.
          </p>
          <p>
            Built-in uses this computer's platform-tools key when there is one, so TVs that already
            allow platform-tools connect without a new prompt. Otherwise each TV asks once to allow
            debugging.
          </p>
          <p>
            Google platform-tools uses the ADB server shared with other tools on this computer, such
            as Android Studio and scrcpy.
          </p>
          <p>Switching disconnects TVs connected with the current engine. Reconnect them from Devices.</p>
        </HelpTip>
        {#if !engine}
          <p class="row-note" role="status">
            {#if !engineRead}
              Checking…
            {:else}
              Couldn't read this setting.
              <button class="inline-link" onclick={loadEngine}>Check again</button>
            {/if}
          </p>
        {:else}
          {#if engineLocked}
            <p class="row-note" data-engine-locked>
              {engine.selected
                ? "Set by ATV_OPTIMIZER_TRANSPORT for this launch."
                : "ATV_OPTIMIZER_TRANSPORT has an invalid value. Fix or remove it, then reopen the app."}
            </p>
          {:else if !engine.builtin_available && !engineFellBack}
            <p class="row-note">This build includes only Google platform-tools.</p>
          {/if}
          {#if engineFellBack}
            <p class="row-note engine-fallback" role="status" data-engine-fallback>
              <Icon name="warning" size={14} />
              <span>
                {engine.fallback_reason ??
                  "The built-in engine couldn't start."}
                {#if !adbError && adb?.backend === "subprocess" && adb.failure === "missing_binary"}
                  Download platform-tools below to connect.
                {:else if !adbError && adb?.backend === "subprocess" && adb.available}
                  This session uses Google platform-tools.
                {/if}
                {#if !engineLocked && engine.builtin_available}
                  <button class="inline-link" onclick={() => chooseEngine("builtin")} disabled={engineBusy || installBusy}>
                    Try again
                  </button>
                {/if}
              </span>
            </p>
          {:else if engineMessage}
            <p class="row-note" role="status">{engineMessage}</p>
          {/if}
        {/if}
      </div>
      <div class="row-control">
        <div
          class="engine-choice"
          role="radiogroup"
          aria-label="ADB engine"
          aria-busy={engineBusy}
          bind:this={engineGroup}
        >
          {#each ENGINES as option (option.id)}
            {@const unavailable =
              !engine ||
              engineBusy ||
              installBusy ||
              engineLocked ||
              (option.id === "builtin" && !engine.builtin_available)}
            <label class="engine-option" class:unavailable>
              <input
                type="radio"
                name="adb-engine"
                value={option.id}
                checked={engineChoice === option.id}
                disabled={unavailable}
                onchange={() => chooseEngine(option.id)}
              />
              {option.label}
            </label>
          {/each}
        </div>
      </div>
    </div>
    {#if engineError}
      <ErrorNotice error={engineError} action="Change ADB engine" />
    {/if}
    <div class="row">
      <div class="row-text">
        <HelpTip label="Scan LAN networks" forId="scan-network">
          <p>
            All networks checks port 5555 on up to four of this computer's network adapters. VPN,
            virtual machine, bridge and container adapters are left out, but you can choose one
            here.
          </p>
          <p>
            Choose one network if your TVs are always on it, or if a scan reaches a network you
            don't want checked. TVs that announce themselves are found on any network either way.
          </p>
          <p>To set the network for one launch, set <code>ATV_OPTIMIZER_SUBNET</code>, for example <code>192.168.1</code>.</p>
        </HelpTip>
        {#if scanNetworks?.overridden}
          <p class="row-note" data-scan-network-locked>Set by ATV_OPTIMIZER_SUBNET for this launch.</p>
        {:else if scanNetworksError}
          <p class="row-note" role="status">
            Couldn't list networks.
            <button class="inline-link" onclick={loadScanNetworks}>Check again</button>
          </p>
        {:else if savedNetworkMissing}
          <p class="row-note" role="status">Not connected now. Scan LAN checks every network.</p>
        {:else if !scanNetwork && scanNetworks?.skipped === "not_local_lan"}
          <p class="row-note" role="status" data-scan-network-skipped>
            Your default route leaves the local network (a VPN?), so All networks checks none.
          </p>
        {:else if !scanNetwork && scanNetworks?.skipped === "not_detected"}
          <p class="row-note" role="status" data-scan-network-skipped>No local network found.</p>
        {/if}
      </div>
      <div class="row-control">
        <select
          id="scan-network"
          value={scanNetworkValue}
          disabled={!scanNetworks || scanNetworks.overridden}
          onchange={chooseScanNetwork}
        >
          <option value="">All networks</option>
          {#each scanNetworkChoices.filter((choice) => choice.automatic) as choice (choice.value)}
            <option value={choice.value}>{choice.label}</option>
          {/each}
          {#if scanNetworkChoices.some((choice) => !choice.automatic)}
            <optgroup label="Not in All networks">
              {#each scanNetworkChoices.filter((choice) => !choice.automatic) as choice (choice.value)}
                <option value={choice.value}>{choice.label}</option>
              {/each}
            </optgroup>
          {/if}
          {#if savedNetworkMissing && scanNetwork}
            <option value={scanNetwork}>{scanNetwork}.0/24</option>
          {/if}
        </select>
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <HelpTip label="ADB">
          {#if nativeAdb}
            Built-in ADB is included with this app. Manage connections on Devices.
          {:else}
            <p>The app can download Google's official platform-tools into its own folder.</p>
            <p>To use a different ADB, set <code>ATV_OPTIMIZER_ADB</code> to its full path and relaunch.</p>
          {/if}
        </HelpTip>
        <p class="row-help">
          {#if adbError}
            Couldn't check ADB: {adbError}
          {:else if !adb}
            Checking…
          {:else if nativeAdb}
            Built-in · direct connection{adb.available ? "" : " unavailable"}
            {#if !adb.available && adb.last_probe}<span>{adb.last_probe}</span>{/if}
          {:else if adb.available}
            Using <span class="mono path">{adb.path ?? "adb from PATH"}</span>
          {:else if adb.failure !== "missing_binary"}
            ADB couldn't respond: {adb.last_probe ?? "The availability check failed."}
          {:else}
            Not found{adb.path ? ` at ${adb.path}` : ""}.
          {/if}
        </p>
        {#if installMessage}
          <p class="row-note">{installMessage}</p>
        {/if}
      </div>
      <div class="row-control">
        {#if adb && !nativeAdb && adb.failure === "missing_binary"}
          <button class="primary" onclick={downloadAdb} disabled={installBusy || engineBusy}>
            <Icon name="download" size={14} />
            {installBusy ? "Installing…" : "Download platform-tools"}
          </button>
        {/if}
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Restart ADB">
          {#if nativeAdb}
            Built-in has no shared server. Use the TV's Forget or Try again action on Devices.
          {:else}
            Stops and starts the shared ADB server, then retries network connections. Other tools
            using ADB are disconnected too.
          {/if}
        </HelpTip>
        {#if restartMessage}
          <p class="row-note">{restartMessage}</p>
        {/if}
      </div>
      <div class="row-control">
        <button onclick={restartAdb} disabled={nativeAdb || restartBusy || !adb || adb.failure === "missing_binary"}>
          <Icon name="restart_alt" size={14} />
          {restartBusy ? "Restarting…" : "Restart ADB"}
        </button>
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Stop ADB when quitting" forId="stop-adb-on-quit">{nativeAdb ? "Built-in connections close when the app quits. This preference applies to Google platform-tools." : QUIT_ADB_TIP}</HelpTip>
        {#if stopOnQuit.setting === null && stopOnQuit.pending > 0}
          <p class="row-note">Checking…</p>
        {/if}
        {#if stopOnQuit.error}
          <p class="row-note quit-error">
            {stopOnQuit.error}
            {#if stopOnQuit.setting === null && stopOnQuit.pending === 0}
              <button class="inline-link" onclick={refreshStopOnQuit}>Check again</button>
            {/if}
          </p>
        {/if}
      </div>
      <div class="row-control">
        <input
          id="stop-adb-on-quit"
          type="checkbox"
          checked={stopOnQuit.setting?.enabled ?? false}
          indeterminate={stopOnQuit.setting === null}
          disabled={nativeAdb || stopOnQuit.setting === null}
          onclick={clickStopOnQuit}
        />
      </div>
    </div>
  </section>

  <section class="card" id="logs" aria-labelledby="logs-title">
    <h2 id="logs-title"><Icon name="description" size={18} /> Logs</h2>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Debug logging" forId="debug-logging">
          Records ADB calls and the buttons you press to <span class="mono">logs/sessions</span>.
          Turn it on before reproducing a problem.
        </HelpTip>
      </div>
      <div class="row-control">
        <input
          id="debug-logging"
          type="checkbox"
          checked={debugLogging}
          onchange={toggleDebugLogging}
        />
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <span class="row-label">Logs folder</span>
        <p class="row-help mono path">{logPath || "(no log folder)"}</p>
      </div>
      <div class="row-control">
        <button onclick={openLogsFolder}>
          <Icon name="folder_open" size={14} /> Open logs folder
        </button>
      </div>
    </div>
    {#if logsError}
      <p class="row-note">{logsError}</p>
    {/if}
  </section>

  <section class="card" id="experimental" aria-labelledby="experimental-title">
    <h2 id="experimental-title"><Icon name="science" size={18} /> Experimental</h2>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Screen view on the Remote tab" forId="screen-view">
          Shows a picture of the TV screen on the Remote tab, refreshed about once a second, so
          you can see what the remote buttons do. Like the remote, it needs the TV on the same
          network as this computer. Streaming apps that protect their video show black. The TV keeps capturing its screen
          while the Remote tab is open, which can slow it down a little.
        </HelpTip>
      </div>
      <div class="row-control">
        <input
          id="screen-view"
          type="checkbox"
          checked={uiPrefs.screenView}
          onchange={(e) => chooseScreenView((e.currentTarget as HTMLInputElement).checked)}
        />
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Performance & memory tuning on the Tweaks tab" forId="performance-tuning">
          <p>
            Turns on Beta memory and background-process controls on the Tweaks tab
            (<code>device_config</code> background process cap and app compaction, plus
            <code>activity_manager_constants</code>, <code>alarm_manager_constants</code>,
            and <code>jobscheduler</code> limits).
          </p>
          <p>
            Every change verifies live readback from the TV and includes a Reset action.
            <code>device_config</code> requires Android 10 or newer, and on some Google TV
            builds Google Play Services Phenotype sync may periodically reset
            <code>device_config</code> overrides back to defaults.
          </p>
        </HelpTip>
      </div>
      <div class="row-control">
        <input
          id="performance-tuning"
          type="checkbox"
          checked={uiPrefs.performanceTuning}
          onchange={(e) => choosePerformanceTuning((e.currentTarget as HTMLInputElement).checked)}
        />
      </div>
    </div>
  </section>

  <section class="card" id="about" aria-labelledby="about-title">
    <h2 id="about-title"><Icon name="info" size={18} /> About</h2>
    <div class="row">
      <div class="row-text">
        <span class="row-label">
          ATV Optimizer <span class="mono">{shell.currentVersion ? `v${shell.currentVersion}` : ""}</span>
        </span>
      </div>
      <div class="row-control">
        <button onclick={() => openUrl(RELEASES_PAGE)}>
          All releases <Icon name="open_in_new" size={14} />
        </button>
      </div>
    </div>
    <div class="row">
      <div class="row-text">
        <HelpTip label="Report a problem">
          Review this computer's diagnostics before sharing a bug report.
        </HelpTip>
      </div>
      <div class="row-control">
        <button onclick={() => shell.openBugReport()}>
          <Icon name="bug_report" size={14} /> Open bug report…
        </button>
      </div>
    </div>
  </section>
</div>

<style>
  .header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 1rem;
  }
  .header-title {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    min-width: 0;
  }
  .header-title h1 {
    margin: 0;
  }
  .settings {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    max-width: 52rem;
  }
  .card > h2:first-child {
    margin-bottom: 0.2rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem 1.5rem;
    padding: 0.85rem 0;
    border-top: 1px solid var(--border);
  }
  /* The title already draws a rule under itself. */
  h2 + .row {
    border-top: none;
    padding-top: 0.4rem;
  }
  .row:last-child {
    padding-bottom: 0;
  }
  .row-text {
    flex: 1 1 22rem;
    min-width: 0;
  }
  .row-label {
    display: block;
    font-weight: 550;
    font-size: 0.92rem;
  }
  .row-help {
    margin: 0.25rem 0 0;
    font-size: 0.8rem;
    line-height: 1.5;
    color: var(--fg-muted);
    max-width: 62ch;
  }
  .row-note {
    margin: 0.4rem 0 0;
    font-size: 0.8rem;
    color: var(--fg-secondary);
  }
  .row-control {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 0.5rem;
  }
  #scan-network {
    max-width: 100%;
    min-width: 0;
    text-overflow: ellipsis;
  }
  .row-control:has(#scan-network) {
    min-width: 0;
    max-width: 100%;
  }
  .row-control input[type="checkbox"] {
    width: 1.1rem;
    height: 1.1rem;
    accent-color: var(--accent-strong);
    cursor: pointer;
  }
  .row-control input[type="checkbox"]:disabled {
    cursor: not-allowed;
  }
  .path {
    word-break: break-all;
  }
  .support-id {
    font-family: var(--mono);
    font-size: 1rem;
    font-weight: 600;
    letter-spacing: 0.08em;
    padding: 0.2rem 0.55rem;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-inset);
    user-select: all;
  }
  .support-id.small-id {
    font-size: 0.82rem;
    padding: 0.05rem 0.35rem;
  }
  .support-none {
    font-size: 0.85rem;
    color: var(--fg-muted);
  }
  .send-confirm {
    margin: 0 0 0.6rem;
    padding: 0.8rem 0.9rem;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--bg-surface-2);
  }
  .send-title {
    margin: 0;
    font-weight: 600;
    font-size: 0.9rem;
  }
  .send-actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 0.7rem;
  }
  .sent {
    align-items: center;
    margin-bottom: 0.6rem;
  }
  .engine-choice {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1.1rem;
  }
  .engine-option {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.88rem;
    cursor: pointer;
  }
  .engine-option input {
    width: 1rem;
    height: 1rem;
    margin: 0;
    accent-color: var(--accent-strong);
    cursor: inherit;
  }
  .engine-option input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .engine-option.unavailable {
    color: var(--fg-muted);
    cursor: not-allowed;
  }
  .engine-fallback {
    display: flex;
    align-items: flex-start;
    gap: 0.4rem;
    max-width: 62ch;
  }
  .engine-fallback :global(.msr) {
    flex: none;
    margin-top: 0.1rem;
    color: var(--warn);
  }
  .inline-link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .inline-link:hover {
    text-decoration: underline;
  }
</style>
