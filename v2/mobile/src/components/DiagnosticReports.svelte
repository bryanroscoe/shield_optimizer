<script lang="ts">
  import { onDestroy } from "svelte";
  import HelpSheet from "./HelpSheet.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { api } from "../lib/api";
  import { formatSupport, matchContentLabel, type MediaCapabilities } from "../../../shared/media";
  import {
    connectionLabel,
    formatPingSummary,
    formatUptime,
  } from "../../../shared/diagnostics";
  import type {
    AppCrashSummary,
    CrashDigest,
    NetworkCheckReport,
    ResourceSample,
  } from "../lib/types";

  let {
    playback,
    resources,
    playbackBusy,
    resourceBusy,
    playbackError,
    resourceError,
    connected,
    onReadPlayback,
    onSampleResources,
    serial = "",
    generation = 0,
    onDeviceChanged = () => {},
    onToast = () => {},
  }: {
    playback: MediaCapabilities | null;
    resources: ResourceSample | null;
    playbackBusy: boolean;
    resourceBusy: boolean;
    playbackError: string;
    resourceError: string;
    connected: boolean;
    onReadPlayback: () => void;
    onSampleResources: () => void;
    serial?: string;
    generation?: number;
    onDeviceChanged?: () => void;
    onToast?: (message: string, type?: "success" | "error" | "info") => void;
  } = $props();

  let destroyed = false;
  let netCheck = $state<NetworkCheckReport | null>(null);
  let netCheckBusy = $state(false);
  let netCheckError = $state("");
  let netCheckRequest = 0;

  let crashDigest = $state<CrashDigest | null>(null);
  let crashBusy = $state(false);
  let crashError = $state("");
  let crashActionBusy = $state<string | null>(null);
  let crashActionMessage = $state("");
  let crashRequest = 0;
  let clearDataTarget = $state<{
    app: AppCrashSummary;
    serial: string;
    generation: number;
  } | null>(null);

  $effect(() => {
    void serial;
    void generation;
    ++netCheckRequest;
    ++crashRequest;
    netCheck = null;
    netCheckBusy = false;
    netCheckError = "";
    crashDigest = null;
    crashBusy = false;
    crashError = "";
    crashActionBusy = null;
    crashActionMessage = "";
    clearDataTarget = null;
  });

  onDestroy(() => {
    destroyed = true;
    ++netCheckRequest;
    ++crashRequest;
  });

  async function runNetworkCheck() {
    if (netCheckBusy || !connected || !serial) return;
    const reqSerial = serial;
    const reqGeneration = generation;
    const req = ++netCheckRequest;
    const current = () =>
      !destroyed &&
      req === netCheckRequest &&
      reqSerial === serial &&
      reqGeneration === generation &&
      connected;
    netCheckBusy = true;
    netCheckError = "";
    try {
      const result = await api.networkCheck(reqSerial);
      if (current()) netCheck = result;
    } catch (error) {
      if (current()) netCheckError = String(error);
    } finally {
      if (current()) netCheckBusy = false;
    }
  }

  async function scanCrashes() {
    if (crashBusy || !connected || !serial) return;
    const reqSerial = serial;
    const reqGeneration = generation;
    const req = ++crashRequest;
    const current = () =>
      !destroyed &&
      req === crashRequest &&
      reqSerial === serial &&
      reqGeneration === generation &&
      connected;
    crashBusy = true;
    crashError = "";
    crashActionMessage = "";
    try {
      const digest = await api.crashDigest(reqSerial);
      if (current()) crashDigest = digest;
    } catch (error) {
      if (current()) crashError = String(error);
    } finally {
      if (current()) crashBusy = false;
    }
  }

  async function forceStopCrasher(pkg: string) {
    if (crashActionBusy !== null || !connected || !serial) return;
    const reqSerial = serial;
    const reqGeneration = generation;
    const current = () =>
      !destroyed && reqSerial === serial && reqGeneration === generation && connected;
    crashActionBusy = pkg;
    crashActionMessage = "";
    try {
      const result = await api.forceStop(reqSerial, pkg);
      if (!current()) return;
      crashActionMessage = result.message || (result.ok ? `Force-stopped ${pkg}.` : `Couldn't force-stop ${pkg}.`);
      onToast(crashActionMessage, result.ok ? "success" : "error");
      if (result.ok) onDeviceChanged();
    } catch (error) {
      if (current()) {
        crashActionMessage = String(error);
        onToast(crashActionMessage, "error");
      }
    } finally {
      if (!destroyed && reqSerial === serial && reqGeneration === generation) {
        crashActionBusy = null;
      }
    }
  }

  function askClearData(app: AppCrashSummary) {
    if (
      crashActionBusy !== null ||
      !connected ||
      !serial ||
      app.system ||
      app.protected ||
      !app.can_clear_data
    ) {
      return;
    }
    clearDataTarget = { app, serial, generation };
  }

  async function confirmClearData() {
    const target = clearDataTarget;
    clearDataTarget = null;
    if (
      !target ||
      target.app.system ||
      target.app.protected ||
      !target.app.can_clear_data ||
      target.serial !== serial ||
      target.generation !== generation ||
      !connected
    ) {
      return;
    }
    const current = () =>
      !destroyed && target.serial === serial && target.generation === generation && connected;
    crashActionBusy = target.app.package;
    crashActionMessage = "";
    try {
      const result = await api.clearAppData(target.serial, target.app.package);
      if (!current()) return;
      crashActionMessage = result.message || (result.ok ? `Cleared data for ${target.app.package}.` : "Couldn't clear data.");
      onToast(crashActionMessage, result.ok ? "success" : "error");
      if (result.ok) onDeviceChanged();
    } catch (error) {
      if (current()) {
        crashActionMessage = String(error);
        onToast(crashActionMessage, "error");
      }
    } finally {
      if (!destroyed && target.serial === serial && target.generation === generation) {
        crashActionBusy = null;
      }
    }
  }

  // Keep the report's existing unit conversion and precision unchanged.
  const rate = (value: number | null) => value == null ? "Unavailable" : `${(value / 1024).toFixed(1)} KiB/s`;
</script>

<div class="reports">
  <section class="report-card" aria-label="Playback report">
    <header class="report-header">
      <h3>Playback report</h3>
      <button class="report-action" disabled={playbackBusy || resourceBusy || !connected} onclick={onReadPlayback}>{playbackBusy ? "Reading…" : "Read playback report"}</button>
    </header>
    <p class="report-note">Reported capabilities only, not a playback test.</p>
    <HelpSheet title="Playback limits"><p class="report-note">Actual decoding and passthrough depend on the app, the video, and the connected display or receiver.</p></HelpSheet>
    {#if playbackError}<p class="error" role="alert">{playbackError}</p>{/if}
    {#if playback}
      <section class="report-group" aria-label="Video decoders">
        <h4>Video decoders</h4>
        <dl class="report-facts">
          {#each playback.video as format (format.mime)}
            <div class="fact"><dt>{format.label}</dt><dd>{formatSupport(format).label}</dd></div>
          {/each}
        </dl>
      </section>
      <section class="report-group" aria-label="Display capabilities">
        <h4>Display</h4>
        <dl class="report-facts">
          <div class="fact"><dt>Reported HDR</dt><dd>{playback.hdr_types.length ? playback.hdr_types.join(", ") : "Not reported"}</dd></div>
          <div class="fact"><dt>Display modes</dt><dd>
            {#if playback.modes.length}
              <ul class="mode-list" aria-label="Reported display modes">
                {#each playback.modes as mode}
                  <li><span class="mono">{mode.width}×{mode.height} @ {mode.fps} Hz</span>{#if mode.active}<span class="active-mode">(active)</span>{/if}</li>
                {/each}
              </ul>
            {:else}Not reported{/if}
          </dd></div>
        </dl>
      </section>
      <section class="report-group" aria-label="Audio and frame-rate policy">
        <h4>Audio &amp; frame rate</h4>
        <dl class="report-facts">
          <div class="fact"><dt>Surround policy</dt><dd>{playback.audio.mode === "unset" ? "Default / unset" : playback.audio.mode}</dd></div>
          <div class="fact"><dt>Manual formats</dt><dd>{playback.audio.enabled_formats.join(", ") || "None / unset"}</dd></div>
          <div class="fact"><dt>Frame-rate policy</dt><dd>{playback.match_content_frame_rate == null ? "Default / unset" : (matchContentLabel[playback.match_content_frame_rate] ?? `Unknown (${playback.match_content_frame_rate})`)}</dd></div>
        </dl>
      </section>
      {#if playback.verdicts.length}
        <section class="report-group" aria-label="Playback interpretation">
          <h4>Interpretation</h4>
          <div class="verdict-list">
            {#each playback.verdicts as verdict}
              <article class="verdict" class:warn={verdict.level === "warn"}>
                <h5>{verdict.title}</h5><p>{verdict.detail}</p>
              </article>
            {/each}
          </div>
        </section>
      {/if}
    {/if}
  </section>

  <section class="report-card" aria-label="Resource sample">
    <header class="report-header">
      <h3>CPU &amp; network</h3>
      <button class="report-action" disabled={resourceBusy || playbackBusy || !connected} onclick={onSampleResources}>{resourceBusy ? "Sampling…" : "Sample resources"}</button>
    </header>
    <HelpSheet title="How samples are measured"><p class="report-note">Takes one sample on the TV per tap. Network interfaces are listed separately because VPN traffic can also show up on the Wi-Fi or Ethernet interface.</p></HelpSheet>
    {#if resourceError}<p class="error" role="alert">{resourceError}</p>{/if}
    {#if resources}
      <dl class="sample-summary">
        <div><dt>CPU use</dt><dd class="mono">{resources.cpu_percent == null ? "Unavailable" : `${resources.cpu_percent.toFixed(1)}%`}</dd></div>
        <div><dt>Sample duration</dt><dd class="mono">{resources.interval_ms == null ? "Unavailable" : `${(resources.interval_ms / 1000).toFixed(2)} s`}</dd></div>
      </dl>
      {#if resources.interfaces.length}
        <section class="report-group" aria-label="Network interfaces">
          <h4>Network interfaces</h4>
          <ul class="network-list">
            {#each resources.interfaces as network, i (i)}
              <li class="network-interface" aria-label={`Interface ${network.name}`}>
                <h5 class="mono">{network.name}</h5>
                <dl class="network-rates">
                  <div><dt>Receive</dt><dd class="mono">{rate(network.rx_bytes_per_s)}</dd></div>
                  <div><dt>Send</dt><dd class="mono">{rate(network.tx_bytes_per_s)}</dd></div>
                </dl>
              </li>
            {/each}
          </ul>
        </section>
      {:else}<p class="report-note">No network stats available.</p>{/if}
    {/if}
  </section>

  <section class="report-card" aria-label="Buffering network check">
    <header class="report-header">
      <h3 class="inline-heading"><span class="msr heading-icon" aria-hidden="true">wifi_find</span>Why is it buffering?</h3>
      <button class="report-action" disabled={netCheckBusy || !connected || !serial} onclick={runNetworkCheck}>
        {netCheckBusy ? "Checking…" : netCheck ? "Run check again" : "Run buffering check"}
      </button>
    </header>
    <HelpSheet title="How the network check works">
      <p class="report-note">Runs one read-only batch over ADB: Wi-Fi link speed and RSSI, default route, 5x router and 1.1.1.1 pings, hostname lookup, and Private DNS mode. Pinpoints one bottleneck without leaving anything running on the TV.</p>
    </HelpSheet>
    {#if netCheckError}<p class="error" role="alert">{netCheckError}</p>{/if}
    {#if netCheck}
      <article class={`verdict net-verdict net-verdict--${netCheck.verdict.severity}`} role="status">
        <h5 class="inline-heading">
          <span class="msr" aria-hidden="true">{netCheck.verdict.severity === "ok" ? "check_circle" : netCheck.verdict.severity === "unknown" ? "info" : "warning"}</span>
          {netCheck.verdict.headline}
        </h5>
        <p>{netCheck.verdict.detail}</p>
      </article>
      <dl class="report-facts">
        <div class="fact"><dt>Connection</dt><dd>{connectionLabel(netCheck.connection, netCheck.interface)}</dd></div>
        {#if netCheck.wifi}
          <div class="fact"><dt>Wi-Fi link</dt><dd class="mono">{netCheck.wifi.rssi_dbm} dBm{#if netCheck.wifi.link_speed_mbps != null} · {netCheck.wifi.link_speed_mbps} Mbps{/if}{#if netCheck.wifi.band} · {netCheck.wifi.band}{/if}</dd></div>
        {/if}
        <div class="fact"><dt>Router{netCheck.gateway_ip ? ` (${netCheck.gateway_ip})` : ""}</dt><dd class="mono">{formatPingSummary(netCheck.gateway_ping)}</dd></div>
        <div class="fact"><dt>Internet (1.1.1.1)</dt><dd class="mono">{formatPingSummary(netCheck.internet_ping)}</dd></div>
        <div class="fact"><dt>DNS ({netCheck.dns.host})</dt><dd>{netCheck.dns.resolved ? `Resolved${netCheck.dns.resolved_ip ? ` (${netCheck.dns.resolved_ip})` : ""}` : (netCheck.dns.error ?? "Failed")}</dd></div>
        <div class="fact"><dt>Private DNS</dt><dd>{netCheck.private_dns_mode ?? "default"}{netCheck.private_dns_specifier ? ` (${netCheck.private_dns_specifier})` : ""}</dd></div>
      </dl>
    {/if}
  </section>

  <section class="report-card" aria-label="Crashes and freezes">
    <header class="report-header">
      <h3 class="inline-heading"><span class="msr heading-icon" aria-hidden="true">bug_report</span>Crashes &amp; freezes</h3>
      <button class="report-action" disabled={crashBusy || !connected || !serial} onclick={scanCrashes}>
        {crashBusy ? "Scanning…" : crashDigest ? "Rescan crashes" : "Scan crashes"}
      </button>
    </header>
    <HelpSheet title="About crashes and Clear Data">
      <p class="report-note">Reads Android dropbox crash and ANR (freeze) logs alongside TV uptime. Force Stop ends a stuck app right now; Clear Data appears only for confirmed third-party, non-protected apps and asks before erasing app logins and cache.</p>
    </HelpSheet>
    {#if crashError}<p class="error" role="alert">{crashError}</p>{/if}
    {#if crashDigest}
      <dl class="sample-summary">
        <div><dt>TV uptime</dt><dd class="mono">{formatUptime(crashDigest.uptime_seconds)}</dd></div>
        <div><dt>Records since</dt><dd class="mono">{crashDigest.oldest_dropbox_date ?? "Unavailable"}</dd></div>
      </dl>
      {#if crashDigest.uptime_long}
        <article class="verdict net-verdict net-verdict--warn" role="status">
          <h5 class="inline-heading"><span class="msr" aria-hidden="true">info</span>Long uptime notice</h5>
          <p>This TV has been running for {crashDigest.uptime_days ?? 14}+ days without a restart. A quick reboot often clears lingering sluggishness or freezes.</p>
        </article>
      {/if}
      {#if !crashDigest.dropbox_available}
        <p class="report-note">Dropbox crash history is unavailable on this TV (restricted permission or disabled service).</p>
      {:else if crashDigest.apps.length === 0}
        <p class="report-note">No recent app crashes or freezes recorded.</p>
      {:else}
        <ul class="crash-list">
          {#each crashDigest.apps as app (app.package)}
            <li class="crash-row">
              <div class="crash-meta">
                <span class="mono crash-pkg">{app.package}</span>
                <span class="crash-counts">
                  {app.crashes} crash{app.crashes === 1 ? "" : "es"} · {app.anrs} freeze{app.anrs === 1 ? "" : "s"}
                  {#if app.system} · system{/if}
                  {#if app.protected} · protected{/if}
                  {#if app.last_seen} · <span class="mono">{app.last_seen}</span>{/if}
                </span>
              </div>
              <div class="crash-actions">
                <button class="crash-btn" disabled={crashActionBusy !== null || !connected} onclick={() => forceStopCrasher(app.package)}>
                  <span class="msr" aria-hidden="true">stop_circle</span>
                  <span>{crashActionBusy === app.package ? "Working…" : "Force Stop"}</span>
                </button>
                {#if app.can_clear_data && !app.system && !app.protected}
                  <button class="crash-btn danger" disabled={crashActionBusy !== null || !connected} onclick={() => askClearData(app)}>
                    <span class="msr" aria-hidden="true">delete</span>
                    <span>Clear Data</span>
                  </button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
      {#if crashActionMessage}<p class="report-note mono" role="status">{crashActionMessage}</p>{/if}
    {/if}
  </section>
</div>

<ConfirmDialog
  open={clearDataTarget !== null}
  icon="delete"
  danger
  title={clearDataTarget ? `Clear data for ${clearDataTarget.app.package}?` : "Clear app data?"}
  message="This permanently erases logins, settings, and downloaded files for this app. It cannot be undone (the app stays installed)."
  confirmLabel="Clear Data"
  onConfirm={confirmClearData}
  onCancel={() => (clearDataTarget = null)}
/>

<style>
  .reports { margin-top: 16px; display: flex; flex-direction: column; gap: 16px; min-width: 0; }
  .report-card { padding: 16px; border: 1px solid var(--line); border-radius: 18px; background: var(--surface); display: flex; flex-direction: column; gap: 16px; min-width: 0; overflow-wrap: anywhere; }
  .report-header { display: flex; flex-direction: column; align-items: stretch; gap: 12px; }
  h3 { margin: 0; font-size: 1.0625rem; line-height: 1.35; color: var(--text); }
  .report-action { min-height: 44px; padding: 10px 14px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface-2); color: var(--accent); font-family: var(--sans); font-size: .875rem; line-height: 1.5; text-align: center; cursor: pointer; overflow-wrap: anywhere; }
  .report-action:disabled { opacity: .55; cursor: default; }
  .report-action:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .report-note, .error { margin: 0; font-size: .875rem; line-height: 1.55; }
  .report-note { color: var(--muted); }
  .report-group { border-top: 1px solid var(--line); padding-top: 14px; min-width: 0; }
  h4 { margin: 0 0 12px; font-size: .9375rem; line-height: 1.4; color: var(--text-soft); }
  .report-facts, .sample-summary, .network-rates { margin: 0; }
  .report-facts { display: grid; gap: 14px; }
  .fact { min-width: 0; }
  dt { font-size: .8125rem; line-height: 1.4; color: var(--muted); }
  dd { margin: 4px 0 0; font-size: .9375rem; line-height: 1.55; color: var(--text); overflow-wrap: anywhere; min-width: 0; }
  .mode-list, .network-list { padding: 0; margin: 0; list-style: none; }
  .mode-list { display: grid; gap: 8px; }
  .mode-list li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 8px; min-width: 0; }
  .mode-list .mono { min-width: 0; overflow-wrap: anywhere; }
  .active-mode { color: var(--accent); font-size: .8125rem; }
  .verdict-list { display: grid; gap: 10px; }
  .verdict { padding: 12px; border: 1px solid var(--line); border-radius: 12px; min-width: 0; }
  h5 { margin: 0; font-size: .875rem; line-height: 1.45; color: var(--text-soft); overflow-wrap: anywhere; }
  .verdict.warn { border-left: 3px solid var(--amber); }
  .verdict.warn h5 { color: var(--amber); }
  .verdict p { margin: 6px 0 0; font-size: .875rem; line-height: 1.55; color: var(--text-soft); }
  .sample-summary, .network-rates { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr)); gap: 12px; }
  .sample-summary > div { background: var(--surface-2); padding: 12px; border-radius: 12px; min-width: 0; }
  .sample-summary dd { font-size: 1.125rem; }
  .network-list { display: grid; gap: 12px; }
  .network-interface { background: var(--surface-2); padding: 12px; border-radius: 12px; min-width: 0; }
  .network-rates { margin-top: 10px; }
  .inline-heading { display: inline-flex; align-items: center; gap: 8px; }
  .heading-icon { font-size: 19px; color: var(--teal); }
  .net-verdict--ok { border-color: color-mix(in srgb, var(--accent) 45%, transparent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .net-verdict--ok h5 { color: var(--accent); }
  .net-verdict--warn { border-color: color-mix(in srgb, var(--amber) 45%, transparent); background: color-mix(in srgb, var(--amber) 10%, transparent); }
  .net-verdict--warn h5 { color: var(--amber); }
  .net-verdict--problem { border-color: color-mix(in srgb, var(--danger) 45%, transparent); background: color-mix(in srgb, var(--danger) 10%, transparent); }
  .net-verdict--problem h5 { color: var(--danger); }
  .crash-list { padding: 0; margin: 0; list-style: none; display: grid; gap: 10px; }
  .crash-row { padding: 12px; border-radius: 12px; border: 1px solid var(--line); background: var(--surface-2); display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .crash-meta { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .crash-pkg { font-size: .875rem; font-weight: 600; color: var(--text); overflow-wrap: anywhere; }
  .crash-counts { font-size: .75rem; color: var(--muted); overflow-wrap: anywhere; }
  .crash-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .crash-btn { display: inline-flex; align-items: center; gap: 6px; min-height: 44px; padding: 8px 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); color: var(--text); font-family: var(--sans); font-size: .8125rem; font-weight: 600; cursor: pointer; }
  .crash-btn .msr { font-size: 17px; }
  .crash-btn.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, transparent); }
  .crash-btn:disabled { opacity: .55; cursor: default; }
</style>
