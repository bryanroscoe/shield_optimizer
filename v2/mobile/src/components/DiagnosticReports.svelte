<script lang="ts">
  import { onDestroy } from "svelte";
  import HelpSheet from "./HelpSheet.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import DisabledUpdatesCard from "./DisabledUpdatesCard.svelte";
  import { api } from "../lib/api";
  import {
    formatSupport,
    matchContentLabel,
    surroundLabel,
    type MediaCapabilities,
  } from "../../../shared/media";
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
    reclaimBusy = $bindable(false),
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
    reclaimBusy?: boolean;
  } = $props();

  let destroyed = false;
  let netCheck = $state<NetworkCheckReport | null>(null);
  let netCheckBusy = $state(false);
  let netCheckError = $state("");
  let netCheckRequest = 0;

  let crashDigest = $state<CrashDigest | null>(null);
  let crashBusy = $state(false);
  let crashError = $state("");
  let crashActionBusy = $state<{ pkg: string; action: "stop" | "clear" } | null>(null);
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
    crashActionBusy = { pkg, action: "stop" };
    crashActionMessage = "";
    try {
      const result = await api.forceStop(reqSerial, pkg);
      if (!current()) return;
      crashActionMessage = result.message || (result.ok ? `Stopped ${pkg}.` : `Couldn't stop ${pkg}.`);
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
    crashActionBusy = { pkg: target.app.package, action: "clear" };
    crashActionMessage = "";
    try {
      const result = await api.clearAppData(target.serial, target.app.package);
      if (!current()) return;
      crashActionMessage = result.message || (result.ok ? `Cleared data for ${target.app.package}.` : `Couldn't clear data for ${target.app.package}.`);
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

<span class="section-label reports-heading">On-demand checks</span>
<div class="reports">
  <section class="report-card" aria-label="Playback report">
    <header class="report-header">
      <span class="msr heading-icon" aria-hidden="true">play_circle</span>
      <div class="report-title">
        <h3>Playback report</h3>
        <p class="report-sub">Shows what the TV reports. No playback test is run.</p>
      </div>
      <HelpSheet compact title="About playback support">
        <p class="report-note">
          A format can appear here and still fail to play. The app, video, display and audio
          receiver all affect what works. Some apps also handle sound differently when sending it to
          a receiver.
        </p>
      </HelpSheet>
      <button
        type="button"
        class="chip-action report-run"
        disabled={playbackBusy || resourceBusy || !connected}
        aria-label={playback ? "Read playback report again" : "Read playback report"}
        onclick={onReadPlayback}
      >
        <span class="chip-face">{playbackBusy ? "Reading…" : playback ? "Read again" : "Read"}</span>
      </button>
    </header>
    {#if playbackError || playback}
      <div class="report-body">
        {#if playbackError}<p class="error" role="alert">{playbackError}</p>{/if}
        {#if playback}
          <section class="report-group" aria-label="Video decoders">
            <h4>Video formats</h4>
            <dl class="report-facts">
              {#each playback.video as format (format.mime)}
                <div class="fact"><dt>{format.label}</dt><dd>{formatSupport(format).label}</dd></div>
              {/each}
            </dl>
          </section>
          <section class="report-group" aria-label="Display capabilities">
            <h4>Display</h4>
            <dl class="report-facts">
              <div class="fact"><dt>HDR formats</dt><dd>{playback.hdr_types.length ? playback.hdr_types.join(", ") : "Not reported"}</dd></div>
              <div class="fact"><dt>Display modes</dt><dd>
                {#if playback.modes.length}
                  <ul class="mode-list" aria-label="Reported display modes">
                    {#each playback.modes as mode}
                      <li><span class="mono">{mode.width}×{mode.height} · {mode.fps} Hz</span>{#if mode.active}<span class="active-mode">(current)</span>{/if}</li>
                    {/each}
                  </ul>
                {:else}Not reported{/if}
              </dd></div>
            </dl>
          </section>
          <section class="report-group" aria-label="Audio and frame-rate policy">
            <h4>Audio &amp; frame rate</h4>
            <dl class="report-facts">
              <div class="fact"><dt>Surround sound</dt><dd>{surroundLabel[playback.audio.mode] ?? playback.audio.mode}</dd></div>
              <div class="fact"><dt>Selected formats</dt><dd>{playback.audio.enabled_formats.join(", ") || "None listed"}</dd></div>
              <div class="fact"><dt>Match frame rate</dt><dd>{playback.match_content_frame_rate == null ? "Default" : (matchContentLabel[playback.match_content_frame_rate] ?? `Unknown (${playback.match_content_frame_rate})`)}</dd></div>
            </dl>
          </section>
          {#if playback.verdicts.length}
            <section class="report-group" aria-label="Playback interpretation">
              <h4>What this means</h4>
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
      </div>
    {/if}
  </section>

  <section class="report-card" aria-label="Resource sample">
    <header class="report-header">
      <span class="msr heading-icon" aria-hidden="true">speed</span>
      <div class="report-title">
        <h3>CPU &amp; network</h3>
      </div>
      <HelpSheet compact title="About this sample">
        <p class="report-note">
          Each tap measures CPU use and network activity for a short time. These are the TV's
          current transfer rates. They don't measure your internet speed.
        </p>
        <p class="report-note">
          A VPN can count the same traffic as Wi-Fi or Ethernet. Don't add those rates together.
        </p>
      </HelpSheet>
      <button
        type="button"
        class="chip-action report-run"
        disabled={resourceBusy || playbackBusy || !connected}
        aria-label={resources ? "Sample CPU and network activity again" : "Sample CPU and network activity"}
        onclick={onSampleResources}
      >
        <span class="chip-face">{resourceBusy ? "Sampling…" : resources ? "Sample again" : "Sample"}</span>
      </button>
    </header>
    {#if resourceError || resources}
      <div class="report-body">
        {#if resourceError}<p class="error" role="alert">{resourceError}</p>{/if}
        {#if resources}
          <dl class="sample-summary">
            <div><dt>CPU use</dt><dd class="mono">{resources.cpu_percent == null ? "Unavailable" : `${resources.cpu_percent.toFixed(1)}%`}</dd></div>
            <div><dt>Measured over</dt><dd class="mono">{resources.interval_ms == null ? "Unavailable" : `${(resources.interval_ms / 1000).toFixed(2)} s`}</dd></div>
          </dl>
          {#if resources.interfaces.length}
            <section class="report-group" aria-label="Network interfaces">
              <h4>Connections</h4>
              <ul class="network-list">
                {#each resources.interfaces as network, i (i)}
                  <li class="network-interface" aria-label={`Connection ${network.name}`}>
                    <h5 class="mono">{network.name}</h5>
                    <dl class="network-rates">
                      <div><dt>Incoming</dt><dd class="mono">{rate(network.rx_bytes_per_s)}</dd></div>
                      <div><dt>Outgoing</dt><dd class="mono">{rate(network.tx_bytes_per_s)}</dd></div>
                    </dl>
                  </li>
                {/each}
              </ul>
            </section>
          {:else}<p class="report-note">The TV didn't report network activity.</p>{/if}
        {/if}
      </div>
    {/if}
  </section>

  <section class="report-card" aria-label="Buffering network check">
    <header class="report-header">
      <span class="msr heading-icon" aria-hidden="true">wifi_find</span>
      <div class="report-title">
        <h3>Why is it buffering?</h3>
        <p class="report-sub">Check the TV's connection.</p>
      </div>
      <HelpSheet compact title="What this checks">
        <p class="report-note">
          The TV checks its Wi-Fi signal and connection speed, then tries to reach your router and
          an internet address five times each. The internet check uses 1.1.1.1.
        </p>
        <p class="report-note">
          It also checks whether the TV can find www.google.com and reads its Private DNS setting.
          DNS helps the TV find websites by name.
        </p>
        <p class="report-note">
          The check changes nothing and stops when it's done. A streaming app or service can still
          buffer even if the connection looks good.
        </p>
      </HelpSheet>
      <button
        type="button"
        class="chip-action report-run"
        disabled={netCheckBusy || !connected || !serial}
        aria-label={netCheck ? "Check for buffering problems again" : "Check for buffering problems"}
        onclick={runNetworkCheck}
      >
        <span class="chip-face">{netCheckBusy ? "Checking…" : netCheck ? "Check again" : "Check"}</span>
      </button>
    </header>
    {#if netCheckError || netCheck}
      <div class="report-body">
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
              <div class="fact"><dt>Wi-Fi signal &amp; speed</dt><dd class="mono">{netCheck.wifi.rssi_dbm} dBm{#if netCheck.wifi.link_speed_mbps != null} · {netCheck.wifi.link_speed_mbps} Mbps{/if}{#if netCheck.wifi.band} · {netCheck.wifi.band}{/if}</dd></div>
            {/if}
            <div class="fact"><dt>Router{netCheck.gateway_ip ? ` (${netCheck.gateway_ip})` : ""}</dt><dd class="mono">{formatPingSummary(netCheck.gateway_ping)}</dd></div>
            <div class="fact"><dt>Internet</dt><dd class="mono">{formatPingSummary(netCheck.internet_ping)}</dd></div>
            <div class="fact"><dt>Website lookup ({netCheck.dns.host})</dt><dd>{netCheck.dns.resolved ? `Found${netCheck.dns.resolved_ip ? ` (${netCheck.dns.resolved_ip})` : ""}` : (netCheck.dns.error ?? "Couldn't find the address")}</dd></div>
            <div class="fact"><dt>Private DNS</dt><dd>{netCheck.private_dns_mode ?? "Default"}{netCheck.private_dns_specifier ? ` (${netCheck.private_dns_specifier})` : ""}</dd></div>
          </dl>
        {/if}
      </div>
    {/if}
  </section>

  <section class="report-card" aria-label="Crashes and freezes">
    <header class="report-header">
      <span class="msr heading-icon" aria-hidden="true">bug_report</span>
      <div class="report-title">
        <h3>Crashes &amp; freezes</h3>
        <p class="report-sub">See which apps stopped responding.</p>
      </div>
      <HelpSheet compact title="About crashes and freezes">
        <p class="report-note">
          This reads the crash and freeze records Android still has. Older records may be missing.
        </p>
        <p class="report-note">
          Force Stop closes the app immediately. You can open it again.
        </p>
        <p class="report-note">
          Clear Data permanently erases the app's logins, settings and downloads. It's available
          only for verified non-system apps that aren't Protected. You'll be asked first.
        </p>
      </HelpSheet>
      <button
        type="button"
        class="chip-action report-run"
        disabled={crashBusy || !connected || !serial}
        aria-label={crashDigest ? "Rescan crashes and freezes" : "Scan crashes and freezes"}
        onclick={scanCrashes}
      >
        <span class="chip-face">{crashBusy ? "Scanning…" : crashDigest ? "Rescan" : "Scan"}</span>
      </button>
    </header>
    {#if crashError || crashDigest}
      <div class="report-body">
        {#if crashError}<p class="error" role="alert">{crashError}</p>{/if}
        {#if crashDigest}
          <dl class="sample-summary">
            <div><dt>Time since restart</dt><dd class="mono">{formatUptime(crashDigest.uptime_seconds)}</dd></div>
            <div><dt>Oldest record</dt><dd class="mono">{crashDigest.oldest_dropbox_date ?? "Unavailable"}</dd></div>
          </dl>
          {#if crashDigest.uptime_long}
            <article class="verdict net-verdict net-verdict--warn" role="status">
              <h5 class="inline-heading"><span class="msr" aria-hidden="true">info</span>Try restarting the TV</h5>
              <p>It's been at least {crashDigest.uptime_days ?? 14} days since the last restart. Restarting may help with slowdowns or freezes.</p>
            </article>
          {/if}
          {#if !crashDigest.dropbox_available}
            <p class="report-note">Can't read crash history on this TV. Android may restrict access or have recording turned off.</p>
          {:else if crashDigest.apps.length === 0}
            <p class="report-note">No recent crashes or freezes recorded.</p>
          {:else}
            <ul class="crash-list">
              {#each crashDigest.apps as app (app.package)}
                <li class="crash-row">
                  <div class="crash-meta">
                    <span class="mono crash-pkg">{app.package}</span>
                    <span class="crash-counts">
                      {app.crashes} crash{app.crashes === 1 ? "" : "es"} · {app.anrs} freeze{app.anrs === 1 ? "" : "s"}
                      {#if app.system} · System app{/if}
                      {#if app.protected} · Protected{/if}
                      {#if app.last_seen} · <span class="mono">Last seen {app.last_seen}</span>{/if}
                    </span>
                  </div>
                  <div class="crash-actions">
                    <button
                      type="button"
                      class="crash-btn"
                      disabled={crashActionBusy !== null || !connected}
                      onclick={() => forceStopCrasher(app.package)}
                    >
                      <span class="msr" aria-hidden="true">stop_circle</span>
                      <span>{crashActionBusy?.pkg === app.package && crashActionBusy.action === "stop" ? "Stopping…" : "Force Stop"}</span>
                    </button>
                    {#if app.can_clear_data && !app.system && !app.protected}
                      <button
                        type="button"
                        class="crash-btn danger"
                        disabled={crashActionBusy !== null || !connected}
                        onclick={() => askClearData(app)}
                      >
                        <span class="msr" aria-hidden="true">delete</span>
                        <span>{crashActionBusy?.pkg === app.package && crashActionBusy.action === "clear" ? "Clearing…" : "Clear Data"}</span>
                      </button>
                    {/if}
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
          {#if crashActionMessage}<p class="report-note mono" role="status">{crashActionMessage}</p>{/if}
        {/if}
      </div>
    {/if}
  </section>

  <DisabledUpdatesCard
    {serial}
    {generation}
    {connected}
    {onDeviceChanged}
    {onToast}
    bind:reclaimBusy
  />
</div>

<ConfirmDialog
  open={clearDataTarget !== null}
  icon="delete"
  danger
  title={clearDataTarget ? `Clear data for ${clearDataTarget.app.package}?` : "Clear app data?"}
  warning="This permanently erases this app's logins, settings and downloads. You can't undo it."
  message="The app stays installed. You'll need to set it up again."
  confirmLabel="Clear Data"
  onConfirm={confirmClearData}
  onCancel={() => (clearDataTarget = null)}
/>

<style>
  .reports-heading { display: block; margin-top: 18px; margin-bottom: 10px; }
  .reports { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .report-card { padding: 12px 14px; border: 1px solid var(--line); border-radius: 16px; background: var(--surface); display: flex; flex-direction: column; gap: 12px; min-width: 0; overflow-wrap: anywhere; }
  /* Wrapped rows clear the help button, whose touch area is taller than its row. */
  .report-header { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 8px; }
  .heading-icon { font-size: 19px; color: var(--teal); flex: none; }
  .report-title { flex: 1 1 9rem; min-width: 0; }
  h3 { margin: 0; font-size: 1.0625rem; line-height: 1.3; color: var(--text); }
  .report-sub { margin: 2px 0 0; font-size: .75rem; line-height: 1.35; color: var(--muted); }
  .report-run { margin-left: auto; }
  .report-body { border-top: 1px solid var(--line); padding-top: 12px; display: flex; flex-direction: column; gap: 12px; min-width: 0; }
  .report-note, .error { margin: 0; font-size: .875rem; line-height: 1.5; }
  .report-note { color: var(--muted); }
  .report-group { border-top: 1px solid var(--line); padding-top: 12px; min-width: 0; }
  .report-group:first-child { border-top: 0; padding-top: 0; }
  h4 { margin: 0 0 8px; font-size: .9375rem; line-height: 1.35; color: var(--text-soft); }
  .report-facts, .sample-summary, .network-rates { margin: 0; }
  .report-facts { display: grid; gap: 10px; }
  .fact { min-width: 0; }
  dt { font-size: .8125rem; line-height: 1.35; color: var(--muted); }
  dd { margin: 2px 0 0; font-size: .9375rem; line-height: 1.45; color: var(--text); overflow-wrap: anywhere; min-width: 0; }
  .mode-list, .network-list { padding: 0; margin: 0; list-style: none; }
  .mode-list { display: grid; gap: 6px; }
  .mode-list li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 8px; min-width: 0; }
  .mode-list .mono { min-width: 0; overflow-wrap: anywhere; }
  .active-mode { color: var(--accent); font-size: .8125rem; }
  .verdict-list { display: grid; gap: 8px; }
  .verdict { padding: 10px 12px; border: 1px solid var(--line); border-radius: 12px; min-width: 0; }
  h5 { margin: 0; font-size: .875rem; line-height: 1.4; color: var(--text-soft); overflow-wrap: anywhere; }
  .verdict.warn { border-left: 3px solid var(--amber); }
  .verdict.warn h5 { color: var(--amber); }
  .verdict p { margin: 4px 0 0; font-size: .875rem; line-height: 1.45; color: var(--text-soft); }
  .sample-summary, .network-rates { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr)); gap: 10px; }
  .sample-summary > div { background: var(--surface-2); padding: 10px 12px; border-radius: 12px; min-width: 0; }
  .sample-summary dd { font-size: 1.125rem; }
  .network-list { display: grid; gap: 8px; }
  .network-interface { background: var(--surface-2); padding: 10px 12px; border-radius: 12px; min-width: 0; }
  .network-rates { margin-top: 8px; }
  .inline-heading { display: inline-flex; align-items: center; gap: 6px; }
  .net-verdict--ok { border-color: color-mix(in srgb, var(--accent) 45%, transparent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .net-verdict--ok h5 { color: var(--accent); }
  .net-verdict--warn { border-color: color-mix(in srgb, var(--amber) 45%, transparent); background: color-mix(in srgb, var(--amber) 10%, transparent); }
  .net-verdict--warn h5 { color: var(--amber); }
  .net-verdict--problem { border-color: color-mix(in srgb, var(--danger) 45%, transparent); background: color-mix(in srgb, var(--danger) 10%, transparent); }
  .net-verdict--problem h5 { color: var(--danger); }
  .crash-list { padding: 0; margin: 0; list-style: none; display: grid; gap: 8px; }
  .crash-row { padding: 10px; border-radius: 12px; border: 1px solid var(--line); background: var(--surface-2); display: flex; flex-direction: row; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 10px; min-width: 0; }
  .crash-meta { flex: 1 1 12rem; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .crash-pkg { font-size: .875rem; font-weight: 600; color: var(--text); overflow-wrap: anywhere; }
  .crash-counts { font-size: .75rem; color: var(--muted); overflow-wrap: anywhere; }
  .crash-actions { display: flex; flex-wrap: wrap; gap: 6px; }
  .crash-btn { display: inline-flex; align-items: center; gap: 5px; min-height: 44px; padding: 6px 10px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface); color: var(--text); font-family: var(--sans); font-size: .8125rem; font-weight: 600; cursor: pointer; }
  .crash-btn .msr { font-size: 17px; }
  .crash-btn.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 40%, transparent); }
  .crash-btn:disabled { opacity: .55; cursor: default; }
  .report-run .chip-face { font-size: .875rem; }
</style>
