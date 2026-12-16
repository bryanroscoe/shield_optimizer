<script lang="ts" module>
  // The screensaver that was set the first time Tweaks read each TV in this
  // app session, keyed by verified hardware id or connection generation. Module-level so leaving and re-opening the
  // tab doesn't recapture a value this screen itself wrote, which would make
  // "Restore previous" restore nothing.
  const screensaverOriginals = new Map<
    string,
    { components: string | null; enabled: string | null }
  >();
</script>

<script lang="ts">
  import HelpSheet from "../components/HelpSheet.svelte";
  import { onDestroy, untrack } from "svelte";
  import { api } from "../lib/api";
  import { normalizeHardwareId } from "../lib/identity";
  import { preferences } from "../lib/preferences.svelte";
  import { session } from "../lib/session.svelte";
  import type { Screen } from "../lib/router.svelte";
  import type {
    CurrentDisplayScaling,
    DisplayScalePreset,
    PerformanceTuningAction,
    PermissionState,
    PrivateDnsState,
    TuningToggleState,
    TweaksState,
    WriteResult,
  } from "../lib/types";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import FindRemoteButton from "../components/FindRemoteButton.svelte";
  import PaywallSheet from "../components/PaywallSheet.svelte";
  import BottomTabs from "../components/BottomTabs.svelte";
  import Toast from "../components/Toast.svelte";

  let { navigate }: { navigate: (screen: Screen) => void; back?: () => void } = $props();

  type HooksState = "enabled" | "disabled" | "missing";

  const HOOKS_PKG = "com.nvidia.shieldtech.hooks";
  const ASSISTANT_PKG = "com.google.android.katniss";
  const ASSISTANT_PERM = "android.permission.RECORD_AUDIO";
  const BASIC_DAYDREAM = "com.android.dreams.basic/com.android.dreams.basic.BasicDream";

  let loading = $state(true);
  let noDevice = $state("");
  let tweaks = $state<TweaksState | null>(null);
  let dns = $state<PrivateDnsState | null>(null);
  let scaling = $state<CurrentDisplayScaling | null>(null);
  let screensaverNames = $state<Record<string, string>>({});
  let hooks = $state<HooksState | null>(null);
  let assistant = $state<PermissionState | null>(null);
  // Per-card read errors — one failed read must not blank the whole screen.
  let tweaksError = $state("");
  let dnsError = $state("");
  let scalingError = $state("");
  let hooksError = $state("");
  let assistantError = $state("");
  let screensaverOriginal = $state<{ components: string | null; enabled: string | null } | null>(
    null,
  );
  let busy = $state("");
  let showPaywall = $state(false);
  let dnsHost = $state("");
  let dnsEditing = $state(false);
  let scaleConfirm = $state<DisplayScalePreset | null>(null);
  let loadGeneration = 0;
  let destroyed = false;

  let toast = $state("");
  let toastType = $state<"success" | "error" | "info">("info");
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function showToast(msg: string, type: "success" | "error" | "info" = "info") {
    toast = msg;
    toastType = type;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 3800);
  }

  function isLocked(e: unknown): boolean {
    return String(e).includes("LOCKED:");
  }

  async function load() {
    const serial = session.serial;
    const connection = session.generation;
    const hardwareId = normalizeHardwareId(session.connectedDevice?.properties?.serial_number);
    const originalKey = hardwareId ? `hardware:${hardwareId}` : `connection:${connection}`;
    const generation = ++loadGeneration;
    if (!serial || !session.isConnected) {
      noDevice = "No live TV connection.";
      loading = false;
      return;
    }
    loading = tweaks === null && dns === null && scaling === null;
    noDevice = "";
    const [t, d, s, h, a, names] = await Promise.allSettled([
      api.getTweaks(serial),
      api.getPrivateDns(serial),
      api.getDisplayScaling(serial),
      api.packageStates(serial, [HOOKS_PKG]),
      api.appPermissionState(serial, ASSISTANT_PKG, ASSISTANT_PERM),
      api.appListForDevice(session.connectedDevice?.device_type ?? "unknown"),
    ]);
    if (
      destroyed || generation !== loadGeneration || serial !== session.serial ||
      connection !== session.generation || !session.isConnected
    ) return;
    screensaverNames = names.status === "fulfilled"
      ? Object.fromEntries(names.value.filter((entry) => entry.name?.trim()).map((entry) => [entry.package, entry.name]))
      : {};
    if (t.status === "fulfilled") {
      const value = t.value;
      tweaks = value;
      tweaksError = "";
      if (!screensaverOriginals.has(originalKey)) {
        screensaverOriginals.set(originalKey, {
          components: value.screensaver_components ?? null,
          enabled: value.screensaver_enabled ?? null,
        });
      }
      screensaverOriginal = screensaverOriginals.get(originalKey) ?? null;
    } else {
      tweaksError = String(t.reason);
    }
    if (d.status === "fulfilled") {
      dns = d.value;
      dnsError = "";
      if (!dnsEditing) dnsHost = d.value.hostname ?? "";
    } else {
      dns = null;
      dnsError = String(d.reason);
    }
    if (s.status === "fulfilled") {
      scaling = s.value;
      scalingError = "";
    } else {
      scaling = null;
      scalingError = String(s.reason);
    }
    // A reply that doesn't name the package is unreadable, not "missing":
    // only an explicit missing hides the row.
    const hookValue = h.status === "fulfilled" ? h.value?.[HOOKS_PKG] : undefined;
    if (hookValue === "enabled" || hookValue === "disabled" || hookValue === "missing") {
      hooks = hookValue;
      hooksError = "";
    } else {
      hooks = null;
      hooksError = h.status === "rejected" ? String(h.reason) : "The TV didn't report this package.";
    }
    const micValue = a.status === "fulfilled" ? a.value : undefined;
    if (micValue === "granted" || micValue === "revoked" || micValue === "missing") {
      assistant = micValue;
      assistantError = "";
    } else {
      assistant = null;
      assistantError = a.status === "rejected"
        ? String(a.reason)
        : "The TV didn't report the microphone permission.";
    }
    loading = false;
  }

  $effect(() => {
    void session.serial;
    void session.generation;
    void session.liveness;
    tweaks = null;
    dns = null;
    scaling = null;
    hooks = null;
    assistant = null;
    screensaverOriginal = null;
    screensaverNames = {};
    tweaksError = "";
    dnsError = "";
    scalingError = "";
    hooksError = "";
    assistantError = "";
    busy = "";
    toast = "";
    showPaywall = false;
    scaleConfirm = null;
    dnsEditing = false;
    dnsHost = "";
    clearTimeout(toastTimer);
    untrack(() => void load());
  });

  onDestroy(() => {
    destroyed = true;
    ++loadGeneration;
    clearTimeout(toastTimer);
  });

  // Wrap a Pro write: route LOCKED to the paywall, reload on success/revert,
  // never fabricate the new value (we re-read the device instead).
  async function apply(
    key: string,
    fn: (targetSerial: string) => Promise<{ ok: boolean; message: string; reverted?: boolean; unsupported?: boolean }>,
    successMsg: string,
    useBackendMessage = false,
  ) {
    if (busy) return;
    const targetSerial = session.serial;
    if (!targetSerial || !session.isConnected) return;
    const connection = session.generation;
    const current = () =>
      !destroyed && targetSerial === session.serial &&
      connection === session.generation && session.isConnected;
    busy = key;
    try {
      const r = await fn(targetSerial);
      if (!current()) return;
      session.invalidateHealth();
      if (r.ok) {
        showToast(useBackendMessage ? (r.message || successMsg) : successMsg, r.unsupported ? "info" : "success");
        await load();
      } else {
        showToast(r.message || "Change failed.", "error");
        // A multi-write operation may have changed earlier values before a
        // later write failed. Re-read instead of leaving optimistic/stale UI.
        await load();
      }
    } catch (e) {
      if (!current()) return;
      if (isLocked(e)) showPaywall = true;
      else {
        session.invalidateHealth();
        showToast(String(e), "error");
        await load();
      }
    } finally {
      if (current()) busy = "";
    }
  }

  /// Write several keys in one action, stopping at the first failure so the
  /// toast reports the real error rather than the last successful write.
  function writeAll(
    namespace: "global" | "secure",
    keys: string[],
    value: string,
  ): (targetSerial: string) => Promise<WriteResult> {
    const connection = session.generation;
    return async (targetSerial: string) => {
      let last: WriteResult = { ok: true, message: "ok" };
      for (const key of keys) {
        if (connection !== session.generation || !session.isConnected || targetSerial !== session.serial) throw new Error("TV connection changed.");
        last = await api.writeSetting(targetSerial, namespace, key, value);
        if (!last.ok) break;
      }
      return last;
    };
  }

  // ---- Remote & buttons ----
  function setHooks(enabled: boolean) {
    // Turning the hooks back on is free (`enable_package`); turning them off
    // is a curated disable and goes through the backend's Pro + safety gate.
    apply(
      enabled ? "hooks-on" : "hooks-off",
      (target) => enabled ? api.enablePackage(target, HOOKS_PKG) : api.disablePackage(target, HOOKS_PKG),
      enabled ? "Nvidia System Hooks enabled." : "Nvidia System Hooks disabled.",
    );
  }
  function setAssistant(grant: boolean) {
    apply(
      grant ? "mic-on" : "mic-off",
      (target) => api.setAppPermission(target, ASSISTANT_PKG, ASSISTANT_PERM, grant),
      grant ? "Assistant button microphone turned on." : "Assistant button microphone turned off.",
    );
  }

  // ---- Derived current states (null = unset on the device; rendered as such) ----
  const CEC_KEYS = [
    "hdmi_control_enabled",
    "hdmi_control_auto_wakeup_enabled",
    "hdmi_control_auto_device_off_enabled",
    "hdmi_system_audio_control_enabled",
  ];
  const cecRows = $derived([
    {
      key: "hdmi_control_enabled",
      title: "HDMI-CEC control",
      desc: "One remote for TV + soundbar",
      value: tweaks?.hdmi_control_enabled ?? null,
    },
    {
      key: "hdmi_control_auto_wakeup_enabled",
      title: "Auto-wake the TV",
      desc: "TV switches on with this device",
      value: tweaks?.hdmi_control_auto_wakeup_enabled ?? null,
    },
    {
      key: "hdmi_control_auto_device_off_enabled",
      title: "Auto-off with the TV",
      desc: "This device sleeps when the TV does",
      value: tweaks?.hdmi_control_auto_device_off_enabled ?? null,
    },
    {
      key: "hdmi_system_audio_control_enabled",
      title: "System audio control",
      desc: "Volume goes to the receiver",
      value: tweaks?.hdmi_system_audio_control_enabled ?? null,
    },
  ]);

  const frameRate = $derived(tweaks?.match_content_frame_rate ?? null);
  const surroundMode = $derived(tweaks?.encoded_surround_output ?? null);
  const audioFormats = $derived(
    (tweaks?.encoded_surround_output_enabled_formats ?? "")
      .split(",")
      .map((value) => value.trim())
      .filter(Boolean),
  );
  const surroundModes = [
    { value: "0", label: "Auto" },
    { value: "1", label: "Never" },
    { value: "2", label: "Always" },
    { value: "3", label: "Manual" },
  ];
  const audioChoices = [
    { value: "5", label: "Dolby Digital (AC-3)" },
    { value: "6", label: "Dolby Digital Plus (E-AC-3)" },
    { value: "18", label: "E-AC-3 JOC (Atmos)" },
    { value: "14", label: "Dolby TrueHD" },
    { value: "19", label: "Dolby MAT" },
    { value: "7", label: "DTS" },
    { value: "8", label: "DTS-HD" },
  ];
  function audioLabel(value: string): string {
    return audioChoices.find((choice) => choice.value === value)?.label
      ?? ({ "26": "MPEG-H LC L4", "27": "DTS UHD P1" }[value])
      ?? `Encoding ${value}`;
  }
  function setSurroundMode(value: string) {
    apply(
      value === "" ? "audio-reset" : `audio-${value}`,
      (target) => api.writeSetting(target, "global", "encoded_surround_output", value),
      value === "" ? "Audio passthrough reset to the device default." : "Surround policy updated.",
    );
  }
  function toggleAudioFormat(value: string) {
    const next = audioFormats.includes(value)
      ? audioFormats.filter((format) => format !== value)
      : [...audioFormats, value];
    apply(
      "audio-formats",
      (target) => api.writeSetting(target, "global", "encoded_surround_output_enabled_formats", next.join(",")),
      "Manual audio formats updated.",
    );
  }
  function numericSetting(value: string | null | undefined): number | null {
    if (value == null || !value.trim()) return null;
    const number = Number(value);
    return Number.isFinite(number) ? number : null;
  }
  const animScale = $derived(
    tweaks?.window_animation_scale != null ? parseFloat(tweaks.window_animation_scale) : null,
  );
  const animMixed = $derived(
    tweaks != null &&
      !(
        numericSetting(tweaks.window_animation_scale) === numericSetting(tweaks.transition_animation_scale) &&
        numericSetting(tweaks.window_animation_scale) === numericSetting(tweaks.animator_duration_scale)
      ),
  );
  const longPress = $derived(
    tweaks?.long_press_timeout != null ? parseInt(tweaks.long_press_timeout, 10) : null,
  );
  const dnsMode = $derived(dns?.mode ?? null);

  const ssComponent = $derived(tweaks?.screensaver_components ?? null);
  const ssEnabled = $derived(tweaks?.screensaver_enabled ?? null);
  const ssIsBasic = $derived(ssEnabled !== "0" && ssComponent === BASIC_DAYDREAM);
  const ssIsOff = $derived(ssEnabled === "0");
  const ssAtOriginal = $derived(
    screensaverOriginal != null &&
      (screensaverOriginal.components ?? null) === ssComponent &&
      (screensaverOriginal.enabled ?? null) === ssEnabled,
  );

  function wmValue(block: string | undefined, kind: "Physical" | "Override"): string | null {
    if (!block) return null;
    for (const line of block.split("\n")) {
      const m = line.trim().match(/^(Physical|Override)\s+\w+:\s*(.+)$/i);
      if (m && m[1].toLowerCase() === kind.toLowerCase()) return m[2].trim();
    }
    return null;
  }
  const physicalSize = $derived(wmValue(scaling?.size, "Physical"));
  const overrideSize = $derived(wmValue(scaling?.size, "Override"));
  const physicalDensity = $derived(wmValue(scaling?.density, "Physical"));
  const overrideDensity = $derived(wmValue(scaling?.density, "Override"));
  // The override is what the TV is actually rendering at; show it first and
  // never present the physical panel size as the current setting.
  const scaleLine = $derived.by(() => {
    if (overrideSize) {
      const density = overrideDensity ?? physicalDensity;
      return `${overrideSize}${density ? ` @ ${density}` : ""} · panel ${physicalSize ?? "—"}`;
    }
    if (overrideDensity) {
      return `${physicalSize ?? "Size not reported"} @ ${overrideDensity} · density override`;
    }
    if (physicalSize) {
      return `${physicalSize}${physicalDensity ? ` @ ${physicalDensity}` : ""} · device default`;
    }
    return "—";
  });

  const framePresets: { label: string; value: string }[] = [
    { label: "Never", value: "0" },
    { label: "Seamless", value: "1" },
    { label: "Always", value: "2" },
  ];
  const animPresets: { label: string; value: string }[] = [
    { label: "Off", value: "0" },
    { label: "0.5×", value: "0.5" },
    { label: "1×", value: "1" },
  ];
  const longPressPresets = [300, 400, 500, 750];
  const scalePresets: { label: string; value: DisplayScalePreset }[] = [
    { label: "4K", value: "uhd_4k" },
    { label: "1080p", value: "fhd_1080p" },
    { label: "720p", value: "hd_720p" },
    { label: "Reset", value: "reset" },
  ];

  function scaleActive(preset: DisplayScalePreset): boolean {
    if (!scaling || scalingError) return false;
    if (preset === "reset") return !!physicalSize && !overrideSize && !overrideDensity;
    const expected = preset === "uhd_4k" ? ["3839x2160", "640"]
      : preset === "fhd_1080p" ? ["1920x1080", "320"] : ["1280x720", "213"];
    return !!(overrideSize || overrideDensity) && (overrideSize ?? physicalSize) === expected[0]
      && (overrideDensity ?? physicalDensity) === expected[1];
  }
  const scalingCustom = $derived(!!scaling && !!(overrideSize || overrideDensity)
    && !["uhd_4k", "fhd_1080p", "hd_720p"].some((p) => scaleActive(p as DisplayScalePreset)));

  function triLabel(v: string | null): string {
    return v === "1" ? "On" : v === "0" ? "Off" : v == null ? "Unset (TV default)" : `Unrecognized (${v})`;
  }
  function frameLabel(v: string | null): string {
    return v === "0"
      ? "Never"
      : v === "1"
        ? "Seamless only"
        : v === "2"
          ? "Always"
          : v == null ? "Unset (device default)" : `Unrecognized (${v})`;
  }
  function animLabel(): string {
    if (tweaks == null) return "—";
    if (animMixed) {
      return `Mixed: ${tweaks.window_animation_scale ?? "unset"} / ${
        tweaks.transition_animation_scale ?? "unset"
      } / ${tweaks.animator_duration_scale ?? "unset"}`;
    }
    const w = tweaks.window_animation_scale;
    return w == null ? "Unset (device default)" : w === "0" ? "Off" : `${w}×`;
  }
  function screensaverLabel(component: string | null, enabled: string | null): string {
    if (enabled === "0") return "Off";
    if (!component) return "None set";
    if (component === BASIC_DAYDREAM) return "Basic Daydream";
    const match = component.match(/^([A-Za-z]\w*(?:\.\w+)+)\/(?:\.[A-Za-z_$][\w.$]*|[A-Za-z_$][\w.$]*)$/);
    return (match && screensaverNames[match[1]]) || "Custom screensaver";
  }

  function rawScreensaver(component: string | null): string {
    return component == null ? "Not reported" : component || "None set";
  }

  function toggleCec(row: { key: string; title: string; value: string | null }) {
    const next = row.value === "1" ? "0" : "1";
    apply(
      `cec-${row.key}`,
      (target) => api.writeSetting(target, "global", row.key, next),
      `${row.title} turned ${next === "1" ? "on" : "off"}.`,
    );
  }
  function resetCec() {
    apply("cec-reset", writeAll("global", CEC_KEYS, ""), "HDMI-CEC reset to device defaults.");
  }
  function setFrameRate(value: string) {
    apply(
      `fr-${value}`,
      (target) => api.writeSetting(target, "secure", "match_content_frame_rate", value),
      `Frame-rate matching set to ${frameLabel(value).toLowerCase()}.`,
    );
  }
  function resetFrameRate() {
    apply(
      "fr-reset",
      writeAll("secure", ["match_content_frame_rate"], ""),
      "Frame-rate matching reset to the device default.",
    );
  }
  const ANIM_KEYS = [
    "window_animation_scale",
    "transition_animation_scale",
    "animator_duration_scale",
  ];
  function setAnim(value: string) {
    // Animation speed is three scales in lockstep — write all so the UI is
    // consistent (window / transition / animator).
    apply(`anim-${value}`, writeAll("global", ANIM_KEYS, value), "Animation speed updated.");
  }
  function resetAnim() {
    apply(
      "anim-reset",
      writeAll("global", ANIM_KEYS, ""),
      "Animation speed reset to the device default.",
    );
  }
  function setLongPress(ms: number) {
    apply(
      `lp-${ms}`,
      (target) => api.writeSetting(target, "secure", "long_press_timeout", String(ms)),
      `Long-press timeout set to ${ms}ms.`,
    );
  }
  function resetLongPress() {
    apply(
      "lp-reset",
      writeAll("secure", ["long_press_timeout"], ""),
      "Long-press timeout reset to the device default.",
    );
  }

  // Configure the component before enabling Daydream so a failed component
  // write cannot activate the previous/default dream. Off disables first.
  function writeScreensaver(key: string, component: string, enabled: string, successMsg: string) {
    const connection = session.generation;
    const turningOff = enabled === "0";
    const firstKey = turningOff ? "screensaver_enabled" : "screensaver_components";
    const secondKey = turningOff ? "screensaver_components" : "screensaver_enabled";
    apply(
      key,
      async (target) => {
        const first = await api.writeSetting(target, "secure", firstKey, turningOff ? enabled : component);
        if (!first.ok) {
          return {
            ok: false,
            message: turningOff
              ? `The TV refused the screensaver change (${first.message.trim() || "no reason given"}). Nothing changed.`
              : `The TV refused the screensaver choice (${first.message.trim() || "no reason given"}). Nothing changed.`,
          };
        }
        if (connection !== session.generation || !session.isConnected || target !== session.serial) throw new Error("TV connection changed.");
        const second = await api.writeSetting(target, "secure", secondKey, turningOff ? component : enabled);
        if (!second.ok) return {
          ok: false,
          message: `${second.message.trim() || "Couldn't finish updating the screensaver."} The ${turningOff ? "on/off setting" : "screensaver choice"} was saved, but the ${turningOff ? "screensaver choice" : "on/off setting"} wasn't confirmed. Refresh to check the current settings.`,
        };
        return second;
      },
      successMsg,
    );
  }
  function setBasicDaydream() {
    writeScreensaver("ss-basic", BASIC_DAYDREAM, "1", "Screensaver set to Basic Daydream.");
  }
  function screensaverOff() {
    writeScreensaver("ss-off", "", "0", "Screensaver turned off.");
  }
  function restoreScreensaver() {
    const original = screensaverOriginal;
    if (!original) return;
    writeScreensaver(
      "ss-restore",
      original.components ?? "",
      original.enabled ?? "",
      "Previous screensaver restored.",
    );
  }

  function setScaling(preset: DisplayScalePreset) {
    apply(
      `scale-${preset}`,
      (target) => api.setDisplayScaling(target, preset),
      "Display scaling applied.",
    );
  }
  function confirmScaling() {
    const preset = scaleConfirm;
    scaleConfirm = null;
    if (preset) setScaling(preset);
  }
  function setDns(mode: string) {
    if (mode === "hostname") {
      dnsEditing = true;
      return;
    }
    dnsEditing = false;
    apply(`dns-${mode}`, (target) => api.setPrivateDns(target, mode),
      mode === "off" ? "Private DNS off." : "Private DNS set to automatic.");
  }
  function applyDnsHost() {
    const h = dnsHost.trim();
    if (!h) return;
    apply("dns-host", (target) => api.setPrivateDns(target, "hostname", h),
      "Private DNS hostname applied.");
  }

  function animActive(value: string): boolean {
    if (animScale == null || animMixed) return false;
    return Math.abs(animScale - parseFloat(value)) < 0.001;
  }

  const scaleConfirmMessage = $derived(
    scaleConfirm === "reset"
      ? "Clears the size and density override so the TV goes back to its own defaults. The screen will flicker while it redraws."
      : scaleConfirm === "uhd_4k"
        ? "Sets the UI to 4K (3839×2160, density 640). The screen will flicker and some apps redraw; use Reset if anything looks wrong."
        : scaleConfirm === "hd_720p"
          ? "Sets the UI to 720p (1280×720, density 213). Lightest on the TV, but menus look softer. Use Reset if anything looks wrong."
          : "Sets the UI to 1080p (1920×1080, density 320). The screen will flicker and some apps redraw; use Reset if anything looks wrong.",
  );

  const perf = $derived(tweaks?.performance ?? null);
  const dcSupported = $derived(perf?.device_config_supported ?? false);
  const wakeupsUnsupported = $derived(
    perf != null && perf.alarm_backend === "unsupported" && perf.jobscheduler_backend === "unsupported",
  );
  const cachedCap = $derived(tweaks?.cached_process_limit ?? null);
  const capOverride = $derived(perf?.max_cached_processes_override ?? null);
  const legacyBgLimit = $derived(tweaks?.background_process_limit ?? null);
  function toggleLabel(state: TuningToggleState | null | undefined): string {
    if (state === "on") return "On";
    if (state === "custom") return "Custom";
    return "Default (off)";
  }
  function runPerformance(key: string, action: PerformanceTuningAction, fallbackMsg: string) {
    apply(key, (target) => api.setPerformanceTuning(target, action), fallbackMsg, true);
  }

  const showHooks = $derived(
    hooks === "enabled" || hooks === "disabled" ||
      (hooksError !== "" && session.connectedDevice?.device_type === "shield"),
  );
  const showAssistant = $derived(
    assistant === "granted" || assistant === "revoked" || assistantError !== "",
  );
</script>

{#snippet readError(message: string)}
  <div class="card-error">
    <p class="error small">{message}</p>
    <button class="l-btn" disabled={busy !== ""} onclick={load}>Retry</button>
  </div>
{/snippet}

<div class="screen">
  <div class="topline">
    <div class="header-info">
      <h3 class="header-title">Tweaks</h3>
      <span class="device-subtitle">{session.deviceLabel}</span>
    </div>
    <div class="header-actions">
      <button
        class="iconbtn"
        aria-label="Re-read settings"
        disabled={busy !== "" || loading}
        onclick={load}
      >
        <span class="msr">refresh</span>
      </button>
      <FindRemoteButton />
    </div>
  </div>

  <HelpSheet title="About these settings">
    <p class="intro">
      Settings Android hides or buries, read directly from the TV. Reset puts a setting back to
      the TV's default.
    </p>
  </HelpSheet>

  {#if !session.isPro}
    <div class="pro-banner">
      <span class="msr">lock</span>
      <span class="pro-banner-text">Reading settings is free. Changing them is a Pro feature.</span>
      <button class="pro-banner-btn" onclick={() => (showPaywall = true)}>Unlock</button>
    </div>
  {/if}

  {#if loading}
    <div class="center">
      <span class="statuspill live"><span class="pdot blink"></span>Reading settings…</span>
    </div>
  {:else if noDevice}
    <p class="error">{noDevice}</p>
    <button class="primary" onclick={load}>Retry</button>
    <div class="spacer"></div>
  {:else}
    <div class="tweaks-content">
      <span class="section-label nomargin">Remote &amp; buttons</span>
      <div class="tweak-group">
        {#if showHooks}
          <div class="tweak-row column" data-tweak="hooks">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">stadia_controller</span>
              <div class="t-info">
                <span class="t-title">Nvidia System Hooks</span>
                <span class="t-desc">
                  {#if hooksError}
                    Couldn't read the current state
                  {:else}
                    Current: <span class="state">{hooks === "disabled" ? "Hooks off" : "Hooks on"}</span>
                  {/if}
                </span>
              </div>
            </div>
            <HelpSheet title="About System Hooks">
              <p class="t-note">
                The hooks make the Xbox Guide button act as Home. Disabling them can fix Guide
                button conflicts in Steam Link and Moonlight. They don't control the Shield remote's
                Netflix button, which is handled in firmware; use a button remapper app for that.
                Re-enabling the hooks is always free.
              </p>
            </HelpSheet>
            {#if hooksError}
              {@render readError(hooksError)}
            {:else}
              <div class="segmented" role="group" aria-label="Nvidia System Hooks">
                <button
                  class="seg"
                  class:active={hooks === "enabled"}
                  class:busy={busy === "hooks-on"}
                  aria-pressed={hooks === "enabled"}
                  disabled={busy !== ""}
                  onclick={() => setHooks(true)}>On</button
                >
                <button
                  class="seg"
                  class:active={hooks === "disabled"}
                  class:busy={busy === "hooks-off"}
                  aria-pressed={hooks === "disabled"}
                  disabled={busy !== ""}
                  onclick={() => setHooks(false)}>Off</button
                >
              </div>
            {/if}
          </div>
        {/if}

        {#if showAssistant}
          <div class="tweak-row column" data-tweak="assistant">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">settings_remote</span>
              <div class="t-info">
                <span class="t-title">Remote Assistant button</span>
                <span class="t-desc">
                  {#if assistantError}
                    Couldn't read the microphone permission
                  {:else}
                    Current: <span class="state">{assistant === "revoked" ? "Mic off" : "Mic on"}</span>
                  {/if}
                </span>
              </div>
            </div>
            <p class="t-note">
              Off revokes Google's microphone permission. Voice search in the Play Store also stops working; the Assistant may still open briefly.
            </p>
            {#if assistantError}
              {@render readError(assistantError)}
            {:else}
              <div class="segmented" role="group" aria-label="Remote Assistant button">
                <button
                  class="seg"
                  class:active={assistant === "granted"}
                  class:busy={busy === "mic-on"}
                  aria-pressed={assistant === "granted"}
                  disabled={busy !== ""}
                  onclick={() => setAssistant(true)}>On</button
                >
                <button
                  class="seg"
                  class:active={assistant === "revoked"}
                  class:busy={busy === "mic-off"}
                  aria-pressed={assistant === "revoked"}
                  disabled={busy !== ""}
                  onclick={() => setAssistant(false)}>Off</button
                >
              </div>
            {/if}
          </div>
        {/if}

        {#if tweaksError}
          {@render readError(tweaksError)}
        {:else}
          <div class="tweak-row column">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">touch_app</span>
              <div class="t-info">
                <span class="t-title">Long-press timeout</span>
                <span class="t-desc">
                  Current: <span class="state">{longPress != null ? `${longPress} ms` : "Unset (default 400 ms)"}</span>
                </span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "lp-reset"}
                disabled={busy !== ""}
                onclick={resetLongPress}
                aria-label="Reset long-press timeout"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <HelpSheet title="About long presses">
              <p class="t-note">How long you hold OK before it counts as a long press.</p>
            </HelpSheet>
            <p class="t-note">Shorter reacts sooner but makes accidental long presses more likely.</p>
            <div class="segmented">
              {#each longPressPresets as ms (ms)}
                <button
                  class="seg"
                  class:active={longPress === ms}
                  class:busy={busy === `lp-${ms}`}
                  disabled={busy !== ""}
                  onclick={() => setLongPress(ms)}>{ms}</button
                >
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <span class="section-label">Picture &amp; sound</span>
      <div class="tweak-group">
        {#if tweaksError}
          {@render readError(tweaksError)}
        {:else}
          <div class="tweak-row column">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">settings_input_hdmi</span>
              <div class="t-info">
                <span class="t-title">HDMI-CEC</span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "cec-reset"}
                disabled={busy !== ""}
                onclick={resetCec}
                aria-label="Reset HDMI-CEC"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <div class="subrows">
              {#each cecRows as row (row.key)}
                <div class="subrow">
                  <div class="t-info">
                    <span class="t-subtitle">{row.title}</span>
                    <span class="t-desc">{row.desc} · <span class="state">{triLabel(row.value)}</span></span>
                  </div>
                  <button
                    class="switch"
                    class:on={row.value === "1"}
                    class:unset={row.value == null}
                    class:busy={busy === `cec-${row.key}`}
                    disabled={busy !== ""}
                    onclick={() => toggleCec(row)}
                    aria-label={`${row.title}: ${triLabel(row.value)}`}
                  >
                    <span class="knob"></span>
                  </button>
                </div>
              {/each}
            </div>
          </div>

          <div class="tweak-row column">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">sync_alt</span>
              <div class="t-info">
                <span class="t-title">Match content frame rate</span>
                <span class="t-desc">Current: <span class="state">{frameLabel(frameRate)}</span></span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "fr-reset"}
                disabled={busy !== ""}
                onclick={resetFrameRate}
                aria-label="Reset frame-rate matching"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <HelpSheet title="About frame-rate matching">
              <p class="t-note">
                Lets apps switch the TV's refresh rate to match the video, such as 24 Hz for films.
                Seamless only switches without a black screen. The app and TV both have to support it.
              </p>
            </HelpSheet>
            <div class="segmented">
              {#each framePresets as p (p.value)}
                <button
                  class="seg"
                  class:active={frameRate === p.value}
                  class:busy={busy === `fr-${p.value}`}
                  disabled={busy !== ""}
                  onclick={() => setFrameRate(p.value)}>{p.label}</button
                >
              {/each}
            </div>
          </div>

          <div class="tweak-row column">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">audiotrack</span>
              <div class="t-info">
                <span class="t-title">Audio passthrough</span>
                <span class="t-desc">Current: <span class="state">{surroundModes.find((mode) => mode.value === surroundMode)?.label ?? (surroundMode == null ? "Default / unset" : `Unknown (${surroundMode})`)}</span></span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "audio-reset"}
                disabled={busy !== ""}
                onclick={() => setSurroundMode("")}
                aria-label="Reset audio policy"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <p class="t-note">Manual overrides can cause silence on unsupported equipment.</p>
            <HelpSheet title="About audio passthrough">
              <p class="t-note">
                Actual playback depends on your receiver and app. In Manual, only the formats you
                check are enabled; formats this list doesn't show are left as they are.
              </p>
            </HelpSheet>
            <div class="segmented">
              {#each surroundModes as mode (mode.value)}
                <button class="seg" class:active={surroundMode === mode.value} class:busy={busy === `audio-${mode.value}`} disabled={busy !== ""} onclick={() => setSurroundMode(mode.value)} aria-label={`Surround ${mode.label}`}>{mode.label}</button>
              {/each}
            </div>
            {#if surroundMode === "3"}
              <p class="t-desc" id="audio-formats-note">Enable only formats supported by your receiver.</p>
              <div class="format-list" role="group" aria-label="Manual audio formats" aria-describedby="audio-formats-note">
                {#each audioChoices as format (format.value)}
                  <label class="format-row">
                    <input
                      class="format-check"
                      type="checkbox"
                      checked={audioFormats.includes(format.value)}
                      disabled={busy !== ""}
                      onchange={() => toggleAudioFormat(format.value)}
                    />
                    <span class="format-label">{format.label}</span>
                  </label>
                {/each}
              </div>
              <span class="t-desc">Configured: {audioFormats.length ? audioFormats.map(audioLabel).join(", ") : "None / unset"}</span>
            {/if}
          </div>
        {/if}

        <div class="tweak-row column">
          <div class="t-row-head">
            <span class="msr t-icon" aria-hidden="true">aspect_ratio</span>
            <div class="t-info">
              <span class="t-title">Display scaling (advanced)</span>
              <span class="t-desc mono">{scalingError ? "Couldn't read the current size" : scaleLine}{scalingCustom ? " · Custom size / density" : ""}</span>
            </div>
          </div>
          <p class="t-note">Restarting the TV does not undo this; use Reset.</p>
          <HelpSheet title="About display scaling">
            <p class="t-note">
              The resolution and size Android draws its menus at. The TV's output resolution doesn't
              change, and video still plays at its own resolution.
            </p>
            <p class="t-note">
              Most Android TV devices, the Shield included, draw menus at 1080p and upscale them on a
              4K TV. 4K draws them natively for sharper text, mostly useful with a third-party launcher
              built for it, at the cost of more load on the TV.
            </p>
            <p class="t-note">
              This is an advanced setting. The stock launcher and many apps are designed for their
              device's default, so other sizes can look too small, cropped or oddly spaced. If you
              don't have a reason to change it, leave it on Reset.
            </p>
          </HelpSheet>
          <div class="segmented scaling-presets">
            {#each scalePresets as p (p.value)}
              <button
                class="seg"
                class:active={scaleActive(p.value)}
                aria-pressed={scaleActive(p.value)}
                class:busy={busy === `scale-${p.value}`}
                disabled={busy !== ""}
                onclick={() => (scaleConfirm = p.value)}>{p.label}</button
              >
            {/each}
          </div>
          {#if scalingError}
            <p class="error small">{scalingError}</p>
          {/if}
        </div>
      </div>

      <span class="section-label">Interface</span>
      <div class="tweak-group">
        {#if tweaksError}
          {@render readError(tweaksError)}
        {:else}
          <div class="tweak-row column" data-tweak="screensaver">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">smart_display</span>
              <div class="t-info">
                <span class="t-title">Screensaver</span>
                <span class="t-desc">Current: <span class="state wrap">{screensaverLabel(ssComponent, ssEnabled)}</span></span>
              </div>
            </div>
            <HelpSheet title="About screensavers">
              <p class="t-note">
                Chooses the screensaver (Daydream) that runs when the TV is idle. Basic Daydream is
                Android's built-in one. Names come from the app catalog; Restore previous also
                brings back a custom screensaver this app can't name.
              </p>
              <p class="t-note">
                Previous is what was set when Tweaks first read this TV.
              </p>
            </HelpSheet>
            <div class="segmented">
              <button
                class="seg"
                class:active={ssIsBasic}
                class:busy={busy === "ss-basic"}
                aria-pressed={ssIsBasic}
                disabled={busy !== ""}
                onclick={setBasicDaydream}>Basic Daydream</button
              >
              <button
                class="seg"
                class:active={ssIsOff}
                class:busy={busy === "ss-off"}
                aria-pressed={ssIsOff}
                disabled={busy !== ""}
                onclick={screensaverOff}>Off</button
              >
            </div>
            {#if !ssIsBasic && !ssIsOff}
              <span class="t-desc">{ssComponent ? "Another screensaver is set; neither option above matches it." : "No explicit screensaver is configured; the TV may use its default."}</span>
            {/if}
            {#if screensaverOriginal}
              <button
                class="restore-btn"
                class:busy={busy === "ss-restore"}
                disabled={busy !== "" || ssAtOriginal}
                onclick={restoreScreensaver}
              >
                <span class="msr">history</span>
                <span class="restore-copy">
                  <span>Restore previous</span>
                  <span class="mono restore-value">{screensaverLabel(screensaverOriginal.components, screensaverOriginal.enabled)}</span>
                </span>
              </button>
            {/if}
            <details class="screensaver-details">
              <summary>Component details</summary>
              <p>Current: <span class="mono">{rawScreensaver(ssComponent)}</span></p>
              {#if screensaverOriginal}
                <p>Previous: <span class="mono">{rawScreensaver(screensaverOriginal.components)}</span></p>
              {/if}
            </details>
          </div>

          <div class="tweak-row column">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">animation</span>
              <div class="t-info">
                <span class="t-title">Animation speed</span>
                <span class="t-desc">Current: <span class="state">{animLabel()}</span></span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "anim-reset"}
                disabled={busy !== ""}
                onclick={resetAnim}
                aria-label="Reset animation speed"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <HelpSheet title="About animation speed">
              <p class="t-note">Sets Android's three animation speeds together. 0.5× makes menus feel quicker.</p>
            </HelpSheet>
            <div class="segmented">
              {#each animPresets as p (p.value)}
                <button
                  class="seg"
                  class:active={animActive(p.value)}
                  class:busy={busy === `anim-${p.value}`}
                  disabled={busy !== ""}
                  onclick={() => setAnim(p.value)}>{p.label}</button
                >
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <span class="section-label">Network</span>
      <div class="tweak-group">
        <div class="tweak-row column">
          <div class="t-row-head">
            <span class="msr t-icon" aria-hidden="true">dns</span>
            <div class="t-info">
              <span class="t-title">Private DNS</span>
              <span class="t-desc">
                {#if dnsError}
                  Couldn't read the current mode
                {:else}
                  Current: <span class="state">{dnsMode === "off"
                    ? "Off"
                    : dnsMode === "opportunistic"
                      ? "Automatic"
                      : dnsMode === "hostname"
                        ? dns?.hostname
                          ? `Custom (${dns.hostname})`
                          : "Custom"
                        : dnsMode == null ? "Not explicitly set (TV default)" : `Unrecognized mode (${dnsMode})`}</span>
                {/if}
              </span>
            </div>
          </div>
          <p class="t-note">A failed test switches the TV back to Automatic.</p>
          <div class="segmented">
            <button class="seg" class:active={dnsMode === "off"} aria-pressed={dnsMode === "off"} class:busy={busy === "dns-off"} disabled={busy !== ""} onclick={() => setDns("off")}>Off</button>
            <button class="seg" class:active={dnsMode === "opportunistic"} aria-pressed={dnsMode === "opportunistic"} class:busy={busy === "dns-opportunistic"} disabled={busy !== ""} onclick={() => setDns("opportunistic")}>Auto</button>
            <button class="seg" class:active={dnsMode === "hostname"} aria-pressed={dnsMode === "hostname"} aria-expanded={dnsEditing} disabled={busy !== ""} onclick={() => setDns("hostname")}>Custom</button>
          </div>
          {#if dnsEditing}
            <div class="dns-input-row">
              <input class="dns-input mono" bind:value={dnsHost} placeholder="dns.adguard.com" aria-label="Private DNS hostname" onkeydown={(e) => e.key === "Enter" && applyDnsHost()} />
              <button class="primary small-inline" disabled={!dnsHost.trim() || busy !== ""} onclick={applyDnsHost}>Apply</button>
            </div>
          {/if}
          {#if dnsError}
            <p class="error small">{dnsError}</p>
          {/if}
        </div>
      </div>

      {#if preferences.performanceTuning}
        <span class="section-label">Performance &amp; memory <span class="beta-tag">Beta</span></span>
        <div class="tweak-group">
        {#if tweaksError}
          {@render readError(tweaksError)}
        {:else}
          <div class="tweak-row column" data-tweak="cached-process-cap">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">memory</span>
              <div class="t-info">
                <span class="t-title">Background process cap</span>
                <span class="t-desc">
                  Current: <span class="state">{cachedCap != null ? `Up to ${cachedCap} cached apps` : "Not reported"}</span>{capOverride ? ` · override ${capOverride}` : ""}
                </span>
              </div>
              <button
                class="reset-btn"
                class:busy={busy === "perf-cap-reset"}
                disabled={busy !== "" || !dcSupported}
                onclick={() => runPerformance("perf-cap-reset", { kind: "background_process_cap", preset: "reset" }, "Background process cap reset.")}
                aria-label="Reset background process cap"
              >
                <span class="msr">restart_alt</span>Reset
              </button>
            </div>
            <HelpSheet title="About background process cap">
              <p class="t-note">
                Caps how many idle apps Android keeps cached in RAM using <code>device_config</code>
                (<code>activity_manager/max_cached_processes</code>). Lower caps free RAM on 2–3 GB
                devices, though background apps may cold-start more often.
              </p>
              <p class="t-note">
                Requires Android 10 or newer. On some Google TV builds, Google Play Services
                background flag sync (Phenotype) may reset <code>device_config</code> overrides back
                to defaults after a sync or reboot.
              </p>
            </HelpSheet>
            {#if !dcSupported}
              <p class="t-note">Requires Android 10 or newer (<code>device_config</code> unavailable).</p>
            {/if}
            <div class="segmented" role="group" aria-label="Background process cap">
              <button
                class="seg"
                class:active={capOverride === "8"}
                aria-pressed={capOverride === "8"}
                class:busy={busy === "perf-cap-8"}
                disabled={busy !== "" || !dcSupported}
                onclick={() => runPerformance("perf-cap-8", { kind: "background_process_cap", preset: "moderate" }, "Background process cap set to 8 apps.")}
              >8 apps</button>
              <button
                class="seg"
                class:active={capOverride === "4"}
                aria-pressed={capOverride === "4"}
                class:busy={busy === "perf-cap-4"}
                disabled={busy !== "" || !dcSupported}
                onclick={() => runPerformance("perf-cap-4", { kind: "background_process_cap", preset: "strict" }, "Background process cap set to 4 apps.")}
              >4 apps</button>
            </div>
            {#if legacyBgLimit != null}
              <p class="t-note">Old setting <code>global.background_process_limit = {legacyBgLimit}</code> is ignored on Android 11.</p>
              <button
                class="restore-btn"
                class:busy={busy === "legacy-bg-clear"}
                disabled={busy !== ""}
                onclick={() => apply("legacy-bg-clear", (target) => api.writeSetting(target, "global", "background_process_limit", ""), "Old background process setting removed.", true)}
              >
                <span class="msr">delete</span>
                <span class="restore-copy">
                  <span>Remove old setting</span>
                </span>
              </button>
            {/if}
          </div>

          <div class="tweak-row column" data-tweak="app-compaction">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">cleaning_services</span>
              <div class="t-info">
                <span class="t-title">App compaction</span>
                <span class="t-desc">
                  Current: <span class="state">{perf?.use_compaction_live === true ? "Enabled" : perf?.use_compaction_live === false ? "Disabled" : perf?.use_compaction_override === "true" ? "Override set" : "Not reported"}</span>
                </span>
              </div>
            </div>
            <HelpSheet title="About app compaction">
              <p class="t-note">
                Enables Android's <code>CachedAppOptimizer</code> (<code>activity_manager/use_compaction</code>)
                to compress inactive background app memory pages, at the cost of slight background CPU work.
              </p>
              <p class="t-note">
                Requires Android 10 or newer. On some Google TV builds, Play Services Phenotype sync
                may reset <code>device_config</code> flags.
              </p>
            </HelpSheet>
            {#if !dcSupported}
              <p class="t-note">Requires Android 10 or newer (<code>device_config</code> unavailable).</p>
            {/if}
            <div class="segmented" role="group" aria-label="App compaction">
              <button
                class="seg"
                class:active={perf?.use_compaction_live === true || perf?.use_compaction_override === "true"}
                aria-pressed={perf?.use_compaction_live === true || perf?.use_compaction_override === "true"}
                class:busy={busy === "perf-compaction-on"}
                disabled={busy !== "" || !dcSupported}
                onclick={() => runPerformance("perf-compaction-on", { kind: "app_compaction", enabled: true }, "App compaction enabled.")}
              >On</button>
              <button
                class="seg"
                class:active={dcSupported && perf?.use_compaction_override == null && perf?.use_compaction_live === false}
                aria-pressed={dcSupported && perf?.use_compaction_override == null && perf?.use_compaction_live === false}
                class:busy={busy === "perf-compaction-off"}
                disabled={busy !== "" || !dcSupported}
                onclick={() => runPerformance("perf-compaction-off", { kind: "app_compaction", enabled: false }, "App compaction reset.")}
              >Default</button>
            </div>
          </div>

          <div class="tweak-row column" data-tweak="slow-service-restarts">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">history</span>
              <div class="t-info">
                <span class="t-title">Slow service restarts</span>
                <span class="t-desc">Current: <span class="state">{toggleLabel(perf?.slow_service_restarts)}</span></span>
              </div>
            </div>
            <HelpSheet title="About slow service restarts">
              <p class="t-note">
                Increases background service restart backoff in <code>global.activity_manager_constants</code>
                (<code>service_restart_duration=30000</code>, <code>service_min_restart_time_between=60000</code>)
                so killed services wait longer before respawning. Preserves all other keys in
                <code>activity_manager_constants</code>.
              </p>
            </HelpSheet>
            <div class="segmented" role="group" aria-label="Slow service restarts">
              <button
                class="seg"
                class:active={perf?.slow_service_restarts === "on"}
                aria-pressed={perf?.slow_service_restarts === "on"}
                class:busy={busy === "perf-restarts-on"}
                disabled={busy !== ""}
                onclick={() => runPerformance("perf-restarts-on", { kind: "slow_service_restarts", enabled: true }, "Slow service restarts enabled.")}
              >On</button>
              <button
                class="seg"
                class:active={perf?.slow_service_restarts === "off"}
                aria-pressed={perf?.slow_service_restarts === "off"}
                class:busy={busy === "perf-restarts-off"}
                disabled={busy !== ""}
                onclick={() => runPerformance("perf-restarts-off", { kind: "slow_service_restarts", enabled: false }, "Slow service restarts reset.")}
              >Default</button>
            </div>
          </div>

          <div class="tweak-row column" data-tweak="bg-cpu-limit">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">bolt</span>
              <div class="t-info">
                <span class="t-title">Background CPU limit</span>
                <span class="t-desc">Current: <span class="state">{toggleLabel(perf?.bg_cpu_limit)}</span></span>
              </div>
            </div>
            <HelpSheet title="About background CPU limit">
              <p class="t-note">
                Tightens background CPU checks in <code>global.activity_manager_constants</code>
                (<code>power_check_interval=60000</code>, <code>power_check_max_cpu_1..4=10/10/5/2</code>).
                Background downloads or library scans may be throttled faster. Preserves all other
                keys in <code>activity_manager_constants</code>.
              </p>
            </HelpSheet>
            <div class="segmented" role="group" aria-label="Background CPU limit">
              <button
                class="seg"
                class:active={perf?.bg_cpu_limit === "on"}
                aria-pressed={perf?.bg_cpu_limit === "on"}
                class:busy={busy === "perf-cpu-on"}
                disabled={busy !== ""}
                onclick={() => runPerformance("perf-cpu-on", { kind: "bg_cpu_limit", enabled: true }, "Background CPU limit enabled.")}
              >On</button>
              <button
                class="seg"
                class:active={perf?.bg_cpu_limit === "off"}
                aria-pressed={perf?.bg_cpu_limit === "off"}
                class:busy={busy === "perf-cpu-off"}
                disabled={busy !== ""}
                onclick={() => runPerformance("perf-cpu-off", { kind: "bg_cpu_limit", enabled: false }, "Background CPU limit reset.")}
              >Default</button>
            </div>
          </div>

          <div class="tweak-row column" data-tweak="fewer-wakeups">
            <div class="t-row-head">
              <span class="msr t-icon" aria-hidden="true">cloud_sync</span>
              <div class="t-info">
                <span class="t-title">Fewer background wake-ups</span>
                <span class="t-desc">Current: <span class="state">{toggleLabel(perf?.fewer_wakeups)}</span></span>
              </div>
            </div>
            <HelpSheet title="About fewer wake-ups">
              <p class="t-note">
                Widens Alarm Manager interval limits and caps JobScheduler background concurrency
                (verified against live <code>dumpsys alarm</code> and <code>dumpsys jobscheduler</code>).
                Background sync and notifications may arrive less often.
              </p>
              <p class="t-note">
                Backend follows the TV's Android version: Android 10–11 use
                <code>global.alarm_manager_constants</code> and <code>global.job_scheduler_constants</code>;
                Android 12+ use <code>device_config</code> (<code>alarm_manager</code> and
                <code>jobscheduler</code>), where Play Services Phenotype sync may reset flags on
                some Google TV builds. Android 8–9 update Alarm Manager only.
              </p>
            </HelpSheet>
            {#if wakeupsUnsupported}
              <p class="t-note">Unavailable on this TV (Android version could not be confirmed).</p>
            {/if}
            <div class="segmented" role="group" aria-label="Fewer background wake-ups">
              <button
                class="seg"
                class:active={perf?.fewer_wakeups === "on"}
                aria-pressed={perf?.fewer_wakeups === "on"}
                class:busy={busy === "perf-wakeups-on"}
                disabled={busy !== "" || wakeupsUnsupported}
                onclick={() => runPerformance("perf-wakeups-on", { kind: "fewer_wakeups", enabled: true }, "Fewer background wake-ups enabled.")}
              >On</button>
              <button
                class="seg"
                class:active={perf?.fewer_wakeups === "off"}
                aria-pressed={perf?.fewer_wakeups === "off"}
                class:busy={busy === "perf-wakeups-off"}
                disabled={busy !== "" || wakeupsUnsupported}
                onclick={() => runPerformance("perf-wakeups-off", { kind: "fewer_wakeups", enabled: false }, "Background wake-ups reset.")}
              >Default</button>
            </div>
          </div>
        {/if}
      </div>
      {/if}
    </div>
    <div class="spacer"></div>
  {/if}

  <ConfirmDialog
    open={scaleConfirm !== null}
    icon="aspect_ratio"
    title={scaleConfirm === "reset" ? "Reset display scaling?" : "Change display scaling?"}
    message={scaleConfirmMessage}
    confirmLabel={scaleConfirm === "reset" ? "Reset" : "Apply"}
    onConfirm={confirmScaling}
    onCancel={() => (scaleConfirm = null)}
  />

  <PaywallSheet open={showPaywall} {navigate} onClose={() => (showPaywall = false)} />
  <Toast message={toast} type={toastType} />

  <BottomTabs active="tweaks" {navigate} />
</div>

<style>
  .header-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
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
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .header-actions .iconbtn:disabled {
    opacity: 0.5;
  }
  .topline {
    margin-bottom: 14px;
  }
  .intro {
    margin: 0 0 14px;
    font-size: 13px;
    line-height: 1.45;
    color: var(--muted);
  }

  .pro-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 13px;
    border-radius: 13px;
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent);
    margin-bottom: 14px;
  }
  .pro-banner .msr {
    font-size: 18px;
    color: var(--accent);
    flex: none;
  }
  .pro-banner-text {
    flex: 1;
    font-size: 12px;
    color: var(--text-soft);
    line-height: 1.4;
  }
  .pro-banner-btn {
    flex: none;
    background: var(--accent);
    color: var(--accent-ink);
    border: none;
    border-radius: 9px;
    padding: 7px 12px;
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }

  .tweaks-content {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .section-label {
    margin: 16px 0 8px;
  }
  .section-label.nomargin {
    margin: 0 0 8px;
  }
  .tweak-group {
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: 16px;
    overflow: hidden;
  }
  .tweak-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 15px;
    border-bottom: 1px solid var(--line);
  }
  .tweak-row:last-child {
    border-bottom: none;
  }
  .tweak-row.column {
    flex-direction: column;
    align-items: stretch;
    gap: 11px;
  }
  .t-row-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .t-icon {
    font-size: 22px;
    color: var(--text-soft);
    flex: none;
  }
  .t-info {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .t-title {
    font-size: 14px;
    font-weight: 600;
  }
  .t-subtitle {
    font-size: 13px;
    font-weight: 600;
  }
  .t-desc {
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }
  .t-desc .state {
    color: var(--text-soft);
    font-weight: 600;
  }
  .t-desc .state.wrap {
    overflow-wrap: anywhere;
  }
  .t-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--muted);
  }

  .restore-btn {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 11px;
    background: var(--canvas);
    color: var(--text-soft);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .restore-btn .msr {
    font-size: 18px;
    flex: none;
  }
  .restore-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .restore-btn.busy {
    opacity: 0.6;
  }
  .restore-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .screensaver-details {
    font-size: .75rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .screensaver-details summary {
    cursor: pointer;
    min-height: 44px;
    padding: 12px 0;
  }
  .screensaver-details summary:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 4px;
  }
  .restore-value {
    font-size: 10px;
    font-weight: 400;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .format-list {
    display: flex;
    flex-direction: column;
  }
  .format-row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    padding: 4px 0;
    border-top: 1px solid var(--line);
    cursor: pointer;
  }
  .format-row:first-child {
    border-top: none;
  }
  /* Sized here so the row never depends on the global input rule. */
  .format-check {
    flex: none;
    width: 20px;
    height: 20px;
    min-height: 0;
    margin: 0;
    padding: 0;
    border-radius: 4px;
    accent-color: var(--accent);
    cursor: pointer;
  }
  .format-check:disabled {
    cursor: default;
  }
  .format-check:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .format-label {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .subrows {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-left: 34px;
  }
  .subrow {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }
  .subrow:first-child {
    border-top: none;
  }

  .card-error {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 15px;
  }
  .error.small {
    font-size: 12px;
    margin: 0;
    flex: 1;
  }
  .l-btn {
    min-height: 38px;
    padding: 0 14px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 11px;
    background: var(--surface-2);
    color: var(--text);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    flex: none;
  }

  .reset-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 40px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 11px;
    background: var(--canvas);
    color: var(--muted);
    font-family: var(--sans);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    flex: none;
  }
  .reset-btn .msr {
    font-size: 15px;
  }
  .reset-btn:disabled {
    cursor: default;
  }
  .reset-btn.busy {
    opacity: 0.6;
  }

  .switch {
    position: relative;
    width: 44px;
    height: 26px;
    border-radius: 999px;
    background: #2a2e36;
    border: none;
    flex: none;
    cursor: pointer;
    padding: 0;
    transition: background-color 0.2s;
  }
  .switch.on {
    background: var(--accent);
  }
  .switch.unset {
    background: color-mix(in srgb, var(--amber) 20%, #2a2e36);
  }
  .switch.busy {
    opacity: 0.6;
  }
  .switch:disabled {
    cursor: default;
  }
  .knob {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #6b727c;
    transition: transform 0.2s, background-color 0.2s;
  }
  .switch.on .knob {
    transform: translateX(18px);
    background: var(--accent-ink);
  }
  .switch.unset .knob {
    transform: translateX(9px);
    background: var(--amber);
  }

  .segmented {
    display: flex;
    padding: 3px;
    border-radius: 11px;
    background: var(--canvas);
    gap: 3px;
  }
  .scaling-presets {
    flex-wrap: wrap;
  }
  .scaling-presets .seg {
    flex: 1 0 auto;
    min-width: 44px;
    min-height: 44px;
  }
  .seg {
    flex: 1;
    text-align: center;
    padding: 8px 4px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--muted);
    font-family: var(--sans);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }
  .seg.active {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .seg.busy {
    opacity: 0.6;
  }
  .seg:disabled {
    cursor: default;
  }

  .dns-input-row {
    display: flex;
    gap: 8px;
  }
  .dns-input {
    flex: 1;
    min-height: 42px;
    background: var(--canvas);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 0 12px;
    color: var(--text);
    font-size: 13px;
  }
  .dns-input:focus {
    outline: 2px solid var(--accent);
    border-color: transparent;
  }
  .small-inline {
    width: auto;
    min-height: 42px;
    padding: 0 16px;
    font-size: 13px;
    border-radius: 10px;
    flex: none;
  }
  .beta-tag {
    margin-left: 4px;
    padding: 2px 6px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--amber) 14%, transparent);
    color: var(--amber);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    vertical-align: middle;
  }
</style>
