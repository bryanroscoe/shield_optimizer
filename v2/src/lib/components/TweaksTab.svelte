<script lang="ts">
  import HelpDetails from "$lib/components/HelpDetails.svelte";
  import HelpTip from "$lib/components/HelpTip.svelte";
  import { onMount, onDestroy } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { api } from "$lib/api";
  import { confirmAction } from "$lib/confirm";
  import { uiPrefs } from "$lib/ui-prefs.svelte";
  import type {
    TweaksState,
    SettingNamespace,
    DisplayScalePreset,
    CurrentDisplayScaling,
    PrivateDnsState,
    PerformanceTuningAction,
    PerformanceTuningState,
    TuningToggleState,
  } from "$lib/types";

  let { serial, onSettingsChanged }: { serial: string; onSettingsChanged?: () => void } = $props();
  let alive = true;
  onDestroy(() => { alive = false; });

  let tweaks = $state<TweaksState | null>(null);
  let tweaksLoading = $state(false);
  let tweaksErr = $state<string | null>(null);
  let tweaksActionBusy = $state<string | null>(null);
  let tweaksActionMessage = $state<string>("");
  let displayScaleBusy = $state<DisplayScalePreset | null>(null);
  let displayScaleMessage = $state<string>("");
  let currentDisplayScaling = $state<CurrentDisplayScaling | null>(null);
  let displayScalingErr = $state<string | null>(null);

  // A failed read rejects; keep the error to show instead of blank values.
  async function readDisplayScaling(target: string) {
    try {
      return { scaling: await api.getDisplayScaling(target), err: null };
    } catch (e) {
      return { scaling: null, err: String(e) };
    }
  }

  // Disabling Nvidia's system hooks package. This controls Xbox controller
  // button remapping (Guide → Home). On the 2019+ remote the dedicated
  // Netflix button is handled at the firmware/keylayout level and cannot be
  // disabled via ADB — a button remapper app is needed for that.
  const NETFLIX_HOOKS_PKG = "com.nvidia.shieldtech.hooks";
  let netflixHooksState = $state<"enabled" | "disabled" | "missing" | null>(null);
  let netflixBusy = $state(false);

  // Revoking RECORD_AUDIO from Google's search app disables the remote's
  // Assistant/mic button (#77). "missing" => the app/permission isn't here.
  const ASSISTANT_PKG = "com.google.android.katniss";
  const ASSISTANT_PERM = "android.permission.RECORD_AUDIO";
  let assistantState = $state<"granted" | "revoked" | "missing" | null>(null);
  let assistantBusy = $state(false);

  // Private DNS (DNS-over-TLS) — off / opportunistic (automatic) / hostname.
  let privateDns = $state<PrivateDnsState | null>(null);
  let dnsHostInput = $state("");
  let dnsBusy = $state(false);
  let dnsMessage = $state("");

  // Screensaver (Daydream). AOSP ships Basic Daydream on every Android TV
  // build; a vendor's own ambient mode (Ambient Mode, Glance, …) is whatever
  // was already there when the tab first loaded, so "Restore previous" can
  // always put it back without the UI having to guess its component name.
  const BASIC_DAYDREAM = "com.android.dreams.basic/com.android.dreams.basic.BasicDream";
  let screensaverOriginal = $state<string | null>(null);
  let screensaverEnabledOriginal = $state<string | null>(null);
  // Which serial `screensaverOriginal` was captured for — not reactive state,
  // just bookkeeping so a device switch (same component instance, new
  // `serial` prop) re-captures instead of reusing the previous TV's value.
  let screensaverLoadedFor: string | null = null;
  // An unset component and "" are the same choice, and an unset enabled flag
  // is what Restore writes back as "1".
  const screensaverUnchanged = $derived(
    (tweaks?.screensaver_components || "") === (screensaverOriginal || "") &&
      (tweaks?.screensaver_enabled ?? "1") === (screensaverEnabledOriginal ?? "1"),
  );

  async function loadTweaks() {
    const target = serial;
    tweaksLoading = true;
    tweaksErr = null;
    try {
      const [t, s, states, perm, dns] = await Promise.all([
        api.getTweaks(serial),
        readDisplayScaling(serial),
        api.packageStates(serial, [NETFLIX_HOOKS_PKG]).catch(() => null),
        api.appPermissionState(serial, ASSISTANT_PKG, ASSISTANT_PERM).catch(() => null),
        api.getPrivateDns(serial).catch(() => null),
      ]);
      if (!alive || serial !== target) return;
      tweaks = t;
      currentDisplayScaling = s.scaling;
      displayScalingErr = s.err;
      netflixHooksState = states ? (states[NETFLIX_HOOKS_PKG] ?? null) : null;
      assistantState = perm ?? null;
      privateDns = dns;
      dnsHostInput = dns?.hostname ?? "";
      // Capture the screensaver's value only once per device — every later
      // call for the same serial is a post-write refresh, and capturing
      // again would overwrite the thing "Restore previous" exists to bring
      // back.
      if (screensaverLoadedFor !== target) {
        screensaverOriginal = t.screensaver_components;
        screensaverEnabledOriginal = t.screensaver_enabled;
        screensaverLoadedFor = target;
      }
    } catch (e) {
      if (!alive || serial !== target) return;
      tweaksErr = String(e);
    } finally {
      if (alive && serial === target) tweaksLoading = false;
    }
  }

  // On = enable the hooks (Xbox Guide → Home works); Off = disable them.
  async function setNetflixButton(enabled: boolean) {
    netflixBusy = true;
    tweaksActionMessage = "";
    try {
      const r = enabled
        ? await api.enablePackage(serial, NETFLIX_HOOKS_PKG)
        : await api.disablePackage(serial, NETFLIX_HOOKS_PKG);
      tweaksActionMessage = `System hooks ${enabled ? "on" : "off"}: ${r.message.trim()}`;
      const states = await api.packageStates(serial, [NETFLIX_HOOKS_PKG]);
      netflixHooksState = states[NETFLIX_HOOKS_PKG] ?? netflixHooksState;
    } catch (e) {
      tweaksActionMessage = `System hooks: ${e}`;
    } finally {
      netflixBusy = false;
    }
  }

  // On = grant RECORD_AUDIO (Assistant button works); Off = revoke it.
  async function setAssistantButton(enabled: boolean) {
    assistantBusy = true;
    tweaksActionMessage = "";
    try {
      const r = await api.setAppPermission(serial, ASSISTANT_PKG, ASSISTANT_PERM, enabled);
      tweaksActionMessage = `Assistant button ${enabled ? "on" : "off"}: ${r.message.trim()}`;
      assistantState = await api.appPermissionState(serial, ASSISTANT_PKG, ASSISTANT_PERM);
    } catch (e) {
      tweaksActionMessage = `Assistant button: ${e}`;
    } finally {
      assistantBusy = false;
    }
  }

  // Apply a Private DNS mode. For a custom hostname the backend validates it,
  // probes resolution, and reverts to automatic if the host is dead — so a bad
  // entry can't strand the device offline.
  async function applyPrivateDns(mode: "off" | "opportunistic" | "hostname") {
    if (mode === "hostname" && !dnsHostInput.trim()) {
      dnsMessage = "Enter a hostname first (e.g. dns.adguard.com).";
      return;
    }
    dnsBusy = true;
    dnsMessage = mode === "hostname" ? "Applying and running a test lookup…" : "";
    try {
      const r = await api.setPrivateDns(serial, mode, mode === "hostname" ? dnsHostInput.trim() : null);
      dnsMessage = r.message;
      privateDns = await api.getPrivateDns(serial);
      dnsHostInput = privateDns?.hostname ?? dnsHostInput;
    } catch (e) {
      dnsMessage = `Private DNS: ${e}`;
    } finally {
      dnsBusy = false;
    }
  }

  function dnsModeLabel(mode: string | null, hostname: string | null): string {
    if (mode === "off") return "Off";
    if (mode === "opportunistic") return "Automatic";
    if (mode === "hostname") return hostname ? `Custom (${hostname})` : "Custom";
    return "Unset";
  }

  // Human-readable "current value" for each tweak — raw setting values like
  // "2" or "400" aren't self-explanatory.
  function hdmiLabel(v: string | null): string {
    return v === "1" ? "On" : v === "0" ? "Off" : "Unset";
  }
  function matchContentLabel(v: string | null): string {
    return v === "0" ? "Never" : v === "1" ? "Seamless only" : v === "2" ? "Always" : "Unset (default)";
  }
  function surroundLabel(v: string | null): string {
    return v === "0"
      ? "Auto"
      : v === "1"
        ? "Never"
        : v === "2"
          ? "Always"
          : v === "3"
            ? "Manual"
            : "Unset (Auto)";
  }

  /// `AudioFormat.ENCODING_*` values that can appear in a passthrough
  /// allow-list, in the order a receiver owner thinks about them: lossy
  /// first, then the lossless formats that are the reason to touch this.
  const SURROUND_FORMATS: { code: string; label: string }[] = [
    { code: "5", label: "Dolby Digital" },
    { code: "6", label: "Dolby Digital Plus" },
    { code: "18", label: "Atmos over DD+" },
    { code: "14", label: "Dolby TrueHD" },
    { code: "19", label: "Dolby MAT" },
    { code: "7", label: "DTS" },
    { code: "8", label: "DTS-HD" },
  ];

  function surroundFormatOn(raw: string | null, code: string): boolean {
    if (!raw) return false;
    return raw.split(",").map((c) => c.trim()).includes(code);
  }

  /// Toggling a format rewrites the whole comma-separated list. Order is
  /// normalised to SURROUND_FORMATS so the value stays stable regardless of
  /// which checkbox the user clicked first.
  async function toggleSurroundFormat(raw: string | null, code: string) {
    const current = new Set(
      (raw ?? "")
        .split(",")
        .map((c) => c.trim())
        .filter(Boolean),
    );
    if (current.has(code)) current.delete(code);
    else current.add(code);
    const ordered = SURROUND_FORMATS.filter((f) => current.has(f.code)).map((f) => f.code);
    // Codes the picker does not model must survive a toggle rather than being
    // silently dropped from the device's list.
    const unknown = [...current].filter((c) => !SURROUND_FORMATS.some((f) => f.code === c));
    await writeTweak(
      "global",
      "encoded_surround_output_enabled_formats",
      [...ordered, ...unknown].join(","),
      "encoded_surround_output_enabled_formats",
    );
  }

  function longPressLabel(v: string | null): string {
    return v ? `${v} ms` : "Unset (default 400 ms)";
  }
  function screensaverLabel(v: string | null, enabled: string | null = "1"): string {
    if (enabled === "0") return "Off";
    if (!v) return "None";
    if (v === BASIC_DAYDREAM) return "Basic Daydream";
    return v;
  }
  function animationsLabel(t: TweaksState): string {
    const w = t.window_animation_scale;
    const same = w === t.transition_animation_scale && w === t.animator_duration_scale;
    if (!same) return `mixed (${w ?? "?"} / ${t.transition_animation_scale ?? "?"} / ${t.animator_duration_scale ?? "?"})`;
    return w === "0" ? "Off" : w === "0.5" ? "Fast (0.5×)" : w === "1" ? "Default (1×)" : w ? `${w}×` : "Unset (default)";
  }

  const perf = $derived(tweaks?.performance ?? null);

  function toggleStateLabel(state: TuningToggleState | null | undefined): string {
    if (state === "on") return "On";
    if (state === "custom") return "Custom / modified";
    return "Default (off)";
  }

  function wakeupsUnsupported(p: PerformanceTuningState | null): boolean {
    return p != null && p.alarm_backend === "unsupported" && p.jobscheduler_backend === "unsupported";
  }

  function wakeupsBackendSummary(p: PerformanceTuningState | null): string {
    if (!p) return "alarm_manager_constants + job_scheduler_constants";
    if (p.alarm_backend === "global_constants" && p.jobscheduler_backend === "global_constants") {
      return "global.alarm_manager_constants + global.job_scheduler_constants";
    }
    if (p.alarm_backend === "device_config" && p.jobscheduler_backend === "device_config") {
      return "device_config alarm_manager + jobscheduler";
    }
    if (p.alarm_backend === "global_constants" && p.jobscheduler_backend === "unsupported") {
      return "global.alarm_manager_constants only (JobScheduler requires Android 10+)";
    }
    if (p.alarm_backend === "unsupported" && p.jobscheduler_backend === "unsupported") {
      return "Unavailable on this TV (Android version could not be confirmed)";
    }
    const alarmPart =
      p.alarm_backend === "device_config"
        ? "device_config alarm_manager"
        : p.alarm_backend === "global_constants"
          ? "global.alarm_manager_constants"
          : "Alarm Manager unsupported";
    const jsPart =
      p.jobscheduler_backend === "device_config"
        ? "device_config jobscheduler"
        : p.jobscheduler_backend === "global_constants"
          ? "global.job_scheduler_constants"
          : "JobScheduler unsupported";
    return `${alarmPart} + ${jsPart}`;
  }

  function capActive(preset: "moderate" | "strict"): boolean {
    const target = preset === "moderate" ? "8" : "4";
    return perf?.max_cached_processes_override === target;
  }

  async function applyPerformanceTuning(action: PerformanceTuningAction, busyId: string) {
    if (tweaksActionBusy !== null) return;
    const target = serial;
    tweaksActionBusy = busyId;
    tweaksActionMessage = "";
    try {
      const r = await api.setPerformanceTuning(target, action);
      if (!alive || serial !== target) return;
      tweaksActionMessage = r.message.trim();
    } catch (e) {
      if (!alive || serial !== target) return;
      tweaksActionMessage = `Performance tuning: ${e}`;
    } finally {
      if (alive && serial === target) {
        onSettingsChanged?.();
        await loadTweaks();
        tweaksActionBusy = null;
      }
    }
  }

  // Write a setting, then refresh the on-screen state for that key by
  // re-pulling all tweaks. Cheap (one batched shell call).
  async function writeTweak(
    namespace: SettingNamespace,
    key: string,
    value: string,
    busyId: string,
  ) {
    if (tweaksActionBusy !== null) return;
    const target = serial;
    tweaksActionBusy = busyId;
    tweaksActionMessage = "";
    try {
      const r = await api.writeSetting(target, namespace, key, value);
      if (!alive || serial !== target) return;
      tweaksActionMessage = `${key} → ${value || "(default)"}: ${r.message.trim()}`;
    } catch (e) {
      if (!alive || serial !== target) return;
      tweaksActionMessage = `${key}: ${e}`;
    } finally {
      if (alive && serial === target) {
        onSettingsChanged?.();
        await loadTweaks();
        tweaksActionBusy = null;
      }
    }
  }

  // Screensaver is two settings acting as one control: screensaver_enabled
  // gates whether Daydream runs at all, and screensaver_components picks
  // which one. Clearing the component alone can leave a framework/vendor
  // default Daydream running while `enabled` stays on, so "None" has to turn
  // that off too — not just blank the component.
  async function writeScreensaver(component: string, enabled: string) {
    if (tweaksActionBusy !== null) return;
    const target = serial;
    tweaksActionBusy = "screensaver_components";
    tweaksActionMessage = "";
    try {
      const enabledResult = await api.writeSetting(target, "secure", "screensaver_enabled", enabled);
      if (!alive || serial !== target) return;
      // A rejected flag write resolves, it does not throw. Changing the
      // component anyway could leave Daydream enabled with no component —
      // the state that lets a vendor fallback screensaver run under "None".
      if (!enabledResult.ok) {
        tweaksActionMessage =
          `screensaver_enabled → ${enabled || "(default)"} was refused: ` +
          `${enabledResult.message.trim()}. Nothing changed.`;
        return;
      }
      const componentResult = await api.writeSetting(target, "secure", "screensaver_components", component);
      if (!alive || serial !== target) return;
      tweaksActionMessage =
        `screensaver_enabled → ${enabled || "(default)"}: ${enabledResult.message.trim()}; ` +
        `screensaver_components → ${component || "(default)"}: ${componentResult.message.trim()}`;
    } catch (e) {
      if (!alive || serial !== target) return;
      tweaksActionMessage = `screensaver: ${e}`;
    } finally {
      if (alive && serial === target) {
        onSettingsChanged?.();
        await loadTweaks();
        tweaksActionBusy = null;
      }
    }
  }

  // Animation triple is one logical control — write all three keys in one go.
  async function setAnimationScale(scale: string) {
    if (tweaksActionBusy !== null) return;
    tweaksActionBusy = "animations";
    tweaksActionMessage = "";
    try {
      const keys = ["window_animation_scale", "transition_animation_scale", "animator_duration_scale"];
      const results = await Promise.all(
        keys.map((k) => api.writeSetting(serial, "global", k, scale)),
      );
      const failed = results.filter((r) => !r.ok);
      tweaksActionMessage =
        failed.length === 0
          ? `Animations → ${scale || "default"}`
          : `Animations partially failed (${failed.length}/3):\n${failed.map((r) => `• ${r.message}`).join("\n")}`;
      await loadTweaks();
    } catch (e) {
      tweaksActionMessage = `Animations: ${e}`;
    } finally {
      tweaksActionBusy = null;
    }
  }

  async function applyDisplayScaling(preset: DisplayScalePreset) {
    const label = preset === "uhd_4k" ? "4K (3839x2160, density 640)"
      : preset === "fhd_1080p" ? "1080p (1920x1080, density 320)"
      : preset === "hd_720p" ? "720p (1280x720, density 213)"
      : "device defaults";
    if (displayScaleBusy) return;
    const target = serial;
    if (!(await confirmAction(`Change display scaling to ${label}? The screen will flicker briefly as menus redraw.`))
      || !alive
      || serial !== target
      || displayScaleBusy) return;
    displayScaleBusy = preset;
    displayScaleMessage = "";
    try {
      const r = await api.setDisplayScaling(target, preset);
      if (!alive || serial !== target) return;
      // On success the message is the read-back size and density, which the
      // refreshed current values below already show.
      displayScaleMessage = r.ok ? "Applied." : r.message.trim() || "The TV did not confirm the change.";
      const now = await readDisplayScaling(target);
      if (!alive || serial !== target) return;
      currentDisplayScaling = now.scaling;
      displayScalingErr = now.err;
    } catch (e) {
      if (!alive || serial !== target) return;
      displayScaleMessage = String(e);
    } finally {
      if (alive && serial === target) displayScaleBusy = null;
    }
  }

  onMount(loadTweaks);
</script>

<div class="card" role="tabpanel" tabindex={0} id="tabpanel-tweaks" aria-labelledby="tab-tweaks">
  <div class="card-header">
    <h2><Icon name="tune" size={20} /> Tweaks</h2>
    <button onclick={loadTweaks} disabled={tweaksLoading}>
      {tweaksLoading ? "Loading…" : "Refresh"}
    </button>
  </div>
  <HelpDetails label="Settings help"><p>Reset puts a setting back to the TV's default.</p></HelpDetails>
  {#if tweaksErr}
    <div class="error">{tweaksErr}</div>
  {:else if !tweaks}
    <div class="muted">{tweaksLoading ? "Querying…" : "—"}</div>
  {:else}
    {#if tweaksActionMessage}
      <p class="muted small mono action-message lines">{tweaksActionMessage}</p>
    {/if}

    {#if netflixHooksState && netflixHooksState !== "missing"}
      <h3>Nvidia system hooks</h3>
      <p class="muted small">Off stops the controller's Guide button from acting as Home. It doesn't change the remote's Netflix button.</p>
      <HelpDetails label="Controller button help"><p>Turning Nvidia's system hooks (<code>{NETFLIX_HOOKS_PKG}</code>) off can fix Guide button conflicts in Steam Link and Moonlight. The remote's Netflix button is handled in firmware; use a button remapper app for it.</p></HelpDetails>
      <div class="tweak-row">
        <div>
          <div class="current">Current: <strong>{netflixHooksState === "disabled" ? "hooks disabled" : "hooks active"}</strong></div>
          <div class="muted small mono">{NETFLIX_HOOKS_PKG} = {netflixHooksState}</div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={netflixHooksState === "enabled"}
            disabled={netflixBusy}
            onclick={() => setNetflixButton(true)}
          >On</button>
          <button
            class="small-action"
            class:active={netflixHooksState === "disabled"}
            disabled={netflixBusy}
            onclick={() => setNetflixButton(false)}
          >Off</button>
        </div>
      </div>
    {/if}

    {#if assistantState && assistantState !== "missing"}
      <h3>Remote Assistant button</h3>
      <p class="muted small">Off revokes the Google search app's microphone access and turns off Play Store voice search. The Assistant may still open briefly.</p>
      <HelpDetails label="Assistant button help"><p>The remote's Assistant button can still open the assistant briefly, but Google's search app (<code>{ASSISTANT_PKG}</code>) cannot hear you. You can restore access with On.</p></HelpDetails>
      <div class="tweak-row">
        <div>
          <div class="current">Current: <strong>{assistantState === "revoked" ? "mic revoked" : "mic active"}</strong></div>
          <div class="muted small mono">{ASSISTANT_PKG} mic = {assistantState}</div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={assistantState === "granted"}
            disabled={assistantBusy}
            onclick={() => setAssistantButton(true)}
          >On</button>
          <button
            class="small-action"
            class:active={assistantState === "revoked"}
            disabled={assistantBusy}
            onclick={() => setAssistantButton(false)}
          >Off</button>
        </div>
      </div>
    {/if}

    {#if privateDns}
      <h3>Private DNS (DNS-over-TLS)</h3>
      <HelpDetails label="Private DNS help">
        <p class="muted small">
          Encrypts the TV's DNS lookups. <strong>Automatic</strong> uses encrypted
          DNS when the network offers it. <strong>Custom</strong> sends lookups to a
          server you choose, such as AdGuard, NextDNS or Cloudflare. If a test
          lookup through a custom server fails, the app switches back to Automatic
          so the TV stays online.
        </p>
      </HelpDetails>
      <div class="tweak-row">
        <div>
          <div class="current">Current: <strong>{dnsModeLabel(privateDns.mode, privateDns.hostname)}</strong></div>
          <div class="muted small mono">private_dns_mode = {privateDns.mode ?? "unset"}</div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={privateDns.mode === "off"}
            disabled={dnsBusy}
            onclick={() => applyPrivateDns("off")}
          >Off</button>
          <button
            class="small-action"
            class:active={privateDns.mode === "opportunistic"}
            disabled={dnsBusy}
            onclick={() => applyPrivateDns("opportunistic")}
          >Automatic</button>
        </div>
      </div>
      <p class="muted small">Custom DNS sends the TV's lookups to the server you choose.</p>
      <div class="dns-custom">
        <input
          type="text"
          placeholder="dns.adguard.com"
          bind:value={dnsHostInput}
          disabled={dnsBusy}
          onkeydown={(e) => e.key === "Enter" && applyPrivateDns("hostname")}
        />
        <button
          class="small-action"
          class:active={privateDns.mode === "hostname"}
          disabled={dnsBusy}
          onclick={() => applyPrivateDns("hostname")}
        >Use custom</button>
      </div>
      {#if dnsMessage}
        <p class="muted small mono action-message">{dnsMessage}</p>
      {/if}
    {/if}

    <h3>HDMI-CEC</h3>
    <p class="muted small">Turning off the main switch usually turns off the other three as well.</p>
    <HelpDetails label="HDMI-CEC help"><p>HDMI-CEC lets the TV and this box control each other over HDMI.</p></HelpDetails>
    <div class="tweak-grid">
      {#each [
        { key: "hdmi_control_enabled", label: "Main switch", value: tweaks.hdmi_control_enabled },
        { key: "hdmi_control_auto_wakeup_enabled", label: "Auto-wake the TV", value: tweaks.hdmi_control_auto_wakeup_enabled },
        { key: "hdmi_control_auto_device_off_enabled", label: "Auto-off with the TV", value: tweaks.hdmi_control_auto_device_off_enabled },
        { key: "hdmi_system_audio_control_enabled", label: "System audio control", value: tweaks.hdmi_system_audio_control_enabled },
      ] as row (row.key)}
        <div class="tweak-row">
          <div>
            <div>{row.label}</div>
            <div class="current">Current: <strong>{hdmiLabel(row.value)}</strong></div>
            <div class="muted small mono">global.{row.key} = {row.value ?? "(unset)"}</div>
          </div>
          <div class="row-actions">
            <button
              class="small-action"
              class:active={row.value === "1"}
              disabled={tweaksActionBusy === row.key}
              onclick={() => writeTweak("global", row.key, "1", row.key)}
            >On</button>
            <button
              class="small-action"
              class:active={row.value === "0"}
              disabled={tweaksActionBusy === row.key}
              onclick={() => writeTweak("global", row.key, "0", row.key)}
            >Off</button>
            <button
              class="small-action"
              disabled={tweaksActionBusy === row.key}
              onclick={() => writeTweak("global", row.key, "", row.key)}
            >Reset</button>
          </div>
        </div>
      {/each}
    </div>

    <h3>Match content frame rate</h3>
    <HelpDetails label="Frame rate help">
      <p class="muted small">
        Lets apps change the TV's refresh rate to match the video, such as 24 Hz
        for films. Seamless only switches when the TV can do it without a black
        screen. The app and the TV both have to support it.
      </p>
    </HelpDetails>
    <div class="tweak-row">
      <div>
        <div class="current">Current: <strong>{matchContentLabel(tweaks.match_content_frame_rate)}</strong></div>
        <div class="muted small mono">secure.match_content_frame_rate = {tweaks.match_content_frame_rate ?? "(unset)"}</div>
      </div>
      <div class="row-actions">
        {#each [
          { v: "0", label: "Never" },
          { v: "1", label: "Seamless only" },
          { v: "2", label: "Always" },
        ] as opt (opt.v)}
          <button
            class="small-action"
            class:active={tweaks.match_content_frame_rate === opt.v}
            disabled={tweaksActionBusy === "match_content_frame_rate"}
            onclick={() => writeTweak("secure", "match_content_frame_rate", opt.v, "match_content_frame_rate")}
          >{opt.label}</button>
        {/each}
        <button
          class="small-action"
          disabled={tweaksActionBusy === "match_content_frame_rate"}
          onclick={() => writeTweak("secure", "match_content_frame_rate", "", "match_content_frame_rate")}
        >Reset</button>
      </div>
    </div>

    <h3>Audio passthrough</h3>
    <p class="muted small">Manual can cause silence on equipment that doesn't support the formats you pick.</p>
    <HelpDetails label="Passthrough help">
      <p>
        Controls Android's encoded surround format policy. Auto uses the formats the connected
        equipment advertises. Playback also depends on the app and the audio path.
      </p>
    </HelpDetails>
    <div class="tweak-row">
      <div>
        <div class="current">Current: <strong>{surroundLabel(tweaks.encoded_surround_output)}</strong></div>
        <div class="muted small mono">
          global.encoded_surround_output = {tweaks.encoded_surround_output ?? "(unset)"}
        </div>
      </div>
      <div class="row-actions">
        {#each [
          { v: "0", label: "Auto" },
          { v: "1", label: "Never" },
          { v: "2", label: "Always" },
          { v: "3", label: "Manual" },
        ] as opt (opt.v)}
          <button
            class="small-action"
            class:active={tweaks.encoded_surround_output === opt.v}
            disabled={tweaksActionBusy !== null || tweaksLoading}
            onclick={() => writeTweak("global", "encoded_surround_output", opt.v, "encoded_surround_output")}
          >{opt.label}</button>
        {/each}
        <button
          class="small-action"
          disabled={tweaksActionBusy !== null || tweaksLoading}
          onclick={() => writeTweak("global", "encoded_surround_output", "", "encoded_surround_output")}
        >Reset</button>
      </div>
    </div>
    {#if tweaks.encoded_surround_output === "3"}
      <div class="surround-formats">
        <p class="muted small">
          Formats allowed by Android's Manual policy. This does not guarantee
          passthrough or determine how an app handles other formats.
        </p>
        <div class="row-actions">
          {#each SURROUND_FORMATS as f (f.code)}
            <button
              class="small-action"
              class:active={surroundFormatOn(tweaks.encoded_surround_output_enabled_formats, f.code)}
              disabled={tweaksActionBusy !== null || tweaksLoading}
              onclick={() =>
                toggleSurroundFormat(tweaks?.encoded_surround_output_enabled_formats ?? null, f.code)}
            >{f.label}</button>
          {/each}
        </div>
        <div class="muted small mono">
          global.encoded_surround_output_enabled_formats =
          {tweaks.encoded_surround_output_enabled_formats ?? "(empty)"}
        </div>
      </div>
    {/if}

    {#if uiPrefs.performanceTuning}
      <h3>Performance &amp; memory <span class="beta-tag">Beta</span></h3>
      <div class="tweak-grid">
      <div class="tweak-row" data-tweak="cached-process-cap">
        <div>
          <HelpTip label="Background process cap">
            <p>
              Caps how many idle apps Android keeps cached in RAM using
              <code>device_config</code> (<code>activity_manager/max_cached_processes</code>).
              Lower caps free RAM on 2–3 GB devices.
            </p>
            <p>
              Trade-off: background apps cold-start more often when you switch back to them.
            </p>
            <p>
              Requires Android 10 or newer. On some Google TV builds, Google Play Services
              background flag sync (Phenotype) may reset <code>device_config</code> overrides
              back to defaults after a sync or reboot.
            </p>
          </HelpTip>
          <div class="current">
            Current limit:
            <strong>
              {tweaks.cached_process_limit !== null
                ? `Up to ${tweaks.cached_process_limit} cached apps`
                : "Not reported by this TV"}
            </strong>
          </div>
          <div class="muted small mono">
            CUR_MAX_CACHED_PROCESSES = {tweaks.cached_process_limit ?? "(not reported)"}
            {#if perf?.max_cached_processes_override}
              · device_config override = {perf.max_cached_processes_override}
            {/if}
          </div>
          {#if !perf?.device_config_supported}
            <div class="muted small">Requires Android 10+ (device_config unavailable on this TV).</div>
          {/if}
          {#if tweaks.background_process_limit !== null}
            <div class="muted small mono">global.background_process_limit = {tweaks.background_process_limit} (old setting, ignored on the tested Shield TV)</div>
          {/if}
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={capActive("moderate")}
            disabled={tweaksActionBusy !== null || tweaksLoading || !perf?.device_config_supported}
            onclick={() => applyPerformanceTuning({ kind: "background_process_cap", preset: "moderate" }, "perf-cap")}
          >8 apps</button>
          <button
            class="small-action"
            class:active={capActive("strict")}
            disabled={tweaksActionBusy !== null || tweaksLoading || !perf?.device_config_supported}
            onclick={() => applyPerformanceTuning({ kind: "background_process_cap", preset: "strict" }, "perf-cap")}
          >4 apps</button>
          <button
            class="small-action"
            disabled={tweaksActionBusy !== null || tweaksLoading || !perf?.device_config_supported}
            onclick={() => applyPerformanceTuning({ kind: "background_process_cap", preset: "reset" }, "perf-cap")}
          >Reset</button>
          {#if tweaks.background_process_limit !== null}
            <button
              class="small-action"
              disabled={tweaksActionBusy !== null || tweaksLoading}
              onclick={() => writeTweak("global", "background_process_limit", "", "background_process_limit")}
            >Remove old setting</button>
          {/if}
        </div>
      </div>

      <div class="tweak-row" data-tweak="app-compaction">
        <div>
          <HelpTip label="App compaction">
            <p>
              Enables Android's <code>CachedAppOptimizer</code>
              (<code>activity_manager/use_compaction</code>) to compress inactive background app
              memory pages instead of leaving them uncompressed.
            </p>
            <p>
              Trade-off: slight background CPU work when compacting or paging apps back in.
            </p>
            <p>
              Requires Android 10 or newer. On some Google TV builds, Play Services Phenotype sync
              may reset <code>device_config</code> flags.
            </p>
          </HelpTip>
          <div class="current">
            Current:
            <strong>
              {perf?.use_compaction_live === true
                ? "Enabled"
                : perf?.use_compaction_live === false
                  ? "Disabled"
                  : perf?.use_compaction_override === "true"
                    ? "Override set"
                    : "Not reported"}
            </strong>
          </div>
          <div class="muted small mono">
            CachedAppOptimizer use_compaction = {perf?.use_compaction_live === null || perf?.use_compaction_live === undefined ? "(not reported)" : String(perf.use_compaction_live)}
            {#if perf?.use_compaction_override}
              · override = {perf.use_compaction_override}
            {/if}
          </div>
          {#if !perf?.device_config_supported}
            <div class="muted small">Requires Android 10+ (device_config unavailable on this TV).</div>
          {/if}
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={perf?.use_compaction_live === true || perf?.use_compaction_override === "true"}
            disabled={tweaksActionBusy !== null || tweaksLoading || !perf?.device_config_supported}
            onclick={() => applyPerformanceTuning({ kind: "app_compaction", enabled: true }, "perf-compaction")}
          >On</button>
          <button
            class="small-action"
            disabled={tweaksActionBusy !== null || tweaksLoading || !perf?.device_config_supported}
            onclick={() => applyPerformanceTuning({ kind: "app_compaction", enabled: false }, "perf-compaction")}
          >Reset</button>
        </div>
      </div>

      <div class="tweak-row" data-tweak="slow-service-restarts">
        <div>
          <HelpTip label="Slow service restarts">
            <p>
              Increases background service restart backoff in
              <code>global.activity_manager_constants</code>
              (<code>service_restart_duration=30000</code>,
              <code>service_min_restart_time_between=60000</code>) so killed services wait longer
              before respawning.
            </p>
            <p>
              Preserves all other keys in <code>activity_manager_constants</code>, including
              Background CPU limit and any existing custom keys.
            </p>
          </HelpTip>
          <div class="current">Current: <strong>{toggleStateLabel(perf?.slow_service_restarts)}</strong></div>
          <div class="muted small mono">service_restart_duration=30000, service_min_restart_time_between=60000</div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={perf?.slow_service_restarts === "on"}
            disabled={tweaksActionBusy !== null || tweaksLoading}
            onclick={() => applyPerformanceTuning({ kind: "slow_service_restarts", enabled: true }, "perf-restarts")}
          >On</button>
          <button
            class="small-action"
            disabled={tweaksActionBusy !== null || tweaksLoading}
            onclick={() => applyPerformanceTuning({ kind: "slow_service_restarts", enabled: false }, "perf-restarts")}
          >Reset</button>
        </div>
      </div>

      <div class="tweak-row" data-tweak="bg-cpu-limit">
        <div>
          <HelpTip label="Background CPU limit">
            <p>
              Tightens Activity Manager's background CPU thresholds in
              <code>global.activity_manager_constants</code> (<code>power_check_interval=60000</code>,
              <code>power_check_max_cpu_1..4=10/10/5/2</code>) to curb background CPU hogs.
            </p>
            <p>
              Trade-off: background downloads, library scans, or media servers may be throttled
              when not in the foreground.
            </p>
            <p>
              Preserves all other keys in <code>activity_manager_constants</code>.
            </p>
          </HelpTip>
          <div class="current">Current: <strong>{toggleStateLabel(perf?.bg_cpu_limit)}</strong></div>
          <div class="muted small mono">power_check_interval=60000, max_cpu_1..4=10,10,5,2</div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={perf?.bg_cpu_limit === "on"}
            disabled={tweaksActionBusy !== null || tweaksLoading}
            onclick={() => applyPerformanceTuning({ kind: "bg_cpu_limit", enabled: true }, "perf-cpu")}
          >On</button>
          <button
            class="small-action"
            disabled={tweaksActionBusy !== null || tweaksLoading}
            onclick={() => applyPerformanceTuning({ kind: "bg_cpu_limit", enabled: false }, "perf-cpu")}
          >Reset</button>
        </div>
      </div>

      <div class="tweak-row" data-tweak="fewer-wakeups">
        <div>
          <HelpTip label="Fewer background wake-ups">
            <p>
              Widens Alarm Manager interval limits (<code>min_interval=900000</code>, plus
              <code>allow_while_idle_long_time=1800000</code> on Android 8–11) and caps JobScheduler
              background concurrency (<code>2</code> simultaneous background jobs on Android 10–13,
              and <code>min_ready_non_active_jobs_count=10</code> on Android 11+), verifying live
              <code>dumpsys alarm</code> and <code>dumpsys jobscheduler</code> state.
            </p>
            <p>
              Backend follows the TV's Android version: Android 10–11 use
              <code>global.alarm_manager_constants</code> + <code>global.job_scheduler_constants</code>;
              Android 12+ use <code>device_config</code> (<code>alarm_manager</code> +
              <code>jobscheduler</code>).
            </p>
            <p>
              Trade-off: background syncing, update checks, and notifications can run less often.
              On Android 8–9, only Alarm Manager applies; on Android 12+ Google TV builds, Play
              Services Phenotype sync may reset <code>device_config</code> flags.
            </p>
          </HelpTip>
          <div class="current">Current: <strong>{toggleStateLabel(perf?.fewer_wakeups)}</strong></div>
          <div class="muted small mono">
            {wakeupsBackendSummary(perf)}
          </div>
        </div>
        <div class="row-actions">
          <button
            class="small-action"
            class:active={perf?.fewer_wakeups === "on"}
            disabled={tweaksActionBusy !== null || tweaksLoading || wakeupsUnsupported(perf)}
            onclick={() => applyPerformanceTuning({ kind: "fewer_wakeups", enabled: true }, "perf-wakeups")}
          >On</button>
          <button
            class="small-action"
            disabled={tweaksActionBusy !== null || tweaksLoading || wakeupsUnsupported(perf)}
            onclick={() => applyPerformanceTuning({ kind: "fewer_wakeups", enabled: false }, "perf-wakeups")}
          >Reset</button>
        </div>
      </div>
    </div>
    {:else}
      <h3>Cached background processes</h3>
      <HelpDetails label="Background process help">
        <p class="muted small">
          Android keeps recently used apps in memory so they open faster. This shows
          how many it will keep. ATV Optimizer doesn't write the legacy setting for it
          because the Shield TV we tested ignored it and kept its limit at 32.
        </p>
        <p class="muted small">
          To set a limit, open Developer options on the TV and use Background process
          limit (cleared when the TV restarts), or turn on experimental Android 10+
          memory and background tuning in Settings › Experimental.
        </p>
      </HelpDetails>
      <div class="tweak-row">
        <div>
          <div class="current">
            Current limit:
            <strong>
              {tweaks.cached_process_limit !== null
                ? `Up to ${tweaks.cached_process_limit} cached apps`
                : "Not reported by this TV"}
            </strong>
          </div>
          <div class="muted small mono">CUR_MAX_CACHED_PROCESSES = {tweaks.cached_process_limit ?? "(not reported)"}</div>
          {#if tweaks.background_process_limit !== null}
            <div class="muted small mono">global.background_process_limit = {tweaks.background_process_limit} (old setting, ignored on the tested Shield TV)</div>
          {/if}
        </div>
        {#if tweaks.background_process_limit !== null}
          <div class="row-actions">
            <button
              class="small-action"
              disabled={tweaksActionBusy === "background_process_limit"}
              onclick={() => writeTweak("global", "background_process_limit", "", "background_process_limit")}
            >Remove old setting</button>
          </div>
        {/if}
      </div>
    {/if}

    <h3>Long-press timeout</h3>
    <p class="muted small">Lower values make accidental long presses more likely.</p>
    <HelpDetails label="Long press help"><p>How long you hold OK before it counts as a long press. Android's default is 400 ms.</p></HelpDetails>
    <div class="tweak-row">
      <div>
        <div class="current">Current: <strong>{longPressLabel(tweaks.long_press_timeout)}</strong></div>
        <div class="muted small mono">secure.long_press_timeout = {tweaks.long_press_timeout ?? "(unset)"}</div>
      </div>
      <div class="row-actions">
        {#each ["300", "400", "500"] as v (v)}
          <button
            class="small-action"
            class:active={tweaks.long_press_timeout === v}
            disabled={tweaksActionBusy === "long_press_timeout"}
            onclick={() => writeTweak("secure", "long_press_timeout", v, "long_press_timeout")}
          >{v} ms</button>
        {/each}
        <button
          class="small-action"
          disabled={tweaksActionBusy === "long_press_timeout"}
          onclick={() => writeTweak("secure", "long_press_timeout", "", "long_press_timeout")}
        >Reset</button>
      </div>
    </div>

    <h3>Screensaver</h3>
    <HelpDetails label="Screensaver help"><p>Restore previous uses the screensaver selected when this tab opened.</p><p>Basic Daydream is Android's built-in screensaver. Restore previous also supports a vendor screensaver this app cannot name.</p></HelpDetails>
    <div class="tweak-row">
      <div>
        <div class="current">Current: <strong>{screensaverLabel(tweaks.screensaver_components, tweaks.screensaver_enabled)}</strong></div>
        <div class="muted small mono">secure.screensaver_components = {tweaks.screensaver_components ?? "(unset)"}, secure.screensaver_enabled = {tweaks.screensaver_enabled ?? "(unset)"}</div>
      </div>
      <div class="row-actions">
        <button
          class="small-action"
          class:active={tweaks.screensaver_enabled !== "0" && tweaks.screensaver_components === BASIC_DAYDREAM}
          disabled={tweaksActionBusy === "screensaver_components"}
          onclick={() => writeScreensaver(BASIC_DAYDREAM, "1")}
        >Basic Daydream</button>
        <button
          class="small-action"
          disabled={tweaksActionBusy === "screensaver_components" || screensaverUnchanged}
          onclick={() => writeScreensaver(screensaverOriginal ?? "", screensaverEnabledOriginal ?? "1")}
        >Restore previous ({screensaverLabel(screensaverOriginal, screensaverEnabledOriginal)})</button>
        <button
          class="small-action"
          class:active={tweaks.screensaver_enabled === "0"}
          disabled={tweaksActionBusy === "screensaver_components"}
          onclick={() => writeScreensaver("", "0")}
        >None</button>
      </div>
    </div>

    <h3>Animation speed</h3>
    <div class="tweak-row">
      <div>
        <div class="current">Current: <strong>{animationsLabel(tweaks)}</strong></div>
        <div class="muted small mono">
          window = {tweaks.window_animation_scale ?? "(unset)"} /
          transition = {tweaks.transition_animation_scale ?? "(unset)"} /
          animator = {tweaks.animator_duration_scale ?? "(unset)"}
        </div>
      </div>
      <div class="row-actions">
        {#each [
          { v: "0", label: "Off" },
          { v: "0.5", label: "Fast (0.5×)" },
          { v: "1", label: "Default (1×)" },
        ] as opt (opt.v)}
          <button
            class="small-action"
            class:active={tweaks.window_animation_scale === opt.v && tweaks.transition_animation_scale === opt.v && tweaks.animator_duration_scale === opt.v}
            disabled={tweaksActionBusy === "animations"}
            onclick={() => setAnimationScale(opt.v)}
          >{opt.label}</button>
        {/each}
        <button
          class="small-action"
          disabled={tweaksActionBusy === "animations"}
          onclick={() => setAnimationScale("")}
        >Reset</button>
      </div>
    </div>

    <h3>Display scaling (advanced)</h3>
    <HelpDetails label="Display scaling help">
      <p class="muted small">
        Sets the resolution Android draws its menus at and how large it draws
        them. The TV's output resolution doesn't change, and video still plays
        at its own resolution.
      </p>
      <p class="muted small">
        Most Android TV devices, the Shield included, draw their menus at 1080p
        and upscale them on a 4K TV. The 4K preset draws them at native 4K, so
        text and icons look sharper. It's mostly useful with a third-party
        launcher built for it, and it puts more load on the graphics chip and
        memory.
      </p>
      <p class="muted small">
        <strong>This is an advanced setting.</strong> The stock launcher and many
        apps are designed for their device's default, so other sizes can leave
        layouts too small, cropped or oddly spaced. If you don't have a reason
        to change it, leave it on Reset.
      </p>
    </HelpDetails>
    {#if currentDisplayScaling}
      <div class="current-scaling muted small mono">
        {currentDisplayScaling.size || "Size: unknown"}
        <br />
        {currentDisplayScaling.density || "Density: unknown"}
      </div>
    {:else if displayScalingErr}
      <p class="error scaling-read-error" role="status">
        Couldn't read the current size and density: {displayScalingErr}
      </p>
    {/if}
    <div class="scale-options">
      <button
        class="scale-option"
        disabled={displayScaleBusy !== null}
        onclick={() => applyDisplayScaling("uhd_4k")}
      >
        <span class="scale-title">{displayScaleBusy === "uhd_4k" ? "Applying…" : "4K"}</span>
        <span class="muted small">3839×2160, density 640. Sharper, heavier.</span>
      </button>
      <button
        class="scale-option"
        disabled={displayScaleBusy !== null}
        onclick={() => applyDisplayScaling("fhd_1080p")}
      >
        <span class="scale-title">{displayScaleBusy === "fhd_1080p" ? "Applying…" : "1080p"}</span>
        <span class="muted small">1920×1080, density 320. The usual default.</span>
      </button>
      <button
        class="scale-option"
        disabled={displayScaleBusy !== null}
        onclick={() => applyDisplayScaling("hd_720p")}
      >
        <span class="scale-title">{displayScaleBusy === "hd_720p" ? "Applying…" : "720p"}</span>
        <span class="muted small">1280×720, density 213. Lightest, but menus look softer.</span>
      </button>
      <button
        class="scale-option"
        disabled={displayScaleBusy !== null}
        onclick={() => applyDisplayScaling("reset")}
      >
        <span class="scale-title">{displayScaleBusy === "reset" ? "Resetting…" : "Reset"}</span>
        <span class="muted small">Restore device defaults</span>
      </button>
    </div>
    {#if displayScaleMessage}
      <p class="muted small mono action-message">{displayScaleMessage}</p>
    {/if}
    <div class="callout callout-warn scale-note">
      <Icon name="warning" size={16} />
      <span>
        A size or density the TV doesn't handle well can make menus unreadable
        or push the launcher off screen. Restarting the TV does not undo it. Use
        Reset here, or run <code>wm size reset</code> in the Shell tab.
      </span>
    </div>
  {/if}
</div>

<style>
  /* Shared scoped utilities duplicated from the page; global rules
     (.muted, button, input) live in the layout and are inherited. */
  .small {
    font-size: 0.82rem;
  }
  .mono {
    font-family: var(--mono);
  }
  .error {
    background: var(--danger-surface);
    color: var(--danger-text);
    padding: 0.7rem 1rem;
    border-radius: var(--radius-md);
    font-family: var(--mono);
    font-size: 0.85rem;
  }
  .row-actions {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    flex-wrap: wrap;
  }
  /* A two-choice setting reads as a segmented control: one recessed trough,
     the chosen segment filled. Kept as two explicit buttons rather than a
     single switch — for a system setting, saying which state you want is
     better than flipping an unlabelled toggle. */
  .tweak-row .row-actions {
    display: inline-flex;
    gap: 2px;
    padding: 3px;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .tweak-row .row-actions .small-action {
    border: 1px solid transparent;
    background: none;
    border-radius: calc(var(--radius-md) - 3px);
    color: var(--fg-muted);
    min-width: 3rem;
  }
  .tweak-row .row-actions .small-action:hover:not(.active):not(:disabled) {
    background: var(--bg-button-hover);
    color: var(--fg-primary);
  }
  /* Every idle segment is already muted ink, so the shared disabled colours
     don't show here. */
  .tweak-row .row-actions .small-action:disabled {
    opacity: 0.45;
  }
  /* This must out-specify `.tweak-row .row-actions .small-action` above, which
     is (0,3,0) and blanks the background. A bare `.small-action.active` is
     only (0,2,0) and would lose, leaving every segmented control in Tweaks
     with neither side selected. */
  .tweak-row .row-actions .small-action.active {
    background: var(--accent-strong);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .tweak-row .row-actions .small-action.active:disabled {
    opacity: 1;
  }
  .small-action {
    padding: 0.25rem 0.7rem;
    font-size: 0.78rem;
  }
  .small-action.active {
    background: var(--accent-strong);
    color: var(--accent-ink);
    border-color: var(--accent);
  }
  .dns-custom {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    margin-top: 0.5rem;
    flex-wrap: wrap;
  }
  .dns-custom input {
    flex: 1;
    min-width: 200px;
    max-width: 320px;
  }
  .current {
    font-size: 0.85rem;
    color: var(--fg-secondary);
  }
  .current strong {
    color: var(--fg-primary);
  }
  .action-message.lines {
    white-space: pre-line;
  }
  .action-message {
    white-space: pre-line;
    margin-top: 0.4rem;
    padding: 0.4rem 0.6rem;
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    word-break: break-word;
  }
  code {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    padding: 0.1rem 0.4rem;
    border-radius: var(--radius-sm);
    font-family: var(--mono);
    font-size: 0.85em;
  }

  .tweak-grid {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    margin: 0.4rem 0 0.8rem;
  }
  /* Each control is its own object rather than a hairline-separated line in
     a long scroll — the board's settings rows. Eleven sections on one page
     need the grouping more than they need the density. */
  .tweak-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem 1rem;
    padding: 0.7rem 0.9rem;
    background: var(--bg-surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .tweak-row > :first-child {
    flex: 1 1 260px;
    min-width: 0;
  }
  .tweak-row .mono {
    overflow-wrap: anywhere;
  }
  .tweak-row + .tweak-row {
    margin-top: 0.4rem;
  }
  .surround-formats {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0.5rem 0.7rem;
    margin: 0.4rem 0 0.8rem;
    line-height: 1.5;
  }
  .scaling-read-error {
    margin: 0.4rem 0 0.6rem;
  }
  .current-scaling {
    background: var(--bg-inset);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0.5rem 0.7rem;
    margin: 0.4rem 0 0.6rem;
    line-height: 1.4;
  }
  .scale-note {
    margin-top: 0.8rem;
  }
  .scale-options {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 0.5rem;
    margin: 0.4rem 0;
  }
  .scale-option {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
    padding: 0.6rem 0.8rem;
    gap: 0.2rem;
    background: var(--bg-button);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    cursor: pointer;
  }
  .scale-option:hover:not(:disabled) {
    background: var(--border);
  }
  .scale-option .scale-title {
    font-weight: 500;
    font-size: 0.92rem;
  }
  .beta-tag {
    margin-left: 0.35rem;
    padding: 0.05rem 0.35rem;
    border-radius: var(--radius-sm);
    background: var(--warn-surface-2);
    color: var(--warn);
    font-size: 0.62rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    vertical-align: middle;
  }
</style>
