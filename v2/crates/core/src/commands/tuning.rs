//! Tweaks & Display Scaling — settings the user can flip outside the Optimize
//! flow. Mirrors v1's Set-DisplayInputTuning (§7) and Set-DisplayScaling (§8).

use serde::Serialize;
use tauri::State;

use crate::engine::tuning::{
    alarm_config_for_sdk, build_performance_state, compose_constants_list,
    is_device_config_error_output, is_device_config_unsupported, jobscheduler_config_for_sdk,
    parse_activity_settings, parse_alarm_settings, parse_device_config_value,
    parse_jobscheduler_settings, parse_sdk_version, PerformanceStateInputs,
    PerformanceTuningAction, PerformanceTuningState, WakeupBackend, BG_CPU_LIMIT_ENTRIES,
    SLOW_SERVICE_RESTARTS_ENTRIES,
};
use crate::license::Feature;

use super::{is_valid_setting_key, quote_shell_arg, AppState};

/// Snapshot of all the settings the Tweaks UI reads/writes. Matches the keys
/// in `engine::snapshot::tracked_setting_keys` for legacy settings, plus live
/// performance & memory tuning state.
#[derive(Serialize)]
pub struct TweaksState {
    /// `1` / `0` / `null` for each HDMI-CEC sub-toggle.
    pub hdmi_control_enabled: Option<String>,
    pub hdmi_control_auto_wakeup_enabled: Option<String>,
    pub hdmi_control_auto_device_off_enabled: Option<String>,
    pub hdmi_system_audio_control_enabled: Option<String>,
    /// `0` = Never, `1` = Seamless only, `2` = Always.
    pub match_content_frame_rate: Option<String>,
    /// Milliseconds.
    pub long_press_timeout: Option<String>,
    pub window_animation_scale: Option<String>,
    pub transition_animation_scale: Option<String>,
    pub animator_duration_scale: Option<String>,
    /// `global.background_process_limit`. Android does not read this key: on a
    /// Shield TV (Android 11) setting it to 1 left the cached-process limit at
    /// 32 (#99). Read only so the UI can offer to remove a value an older app
    /// version left behind.
    pub background_process_limit: Option<String>,
    /// The limit Android is actually applying to cached background processes,
    /// `CUR_MAX_CACHED_PROCESSES` from `dumpsys activity settings`.
    /// `None` when the device did not report it.
    pub cached_process_limit: Option<u32>,
    /// Encoded-audio passthrough: `0` Auto, `1` Never, `2` Always, `3` Manual.
    /// Decides whether TrueHD / DTS-HD reach the receiver untouched or get
    /// decoded to PCM on the device first.
    pub encoded_surround_output: Option<String>,
    /// Comma-separated `AudioFormat.ENCODING_*` values — the allow-list that
    /// applies only when the mode is Manual.
    pub encoded_surround_output_enabled_formats: Option<String>,
    /// `secure.screensaver_components` — the ComponentName of the active
    /// Daydream (Android's screensaver), e.g. AOSP's Basic Daydream or a
    /// vendor ambient mode. `None` when no screensaver is configured.
    pub screensaver_components: Option<String>,
    /// `secure.screensaver_enabled` — whether Daydream runs at all. Clearing
    /// `screensaver_components` alone can still leave a framework/vendor
    /// default screensaver running while this stays on, so "None" has to
    /// turn this off too, not just blank the component.
    pub screensaver_enabled: Option<String>,
    /// Live performance & memory tuning controls (`device_config`,
    /// `activity_manager_constants`, `alarm_manager_constants`).
    pub performance: PerformanceTuningState,
}

/// AOSP's built-in "Basic Daydream" — a component every Android TV build
/// ships, unlike vendor screensavers (Ambient Mode, Glance) which vary by
/// device and aren't guessed here.
pub const BASIC_DAYDREAM_COMPONENT: &str =
    "com.android.dreams.basic/com.android.dreams.basic.BasicDream";

const REQUIRED_TWEAK_READS: usize = 17;

/// Every Tweaks setting, read together; optional `getprop`, `dumpsys`, and
/// `device_config` reads come last so older Android builds still return
/// required settings.
const TWEAK_READS: [&str; 25] = [
    "settings get global hdmi_control_enabled",
    "settings get global hdmi_control_auto_wakeup_enabled",
    "settings get global hdmi_control_auto_device_off_enabled",
    "settings get global hdmi_system_audio_control_enabled",
    "settings get secure match_content_frame_rate",
    "settings get secure long_press_timeout",
    "settings get global window_animation_scale",
    "settings get global transition_animation_scale",
    "settings get global animator_duration_scale",
    "settings get global background_process_limit",
    "settings get global encoded_surround_output",
    "settings get global encoded_surround_output_enabled_formats",
    "settings get secure screensaver_components",
    "settings get secure screensaver_enabled",
    "settings get global activity_manager_constants",
    "settings get global alarm_manager_constants",
    "settings get global job_scheduler_constants",
    "getprop ro.build.version.sdk",
    "dumpsys activity settings",
    "device_config get activity_manager max_cached_processes",
    "device_config get activity_manager use_compaction",
    "device_config get alarm_manager min_interval",
    "device_config get jobscheduler concurrency_max_bg_screen_on_normal",
    "device_config get jobscheduler concurrency_max_bg_screen_off_normal",
    "device_config get jobscheduler min_ready_non_active_jobs_count",
];

/// `get_tweaks` — batch-fetch all Tweaks-relevant settings (split into
/// shorter shell calls when one would be too long for older adb).
#[tauri::command]
pub async fn get_tweaks(state: State<'_, AppState>, serial: String) -> Result<TweaksState, String> {
    let adb = state.adb_snapshot().await;
    get_tweaks_for(adb.as_ref(), &serial).await
}

pub(crate) async fn get_tweaks_for(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<TweaksState, String> {
    let commands = TWEAK_READS;
    let out = crate::adb::shell_checked_batch(adb, serial, &commands)
        .await
        .map_err(|e| format!("settings get: {e}"))?;
    // `getprop`, `dumpsys activity settings`, and `device_config get` reads
    // are optional: older Android devices without `device_config` still get
    // their settings.
    let required: Vec<usize> = (0..REQUIRED_TWEAK_READS).collect();
    let sections =
        crate::adb::parse_checked_batch_sections(&out.stdout, commands.len(), &required)?;

    let android_sdk = (sections[17].status == 0)
        .then(|| parse_sdk_version(&sections[17].stdout))
        .flatten();

    let activity_settings = if sections[18].status == 0 {
        parse_activity_settings(&sections[18].stdout)
    } else {
        Default::default()
    };
    let cached_process_limit = activity_settings.cur_max_cached_processes;

    let dc_sections = &sections[19..25];
    let device_config_supported = dc_sections
        .iter()
        .all(|s| s.status == 0 && !is_device_config_error_output(&s.stdout));

    let dc_value = |idx: usize| -> Option<String> {
        if device_config_supported {
            parse_device_config_value(&sections[idx].stdout)
        } else {
            None
        }
    };
    let max_cached_processes_override = dc_value(19);
    let use_compaction_override = dc_value(20);
    let alarm_min_interval_override = dc_value(21);
    let job_concurrency_max_bg_on_normal = dc_value(22);
    let job_concurrency_max_bg_off_normal = dc_value(23);
    let job_min_ready_non_active = dc_value(24);

    let mut values = sections[..REQUIRED_TWEAK_READS]
        .iter()
        .map(|s| (s.stdout != "null").then(|| s.stdout.clone()));

    let hdmi_control_enabled = values.next().flatten();
    let hdmi_control_auto_wakeup_enabled = values.next().flatten();
    let hdmi_control_auto_device_off_enabled = values.next().flatten();
    let hdmi_system_audio_control_enabled = values.next().flatten();
    let match_content_frame_rate = values.next().flatten();
    let long_press_timeout = values.next().flatten();
    let window_animation_scale = values.next().flatten();
    let transition_animation_scale = values.next().flatten();
    let animator_duration_scale = values.next().flatten();
    let background_process_limit = values.next().flatten();
    let encoded_surround_output = values.next().flatten();
    let encoded_surround_output_enabled_formats = values.next().flatten();
    let screensaver_components = values.next().flatten();
    let screensaver_enabled = values.next().flatten();
    let activity_manager_constants = values.next().flatten().filter(|s| !s.trim().is_empty());
    let alarm_manager_constants = values.next().flatten().filter(|s| !s.trim().is_empty());
    let job_scheduler_constants = values.next().flatten().filter(|s| !s.trim().is_empty());

    let performance = build_performance_state(PerformanceStateInputs {
        android_sdk,
        device_config_supported,
        activity_settings: &activity_settings,
        activity_manager_constants: activity_manager_constants.as_deref(),
        alarm_manager_constants: alarm_manager_constants.as_deref(),
        job_scheduler_constants: job_scheduler_constants.as_deref(),
        max_cached_processes_override: max_cached_processes_override.as_deref(),
        use_compaction_override: use_compaction_override.as_deref(),
        alarm_min_interval_override: alarm_min_interval_override.as_deref(),
        job_concurrency_max_bg_on_normal: job_concurrency_max_bg_on_normal.as_deref(),
        job_concurrency_max_bg_off_normal: job_concurrency_max_bg_off_normal.as_deref(),
        job_min_ready_non_active: job_min_ready_non_active.as_deref(),
    });

    Ok(TweaksState {
        hdmi_control_enabled,
        hdmi_control_auto_wakeup_enabled,
        hdmi_control_auto_device_off_enabled,
        hdmi_system_audio_control_enabled,
        match_content_frame_rate,
        long_press_timeout,
        window_animation_scale,
        transition_animation_scale,
        animator_duration_scale,
        background_process_limit,
        cached_process_limit,
        encoded_surround_output,
        encoded_surround_output_enabled_formats,
        screensaver_components,
        screensaver_enabled,
        performance,
    })
}

#[cfg(test)]
fn parse_cached_limit(text: &str) -> Option<u32> {
    parse_activity_settings(text).cur_max_cached_processes
}

#[derive(Debug, Clone, Serialize)]
pub struct PerformanceTuningResult {
    pub ok: bool,
    pub unsupported: bool,
    pub message: String,
}

enum DeviceConfigExec {
    Ok,
    Unsupported,
    Failed(String),
}

async fn run_device_config(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    cmd: &str,
) -> Result<DeviceConfigExec, String> {
    match adb.shell(serial, cmd).await {
        Ok(out) => {
            if is_device_config_unsupported(out.exit_code, &out.stdout, &out.stderr) {
                Ok(DeviceConfigExec::Unsupported)
            } else if !super::verification::succeeded(&out)
                || is_device_config_error_output(&out.stdout)
            {
                Ok(DeviceConfigExec::Failed(super::verification::failure_text(
                    &out,
                )))
            } else {
                Ok(DeviceConfigExec::Ok)
            }
        }
        Err(crate::adb::AdbError::NonZeroExit { code, stderr }) => {
            if is_device_config_unsupported(code, "", &stderr) {
                Ok(DeviceConfigExec::Unsupported)
            } else {
                let text = stderr.trim();
                let msg = match code {
                    Some(c) if text.is_empty() => format!("exit status {c}"),
                    Some(c) => format!("exit status {c}: {text}"),
                    None if text.is_empty() => "no exit status".to_string(),
                    None => text.to_string(),
                };
                Ok(DeviceConfigExec::Failed(msg))
            }
        }
        Err(e) => Err(format!("{cmd}: {e}")),
    }
}

async fn read_existing_setting(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    namespace: &str,
    key: &str,
) -> Result<Option<String>, String> {
    let cmd = format!("settings get {namespace} {key}");
    let raw = super::verification::checked_read(adb, serial, &cmd)
        .await
        .map_err(|_| format!("Could not read current {namespace}.{key}; nothing changed."))?;
    let trimmed = raw.trim();
    if trimmed.lines().any(|line| {
        let l = line.trim();
        l.starts_with("Error")
            || l.starts_with("Failure")
            || l.starts_with("java.")
            || l.contains("Exception")
    }) {
        return Err(format!(
            "The TV reported an error reading {namespace}.{key}; nothing changed."
        ));
    }
    if trimmed.is_empty() || trimmed == "null" {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_string()))
    }
}

fn perf_err(message: impl Into<String>) -> PerformanceTuningResult {
    PerformanceTuningResult {
        ok: false,
        unsupported: false,
        message: message.into(),
    }
}

fn perf_ok(message: impl Into<String>) -> PerformanceTuningResult {
    PerformanceTuningResult {
        ok: true,
        unsupported: false,
        message: message.into(),
    }
}

async fn read_device_config_and_activity_settings(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    device_config_key: &str,
) -> Result<
    (
        Option<String>,
        crate::engine::tuning::ActivitySettingsSnapshot,
    ),
    String,
> {
    let get_cmd = format!("device_config get activity_manager {device_config_key}");
    let cmds = [get_cmd.as_str(), "dumpsys activity settings"];
    let out = crate::adb::shell_checked_batch(adb, serial, &cmds)
        .await
        .map_err(|e| format!("{e}"))?;
    let sections = crate::adb::parse_checked_batch(&out.stdout, 2, &[0, 1])?;
    if is_device_config_error_output(&sections[0]) {
        return Err(sections[0].trim().to_string());
    }
    Ok((
        parse_device_config_value(&sections[0]),
        parse_activity_settings(&sections[1]),
    ))
}

async fn apply_cached_process_cap(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    preset: crate::engine::tuning::CachedProcessCap,
    settle_wait: Option<std::time::Duration>,
) -> Result<PerformanceTuningResult, String> {
    let cmd = match preset.target_value() {
        Some((_, value)) => {
            format!("device_config put activity_manager max_cached_processes {value}")
        }
        None => "device_config delete activity_manager max_cached_processes".to_string(),
    };
    match run_device_config(adb, serial, &cmd).await? {
        DeviceConfigExec::Unsupported => {
            return Ok(PerformanceTuningResult {
                ok: false,
                unsupported: true,
                message:
                    "Not supported on this TV: Android 10 or newer with device_config is required."
                        .into(),
            });
        }
        DeviceConfigExec::Failed(msg) => {
            return Ok(perf_err(format!(
                "Could not update background process cap: {msg}"
            )));
        }
        DeviceConfigExec::Ok => {}
    }

    let (actual_override, mut snapshot) =
        match read_device_config_and_activity_settings(adb, serial, "max_cached_processes").await {
            Ok(res) => res,
            Err(e) => {
                return Ok(perf_err(format!(
                    "Sent, but live background process state could not be read back ({e})."
                )));
            }
        };

    match preset.target_value() {
        Some((target_num, target_str)) => {
            if actual_override.as_deref() != Some(target_str) {
                return Ok(perf_err(format!(
                    "Sent, but device_config reports max_cached_processes = {} instead of {target_str}.",
                    actual_override.as_deref().unwrap_or("unset")
                )));
            }
            if let Some(live) = snapshot.cur_max_cached_processes {
                if live != target_num {
                    if let Some(wait) = settle_wait {
                        tokio::time::sleep(wait).await;
                        if let Ok(text) = super::verification::checked_read(
                            adb,
                            serial,
                            "dumpsys activity settings",
                        )
                        .await
                        {
                            snapshot = parse_activity_settings(&text);
                        }
                    }
                }
            }
            match snapshot.cur_max_cached_processes {
                Some(live) if live != target_num => Ok(perf_err(format!(
                    "device_config was written, but Android still reports CUR_MAX_CACHED_PROCESSES={live} instead of {target_num}."
                ))),
                Some(live) => Ok(perf_ok(format!(
                    "Background process cap set to {live} apps (CUR_MAX_CACHED_PROCESSES={live})."
                ))),
                None => Ok(perf_ok(format!(
                    "Background process cap override confirmed ({target_str} apps); Android did not report CUR_MAX_CACHED_PROCESSES."
                ))),
            }
        }
        None => {
            if let Some(val) = actual_override {
                return Ok(perf_err(format!(
                    "Sent delete, but device_config still reports max_cached_processes = {val}."
                )));
            }
            Ok(perf_ok(match snapshot.cur_max_cached_processes {
                Some(live) => format!(
                    "Background process cap reset to system default (CUR_MAX_CACHED_PROCESSES={live})."
                ),
                None => "Background process cap reset to system default.".to_string(),
            }))
        }
    }
}

async fn apply_app_compaction(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    enabled: bool,
    settle_wait: Option<std::time::Duration>,
) -> Result<PerformanceTuningResult, String> {
    let cmd = if enabled {
        "device_config put activity_manager use_compaction true"
    } else {
        "device_config delete activity_manager use_compaction"
    };
    match run_device_config(adb, serial, cmd).await? {
        DeviceConfigExec::Unsupported => {
            return Ok(PerformanceTuningResult {
                ok: false,
                unsupported: true,
                message:
                    "Not supported on this TV: Android 10 or newer with device_config is required."
                        .into(),
            });
        }
        DeviceConfigExec::Failed(msg) => {
            return Ok(perf_err(format!("Could not update app compaction: {msg}")));
        }
        DeviceConfigExec::Ok => {}
    }

    let (actual_override, mut snapshot) =
        match read_device_config_and_activity_settings(adb, serial, "use_compaction").await {
            Ok(res) => res,
            Err(e) => {
                return Ok(perf_err(format!(
                    "Sent, but live app compaction state could not be read back ({e})."
                )));
            }
        };

    if enabled {
        if actual_override.as_deref() != Some("true") {
            return Ok(perf_err(format!(
                "Sent, but device_config reports use_compaction = {} instead of true.",
                actual_override.as_deref().unwrap_or("unset")
            )));
        }
        if snapshot.use_compaction == Some(false) {
            if let Some(wait) = settle_wait {
                tokio::time::sleep(wait).await;
                if let Ok(text) =
                    super::verification::checked_read(adb, serial, "dumpsys activity settings")
                        .await
                {
                    snapshot = parse_activity_settings(&text);
                }
            }
        }
        match snapshot.use_compaction {
            Some(false) => Ok(perf_err(
                "device_config was written, but CachedAppOptimizer still reports use_compaction=false.",
            )),
            Some(true) => Ok(perf_ok(
                "App compaction enabled (CachedAppOptimizer use_compaction=true).",
            )),
            None => Ok(perf_ok(
                "App compaction override confirmed (use_compaction=true); CachedAppOptimizer status was not reported in dumpsys.",
            )),
        }
    } else {
        if let Some(val) = actual_override {
            return Ok(perf_err(format!(
                "Sent delete, but device_config still reports use_compaction = {val}."
            )));
        }
        Ok(perf_ok(match snapshot.use_compaction {
            Some(live) => {
                format!("App compaction reset to system default (use_compaction={live}).")
            }
            None => "App compaction reset to system default.".to_string(),
        }))
    }
}

async fn apply_activity_manager_constant_group(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    label: &str,
    entries: &[(&str, &str)],
    enabled: bool,
    settle_wait: Option<std::time::Duration>,
) -> PerformanceTuningResult {
    let existing =
        match read_existing_setting(adb, serial, "global", "activity_manager_constants").await {
            Ok(v) => v,
            Err(msg) => return perf_err(msg),
        };
    let next = compose_constants_list(existing.as_deref(), entries, enabled);
    if let Err(e) = super::verification::put_setting_confirmed(
        adb,
        serial,
        "global",
        "activity_manager_constants",
        next.as_deref(),
    )
    .await
    {
        return perf_err(format!("{label} failed: {e}"));
    }

    if enabled {
        let find_mismatch = |snapshot: &crate::engine::tuning::ActivitySettingsSnapshot| {
            entries.iter().find_map(|&(key, expected)| {
                snapshot
                    .activity_constants
                    .get(key)
                    .filter(|actual| actual.as_str() != expected)
                    .map(|actual| (key, expected, actual.clone()))
            })
        };
        if let Ok(text) =
            super::verification::checked_read(adb, serial, "dumpsys activity settings").await
        {
            let mut snapshot = parse_activity_settings(&text);
            if find_mismatch(&snapshot).is_some() {
                if let Some(wait) = settle_wait {
                    tokio::time::sleep(wait).await;
                    if let Ok(retry_text) =
                        super::verification::checked_read(adb, serial, "dumpsys activity settings")
                            .await
                    {
                        snapshot = parse_activity_settings(&retry_text);
                    }
                }
            }
            if let Some((key, expected, actual)) = find_mismatch(&snapshot) {
                return perf_err(format!(
                    "{label} setting was saved, but dumpsys activity settings still reports {key}={actual} instead of {expected}."
                ));
            }
        }
        perf_ok(format!("{label} enabled."))
    } else {
        perf_ok(format!("{label} reset to system default."))
    }
}

enum DeviceConfigApplyOutcome {
    Ok,
    Unsupported,
    Failed(String),
}

async fn apply_device_config_entries(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    namespace: &str,
    entries: &[(&str, &str)],
    enabled: bool,
) -> Result<DeviceConfigApplyOutcome, String> {
    for &(key, val) in entries {
        let cmd = if enabled {
            format!("device_config put {namespace} {key} {val}")
        } else {
            format!("device_config delete {namespace} {key}")
        };
        match run_device_config(adb, serial, &cmd).await? {
            DeviceConfigExec::Ok => {}
            DeviceConfigExec::Unsupported => return Ok(DeviceConfigApplyOutcome::Unsupported),
            DeviceConfigExec::Failed(msg) => {
                return Ok(DeviceConfigApplyOutcome::Failed(format!(
                    "{key} failed: {msg}"
                )));
            }
        }
    }

    let verify_cmds: Vec<String> = entries
        .iter()
        .map(|(key, _)| format!("device_config get {namespace} {key}"))
        .collect();
    let cmd_refs: Vec<&str> = verify_cmds.iter().map(String::as_str).collect();
    let required: Vec<usize> = (0..cmd_refs.len()).collect();
    let sections = match crate::adb::shell_checked_batch(adb, serial, &cmd_refs).await {
        Ok(out) => match crate::adb::parse_checked_batch(&out.stdout, cmd_refs.len(), &required) {
            Ok(s) => s,
            Err(e) => {
                return Ok(DeviceConfigApplyOutcome::Failed(format!(
                    "{namespace} readback failed ({e})"
                )));
            }
        },
        Err(e) => {
            return Ok(DeviceConfigApplyOutcome::Failed(format!(
                "{namespace} readback failed ({e})"
            )));
        }
    };

    for (section, &(key, expected)) in sections.iter().zip(entries.iter()) {
        if is_device_config_error_output(section) {
            return Ok(DeviceConfigApplyOutcome::Failed(format!(
                "{key} readback errored: {}",
                section.trim()
            )));
        }
        let actual = parse_device_config_value(section);
        if enabled {
            if actual.as_deref() != Some(expected) {
                return Ok(DeviceConfigApplyOutcome::Failed(format!(
                    "{key} reports {} instead of {expected}",
                    actual.as_deref().unwrap_or("unset")
                )));
            }
        } else if let Some(val) = actual {
            return Ok(DeviceConfigApplyOutcome::Failed(format!(
                "{key} still reports {val}"
            )));
        }
    }
    Ok(DeviceConfigApplyOutcome::Ok)
}

async fn verify_dumpsys_with_retry<F>(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    cmd: &str,
    entries: &[(&str, &str)],
    settle_wait: Option<std::time::Duration>,
    check: F,
) -> Result<(), String>
where
    F: Fn(&str, &[(&str, &str)]) -> Result<(), String>,
{
    let first_err = match super::verification::checked_read(adb, serial, cmd).await {
        Ok(text) => match check(&text, entries) {
            Ok(()) => return Ok(()),
            Err(err) => err,
        },
        Err(_) => format!("{cmd} could not be read back"),
    };

    if let Some(wait) = settle_wait {
        tokio::time::sleep(wait).await;
        return match super::verification::checked_read(adb, serial, cmd).await {
            Ok(text) => check(&text, entries),
            Err(_) => Err(format!("{cmd} could not be read back")),
        };
    }

    Err(first_err)
}

fn check_alarm_dumpsys(text: &str, entries: &[(&str, &str)]) -> Result<(), String> {
    let parsed = parse_alarm_settings(text);
    for &(key, expected_str) in entries {
        let Ok(expected_ms) = expected_str.parse::<u64>() else {
            return Err(format!("invalid expected duration for {key}"));
        };
        match parsed.get(key) {
            Some(&actual_ms) if actual_ms == expected_ms => {}
            Some(&actual_ms) => {
                return Err(format!(
                    "dumpsys alarm still reports {key}={actual_ms}ms instead of {expected_ms}ms"
                ));
            }
            None => {
                return Err(format!("dumpsys alarm did not report {key}"));
            }
        }
    }
    Ok(())
}

fn check_jobscheduler_dumpsys(text: &str, entries: &[(&str, &str)]) -> Result<(), String> {
    let parsed = parse_jobscheduler_settings(text);
    for &(key, expected) in entries {
        match parsed.get(key).map(String::as_str) {
            Some(actual) if actual == expected => {}
            Some(actual) => {
                return Err(format!(
                    "dumpsys jobscheduler still reports {key}={actual} instead of {expected}"
                ));
            }
            None => {
                return Err(format!("dumpsys jobscheduler did not report {key}"));
            }
        }
    }
    Ok(())
}

async fn apply_fewer_wakeups(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    enabled: bool,
    settle_wait: Option<std::time::Duration>,
) -> Result<PerformanceTuningResult, String> {
    let sdk = super::verification::checked_read(adb, serial, "getprop ro.build.version.sdk")
        .await
        .ok()
        .and_then(|raw| parse_sdk_version(&raw));
    let Some(sdk) = sdk else {
        return Ok(PerformanceTuningResult {
            ok: false,
            unsupported: true,
            message:
                "Could not determine this TV's Android version (ro.build.version.sdk); nothing changed."
                    .into(),
        });
    };

    let (alarm_backend, alarm_entries) = alarm_config_for_sdk(Some(sdk), true);
    let (js_backend, js_entries) = jobscheduler_config_for_sdk(Some(sdk), true);
    if alarm_backend == WakeupBackend::Unsupported && js_backend == WakeupBackend::Unsupported {
        return Ok(PerformanceTuningResult {
            ok: false,
            unsupported: true,
            message: format!("Background wake-up limits are not supported on Android SDK {sdk}."),
        });
    }

    match alarm_backend {
        WakeupBackend::GlobalConstants => {
            let existing =
                match read_existing_setting(adb, serial, "global", "alarm_manager_constants").await
                {
                    Ok(v) => v,
                    Err(msg) => return Ok(perf_err(msg)),
                };
            let next = compose_constants_list(existing.as_deref(), alarm_entries, enabled);
            if let Err(e) = super::verification::put_setting_confirmed(
                adb,
                serial,
                "global",
                "alarm_manager_constants",
                next.as_deref(),
            )
            .await
            {
                return Ok(perf_err(format!("Fewer background wake-ups failed: {e}")));
            }
            if enabled {
                match verify_dumpsys_with_retry(
                    adb,
                    serial,
                    "dumpsys alarm",
                    alarm_entries,
                    settle_wait,
                    check_alarm_dumpsys,
                )
                .await
                {
                    Ok(()) => {}
                    Err(e) => {
                        return Ok(perf_err(format!(
                            "Alarm Manager setting was saved, but {e}."
                        )));
                    }
                }
            }
        }
        WakeupBackend::DeviceConfig => {
            match apply_device_config_entries(adb, serial, "alarm_manager", alarm_entries, enabled)
                .await?
            {
                DeviceConfigApplyOutcome::Ok => {}
                DeviceConfigApplyOutcome::Unsupported => {
                    return Ok(PerformanceTuningResult {
                        ok: false,
                        unsupported: true,
                        message:
                            "Not supported on this TV: Android 12+ device_config alarm_manager is unavailable."
                                .into(),
                    });
                }
                DeviceConfigApplyOutcome::Failed(msg) => {
                    return Ok(perf_err(format!("Alarm Manager device_config {msg}.")));
                }
            }
            if enabled {
                match verify_dumpsys_with_retry(
                    adb,
                    serial,
                    "dumpsys alarm",
                    alarm_entries,
                    settle_wait,
                    check_alarm_dumpsys,
                )
                .await
                {
                    Ok(()) => {}
                    Err(e) => {
                        return Ok(perf_err(format!(
                            "Alarm Manager device_config was written, but {e}."
                        )));
                    }
                }
            }
        }
        WakeupBackend::Unsupported => {}
    }

    let action_word = if enabled { "updated" } else { "reset" };
    match js_backend {
        WakeupBackend::Unsupported => {
            return Ok(PerformanceTuningResult {
                ok: true,
                unsupported: true,
                message: format!(
                    "Alarm Manager wake-up limits {action_word}. JobScheduler limits are not supported on Android SDK {sdk}."
                ),
            });
        }
        WakeupBackend::GlobalConstants => {
            let existing =
                match read_existing_setting(adb, serial, "global", "job_scheduler_constants").await
                {
                    Ok(v) => v,
                    Err(msg) => {
                        return Ok(perf_err(format!(
                            "Alarm Manager limits {action_word}, but {msg}"
                        )));
                    }
                };
            let next = compose_constants_list(existing.as_deref(), js_entries, enabled);
            if let Err(e) = super::verification::put_setting_confirmed(
                adb,
                serial,
                "global",
                "job_scheduler_constants",
                next.as_deref(),
            )
            .await
            {
                return Ok(perf_err(format!(
                    "Alarm Manager limits {action_word}, but JobScheduler failed: {e}"
                )));
            }
            if enabled {
                match verify_dumpsys_with_retry(
                    adb,
                    serial,
                    "dumpsys jobscheduler",
                    js_entries,
                    settle_wait,
                    check_jobscheduler_dumpsys,
                )
                .await
                {
                    Ok(()) => {}
                    Err(e) => {
                        return Ok(perf_err(format!(
                            "Alarm Manager limits {action_word} and global.job_scheduler_constants was saved, but {e}."
                        )));
                    }
                }
            }
        }
        WakeupBackend::DeviceConfig => {
            match apply_device_config_entries(adb, serial, "jobscheduler", js_entries, enabled)
                .await?
            {
                DeviceConfigApplyOutcome::Ok => {}
                DeviceConfigApplyOutcome::Unsupported => {
                    return Ok(PerformanceTuningResult {
                        ok: true,
                        unsupported: true,
                        message: format!(
                            "Alarm Manager wake-up limits {action_word}. JobScheduler device_config is unavailable on this TV."
                        ),
                    });
                }
                DeviceConfigApplyOutcome::Failed(msg) => {
                    return Ok(perf_err(format!(
                        "Alarm Manager limits {action_word}, but JobScheduler {msg}."
                    )));
                }
            }
            if enabled {
                match verify_dumpsys_with_retry(
                    adb,
                    serial,
                    "dumpsys jobscheduler",
                    js_entries,
                    settle_wait,
                    check_jobscheduler_dumpsys,
                )
                .await
                {
                    Ok(()) => {}
                    Err(e) => {
                        return Ok(perf_err(format!(
                            "Alarm Manager limits {action_word} and JobScheduler device_config was written, but {e}."
                        )));
                    }
                }
            }
        }
    }

    Ok(perf_ok(if enabled {
        "Fewer background wake-ups enabled (Alarm Manager + JobScheduler verified)."
    } else {
        "Background wake-up limits reset to system defaults."
    }))
}

/// Apply or reset one performance & memory tuning control, verifying live readback.
#[tauri::command]
pub async fn set_performance_tuning(
    state: State<'_, AppState>,
    serial: String,
    action: PerformanceTuningAction,
) -> Result<PerformanceTuningResult, String> {
    set_performance_tuning_for(state.inner(), &serial, action).await
}

pub(crate) async fn set_performance_tuning_for(
    state: &AppState,
    serial: &str,
    action: PerformanceTuningAction,
) -> Result<PerformanceTuningResult, String> {
    state.require_pro(Feature::TweaksWrite)?;
    let adb = state.adb_snapshot().await;
    set_performance_tuning_impl(
        adb.as_ref(),
        serial,
        action,
        Some(std::time::Duration::from_millis(150)),
    )
    .await
}

pub(crate) async fn set_performance_tuning_impl(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    action: PerformanceTuningAction,
    settle_wait: Option<std::time::Duration>,
) -> Result<PerformanceTuningResult, String> {
    match action {
        PerformanceTuningAction::BackgroundProcessCap { preset } => {
            apply_cached_process_cap(adb, serial, preset, settle_wait).await
        }
        PerformanceTuningAction::AppCompaction { enabled } => {
            apply_app_compaction(adb, serial, enabled, settle_wait).await
        }
        PerformanceTuningAction::SlowServiceRestarts { enabled } => {
            Ok(apply_activity_manager_constant_group(
                adb,
                serial,
                "Slow service restarts",
                SLOW_SERVICE_RESTARTS_ENTRIES,
                enabled,
                settle_wait,
            )
            .await)
        }
        PerformanceTuningAction::BgCpuLimit { enabled } => {
            Ok(apply_activity_manager_constant_group(
                adb,
                serial,
                "Background CPU limit",
                BG_CPU_LIMIT_ENTRIES,
                enabled,
                settle_wait,
            )
            .await)
        }
        PerformanceTuningAction::FewerWakeups { enabled } => {
            apply_fewer_wakeups(adb, serial, enabled, settle_wait).await
        }
    }
}

#[derive(Serialize)]
pub struct WriteResult {
    pub ok: bool,
    pub message: String,
}

/// Build the `settings` shell command for a write/delete, with the safety
/// checks that keep a malformed UI request from writing somewhere unexpected
/// or breaking out of the shell. Pure so it can be unit-tested.
fn build_setting_command(namespace: &str, key: &str, value: &str) -> Result<String, String> {
    // Whitelist namespaces.
    if !matches!(namespace, "global" | "secure" | "system") {
        return Err(format!(
            "namespace must be global/secure/system, got {namespace}"
        ));
    }
    if !is_valid_setting_key(key) {
        return Err(format!("key contains invalid characters: {key:?}"));
    }
    if value.is_empty() {
        return Ok(format!("settings delete {namespace} {key}"));
    }
    Ok(format!(
        "settings put {namespace} {key} {}",
        quote_shell_arg(value)
    ))
}

/// `write_setting` — `settings put <namespace> <key> <value>`. Pass an empty
/// `value` to delete (resets to default).
#[tauri::command]
pub async fn write_setting(
    state: State<'_, AppState>,
    serial: String,
    namespace: String,
    key: String,
    value: String,
) -> Result<WriteResult, String> {
    state.require_pro(Feature::TweaksWrite)?;
    write_setting_for(state.inner(), &serial, &namespace, &key, &value).await
}

async fn write_setting_for(
    state: &AppState,
    serial: &str,
    namespace: &str,
    key: &str,
    value: &str,
) -> Result<WriteResult, String> {
    let cmd = match build_setting_command(namespace, key, value) {
        Ok(c) => c,
        Err(message) => return Ok(WriteResult { ok: false, message }),
    };
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(serial, &cmd)
        .await
        .map_err(|e| format!("{cmd}: {e}"))?;
    if !super::verification::succeeded(&out) {
        return Ok(WriteResult {
            ok: false,
            message: super::verification::failure_text(&out),
        });
    }
    match super::verification::verify_setting(
        adb.as_ref(),
        serial,
        namespace,
        key,
        (!value.is_empty()).then_some(value),
    )
    .await
    {
        Ok(()) => Ok(WriteResult {
            ok: true,
            message: "Setting confirmed.".into(),
        }),
        Err(e) => Ok(WriteResult {
            ok: false,
            message: e.message().to_string(),
        }),
    }
}

#[derive(Serialize)]
pub struct DisplayScaleResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Serialize)]
pub struct CurrentDisplayScaling {
    /// Trimmed `wm size` output — e.g. "Physical size: 3840x2160" or
    /// "Physical size: 3840x2160\nOverride size: 1920x1080".
    pub size: String,
    /// Trimmed `wm density` output — e.g. "Physical density: 540".
    pub density: String,
}

/// `get_display_scaling` — fetch current `wm size` + `wm density` in one
/// batched shell call so the UI can show what the user is about to change.
/// Mirrors v1's read at the top of `Set-DisplayScaling` (§8). A failed read
/// is an error, not blank values.
#[tauri::command]
pub async fn get_display_scaling(
    state: State<'_, AppState>,
    serial: String,
) -> Result<CurrentDisplayScaling, String> {
    let adb = state.adb_snapshot().await;
    read_display_scaling(adb.as_ref(), &serial).await
}

async fn read_display_scaling(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<CurrentDisplayScaling, String> {
    let cmd = ["wm size", "wm density"];
    let out = crate::adb::shell_checked_batch(adb, serial, &cmd)
        .await
        .map_err(|e| format!("wm: {e}"))?;
    let sections =
        crate::adb::parse_checked_batch(&out.stdout, 2, &[0, 1]).map_err(|e| format!("wm: {e}"))?;
    let size = sections[0].trim().to_string();
    let density = sections[1].trim().to_string();
    if size.is_empty() || density.is_empty() {
        return Err("wm: the TV reported no display size or density".into());
    }
    Ok(CurrentDisplayScaling { size, density })
}

/// The value Android is using from `wm size` / `wm density` output: the
/// override when there is one, else the physical value.
fn effective_display_value(output: &str) -> Option<&str> {
    let value = |prefix: &str| {
        output.lines().find_map(|line| {
            let (label, value) = line.split_once(':')?;
            label
                .trim()
                .starts_with(prefix)
                .then_some(value.trim())
                .filter(|v| !v.is_empty())
        })
    };
    value("Override").or_else(|| value("Physical"))
}

fn has_display_override(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.trim_start().starts_with("Override"))
}

/// Whether the TV now reports `preset`. Android drops an override equal to
/// the physical value, so a matching physical value with no override counts.
fn display_scaling_applied(preset: DisplayScalePreset, now: &CurrentDisplayScaling) -> bool {
    let (size, density) = match preset {
        DisplayScalePreset::Uhd4k => ("3839x2160", "640"),
        DisplayScalePreset::Fhd1080p => ("1920x1080", "320"),
        DisplayScalePreset::Hd720p => ("1280x720", "213"),
        DisplayScalePreset::Reset => {
            return !has_display_override(&now.size) && !has_display_override(&now.density)
        }
    };
    effective_display_value(&now.size) == Some(size)
        && effective_display_value(&now.density) == Some(density)
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub enum DisplayScalePreset {
    // Explicit renames: `rename_all = "snake_case"` would produce `uhd4k` /
    // `fhd1080p` (no underscore before the digit), which doesn't match the
    // frontend's `uhd_4k` / `fhd_1080p`. Keep in lockstep with
    // DisplayScalePreset in src/lib/types.ts.
    /// 3839x2160 @ density 640. Shield TV won't accept 3840 width, and density
    /// 540 breaks some app menus (Disney+, HBO) — see issue #24.
    #[serde(rename = "uhd_4k")]
    Uhd4k,
    /// 1920x1080 @ density 320.
    #[serde(rename = "fhd_1080p")]
    Fhd1080p,
    /// 1280x720 @ density 213. A quarter of 1080p's pixels again — the
    /// cheapest the UI can render while staying a supported TV resolution.
    /// Density 213 keeps UI elements the same physical size as the other two
    /// presets (720/1080 x 320, rounded to Android's tvdpi bucket).
    #[serde(rename = "hd_720p")]
    Hd720p,
    /// Reset both to device defaults.
    #[serde(rename = "reset")]
    Reset,
}

#[tauri::command]
pub async fn set_display_scaling(
    state: State<'_, AppState>,
    serial: String,
    preset: DisplayScalePreset,
) -> Result<DisplayScaleResult, String> {
    state.require_pro(Feature::TweaksWrite)?;
    let adb = state.adb_snapshot().await;
    let cmds: Vec<&str> = match preset {
        DisplayScalePreset::Uhd4k => vec!["wm size 3839x2160", "wm density 640"],
        DisplayScalePreset::Fhd1080p => vec!["wm size 1920x1080", "wm density 320"],
        DisplayScalePreset::Hd720p => vec!["wm size 1280x720", "wm density 213"],
        DisplayScalePreset::Reset => vec!["wm size reset", "wm density reset"],
    };
    let cmd = cmds.join("; ");
    let out = adb
        .shell(&serial, &cmd)
        .await
        .map_err(|e| format!("wm: {e}"))?;
    Ok(display_scaling_outcome(adb.as_ref(), &serial, preset, &out).await)
}

/// Judge a `wm` write by its exit status and failure output, then by what
/// the TV reports afterwards.
async fn display_scaling_outcome(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    preset: DisplayScalePreset,
    out: &crate::adb::AdbOutput,
) -> DisplayScaleResult {
    if !super::verification::succeeded(out) {
        return DisplayScaleResult {
            ok: false,
            message: super::verification::failure_text(out),
        };
    }
    match read_display_scaling(adb, serial).await {
        Ok(now) if display_scaling_applied(preset, &now) => DisplayScaleResult {
            ok: true,
            message: format!("{}\n{}", now.size, now.density),
        },
        Ok(now) => DisplayScaleResult {
            ok: false,
            message: format!(
                "The TV did not take the new scaling. It reports:\n{}\n{}",
                now.size, now.density
            ),
        },
        Err(e) => DisplayScaleResult {
            ok: false,
            message: format!("Sent, but the TV's display scaling could not be read back ({e})."),
        },
    }
}

#[derive(Serialize)]
pub struct PrivateDnsState {
    /// `off` / `opportunistic` / `hostname`, or None if unset.
    pub mode: Option<String>,
    /// The DoT hostname when mode is `hostname`.
    pub hostname: Option<String>,
}

#[derive(Serialize)]
pub struct PrivateDnsResult {
    pub ok: bool,
    pub message: String,
    /// True when a custom hostname failed to resolve and we reverted to
    /// automatic to keep the device online.
    pub reverted: bool,
}

/// A DNS hostname safe to interpolate into a `settings put` shell command.
/// Mirrors v1's regex (Set-PrivateDns): dot-separated labels of
/// `[A-Za-z0-9-]`, no label starting/ending with `-`, at least two labels.
/// Pure so it can be unit-tested; the value is still shell-quoted on use.
fn is_valid_dns_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    })
}

/// `get_private_dns` — read the device's current Private DNS mode + hostname.
#[tauri::command]
pub async fn get_private_dns(
    state: State<'_, AppState>,
    serial: String,
) -> Result<PrivateDnsState, String> {
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(
            &serial,
            "settings get global private_dns_mode; settings get global private_dns_specifier",
        )
        .await
        .map_err(|e| format!("settings get: {e}"))?;
    let mut lines = out.stdout.lines().map(|s| {
        let v = s.trim();
        if v.is_empty() || v == "null" {
            None
        } else {
            Some(v.to_string())
        }
    });
    Ok(PrivateDnsState {
        mode: lines.next().flatten(),
        hostname: lines.next().flatten(),
    })
}

/// `set_private_dns` — switch Private DNS (DNS-over-TLS) mode. For a custom
/// hostname, validate it, apply it, then probe DNS resolution and revert to
/// automatic if the host is dead — a bad DoT host otherwise strands the device
/// with no working DNS (Android won't fall back). Mirrors v1's Set-PrivateDns.
#[tauri::command]
pub async fn set_private_dns(
    state: State<'_, AppState>,
    serial: String,
    mode: String,
    hostname: Option<String>,
) -> Result<PrivateDnsResult, String> {
    state.require_pro(Feature::TweaksWrite)?;
    let adb = state.adb_snapshot().await;
    set_private_dns_impl(
        adb.as_ref(),
        &serial,
        &mode,
        hostname.as_deref(),
        std::time::Duration::from_secs(2),
    )
    .await
}

const PRIVATE_DNS_MODE: &str = "private_dns_mode";
const PRIVATE_DNS_SPECIFIER: &str = "private_dns_specifier";

/// The Private DNS mode and hostname, from a checked read. `None` means
/// unset, never "couldn't read".
async fn read_private_dns(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<PrivateDnsState, String> {
    let cmd = [
        "settings get global private_dns_mode",
        "settings get global private_dns_specifier",
    ];
    let out = crate::adb::shell_checked_batch(adb, serial, &cmd)
        .await
        .map_err(|e| format!("settings get: {e}"))?;
    let sections = crate::adb::parse_checked_batch(&out.stdout, 2, &[0, 1])?;
    let value = |s: &str| {
        let v = s.trim();
        (!v.is_empty() && v != "null").then(|| v.to_string())
    };
    Ok(PrivateDnsState {
        mode: value(&sections[0]),
        hostname: value(&sections[1]),
    })
}

fn private_dns_label(state: &PrivateDnsState) -> String {
    match state.mode.as_deref() {
        Some("off") => "Off".to_string(),
        Some("hostname") => state
            .hostname
            .clone()
            .unwrap_or_else(|| "a custom hostname".to_string()),
        _ => "Automatic".to_string(),
    }
}

/// Put back the hostname and mode read before a change. True only when the
/// TV confirms both.
async fn restore_private_dns(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    previous: &PrivateDnsState,
) -> bool {
    let host = super::verification::put_setting_confirmed(
        adb,
        serial,
        "global",
        PRIVATE_DNS_SPECIFIER,
        previous.hostname.as_deref(),
    )
    .await;
    let mode = super::verification::put_setting_confirmed(
        adb,
        serial,
        "global",
        PRIVATE_DNS_MODE,
        previous.mode.as_deref(),
    )
    .await;
    host.is_ok() && mode.is_ok()
}

async fn set_private_dns_impl(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    mode: &str,
    hostname: Option<&str>,
    probe_wait: std::time::Duration,
) -> Result<PrivateDnsResult, String> {
    let simple = |ok: bool, message: String| PrivateDnsResult {
        ok,
        message,
        reverted: false,
    };
    match mode {
        "off" | "opportunistic" => {
            let label = if mode == "off" {
                "off"
            } else {
                "set to automatic"
            };
            Ok(
                match super::verification::put_setting_confirmed(
                    adb,
                    serial,
                    "global",
                    PRIVATE_DNS_MODE,
                    Some(mode),
                )
                .await
                {
                    Ok(()) => simple(true, format!("Private DNS {label}.")),
                    Err(e) => simple(false, format!("Private DNS was not changed: {e}")),
                },
            )
        }
        "hostname" => {
            let host = hostname.unwrap_or_default().trim();
            if !is_valid_dns_hostname(host) {
                return Ok(simple(
                    false,
                    format!("{host:?} is not a valid hostname. Use one like dns.adguard.com."),
                ));
            }
            // What to go back to if the new host can't resolve. Unreadable
            // means Automatic, the setting that keeps the TV online.
            let previous = read_private_dns(adb, serial)
                .await
                .unwrap_or(PrivateDnsState {
                    mode: Some("opportunistic".to_string()),
                    hostname: None,
                });
            let write = async {
                super::verification::put_setting_confirmed(
                    adb,
                    serial,
                    "global",
                    PRIVATE_DNS_SPECIFIER,
                    Some(host),
                )
                .await?;
                super::verification::put_setting_confirmed(
                    adb,
                    serial,
                    "global",
                    PRIVATE_DNS_MODE,
                    Some("hostname"),
                )
                .await
            }
            .await;
            if let Err(e) = write {
                let restored = restore_private_dns(adb, serial, &previous).await;
                return Ok(PrivateDnsResult {
                    ok: false,
                    message: if restored {
                        format!("Private DNS was not changed: {e}")
                    } else {
                        format!(
                            "Setting Private DNS failed ({e}), and setting Private DNS back to {} could not be \
                             confirmed. Check Private DNS on the TV.",
                            private_dns_label(&previous)
                        )
                    },
                    reverted: restored,
                });
            }

            // Probe: a custom DoT host that can't be reached leaves the device
            // with no DNS. Retry a few times (DoT validation lags a few seconds)
            // before deciding it's dead.
            let mut resolved = false;
            for _ in 0..3 {
                tokio::time::sleep(probe_wait).await;
                if let Ok(out) = adb
                    .shell(serial, "ping -c1 -W3 connectivitycheck.gstatic.com")
                    .await
                {
                    if out.combined().contains("bytes from") {
                        resolved = true;
                        break;
                    }
                }
            }
            if resolved {
                return Ok(simple(
                    true,
                    format!("Private DNS set to {host}. A test lookup worked."),
                ));
            }
            let restored = restore_private_dns(adb, serial, &previous).await;
            let label = private_dns_label(&previous);
            Ok(PrivateDnsResult {
                ok: false,
                message: if restored {
                    format!(
                        "A test lookup through {host} failed, so Private DNS was set back to \
                         {label} to keep the TV online. Check the hostname."
                    )
                } else {
                    format!(
                        "A test lookup through {host} failed, and setting Private DNS back to \
                         {label} could not be confirmed. The TV may have no working DNS: set \
                         Private DNS to Automatic or Off on the TV."
                    )
                },
                reverted: restored,
            })
        }
        other => Ok(simple(false, format!("unknown Private DNS mode: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_setting_command, get_tweaks_for, is_valid_dns_hostname, parse_cached_limit,
        BASIC_DAYDREAM_COMPONENT,
    };
    use crate::adb::{batch::BATCH_STATUS, BATCH_SEPARATOR};
    use crate::commands::test_support::MockAdb;
    use std::time::Duration;

    fn dns_list(lines: &str) -> String {
        settings_output(&[lines])
    }

    #[tokio::test]
    async fn off_and_automatic_are_reported_only_when_the_tv_confirms_them() {
        let confirmed =
            MockAdb::default().on_shell("settings list global", &dns_list("private_dns_mode=off"));
        let res = super::set_private_dns_impl(&confirmed, "TV", "off", None, Duration::ZERO)
            .await
            .unwrap();
        assert!(res.ok, "{}", res.message);
        for mock in [
            MockAdb::default().on_shell(
                "settings list global",
                &dns_list("private_dns_mode=hostname"),
            ),
            MockAdb::default().on_shell_exit("settings put", "", 1),
            MockAdb::default().on_shell("settings put", "Error: permission denied"),
            MockAdb::default().on_shell_err("settings list global", "offline"),
        ] {
            let res =
                super::set_private_dns_impl(&mock, "TV", "opportunistic", None, Duration::ZERO)
                    .await
                    .unwrap();
            assert!(!res.ok, "{}", res.message);
        }
    }

    #[tokio::test]
    async fn a_dead_host_restores_the_previous_mode_not_automatic() {
        let mock = MockAdb::default()
            .on_shell(
                "settings get global private_dns_mode",
                &settings_output(&["off", "null"]),
            )
            .on_shell_seq(
                "settings list global",
                &[
                    &dns_list("private_dns_mode=off\nprivate_dns_specifier=dns.example.com"),
                    &dns_list("private_dns_mode=hostname\nprivate_dns_specifier=dns.example.com"),
                    &dns_list("private_dns_mode=hostname"),
                    &dns_list("private_dns_mode=off"),
                ],
            )
            .on_shell("ping", "unknown host");
        let log = mock.shell_log();
        let res = super::set_private_dns_impl(
            &mock,
            "TV",
            "hostname",
            Some("dns.example.com"),
            Duration::ZERO,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.reverted, "{}", res.message);
        assert!(res.message.contains("set back to Off"), "{}", res.message);
        let calls = log.lock().unwrap();
        assert!(calls.contains(&"settings delete global private_dns_specifier".to_string()));
        assert!(calls.contains(&"settings put global private_dns_mode 'off'".to_string()));
        assert!(
            !calls.iter().any(|c| c.contains("opportunistic")),
            "{calls:?}"
        );
    }

    #[tokio::test]
    async fn a_revert_that_fails_is_not_reported_as_reverted() {
        let mock = MockAdb::default()
            .on_shell(
                "settings get global private_dns_mode",
                &settings_output(&["opportunistic", "null"]),
            )
            .on_shell_seq(
                "settings list global",
                &[
                    &dns_list("private_dns_specifier=dns.example.com"),
                    &dns_list("private_dns_mode=hostname\nprivate_dns_specifier=dns.example.com"),
                    // The revert does not take.
                    &dns_list("private_dns_mode=hostname\nprivate_dns_specifier=dns.example.com"),
                ],
            )
            .on_shell("ping", "");
        let res = super::set_private_dns_impl(
            &mock,
            "TV",
            "hostname",
            Some("dns.example.com"),
            Duration::ZERO,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(!res.reverted, "{}", res.message);
        assert!(
            res.message.contains("could not be confirmed"),
            "{}",
            res.message
        );
    }

    #[tokio::test]
    async fn a_working_host_is_kept() {
        let mock = MockAdb::default()
            .on_shell(
                "settings get global private_dns_mode",
                &settings_output(&["opportunistic", "null"]),
            )
            .on_shell_seq(
                "settings list global",
                &[
                    &dns_list(
                        "private_dns_mode=opportunistic\nprivate_dns_specifier=dns.example.com",
                    ),
                    &dns_list("private_dns_mode=hostname\nprivate_dns_specifier=dns.example.com"),
                ],
            )
            .on_shell("ping", "64 bytes from 1.2.3.4");
        let res = super::set_private_dns_impl(
            &mock,
            "TV",
            "hostname",
            Some("dns.example.com"),
            Duration::ZERO,
        )
        .await
        .unwrap();
        assert!(res.ok && !res.reverted, "{}", res.message);
    }

    fn wm(size: &str, density: &str) -> String {
        settings_output(&[size, density])
    }

    #[tokio::test]
    async fn display_scaling_is_judged_by_exit_status_and_what_the_tv_reports() {
        use super::{display_scaling_outcome, DisplayScalePreset as P};
        let ok_out = crate::adb::AdbOutput {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: Some(0),
        };
        let applied = MockAdb::default().on_shell(
            "wm size",
            &wm(
                "Physical size: 3840x2160\nOverride size: 1920x1080",
                "Physical density: 320",
            ),
        );
        assert!(
            display_scaling_outcome(&applied, "TV", P::Fhd1080p, &ok_out)
                .await
                .ok
        );
        // The same report is not a reset, nor a 720p switch.
        assert!(
            !display_scaling_outcome(&applied, "TV", P::Reset, &ok_out)
                .await
                .ok
        );
        assert!(
            !display_scaling_outcome(&applied, "TV", P::Hd720p, &ok_out)
                .await
                .ok
        );
        let reset = MockAdb::default().on_shell(
            "wm size",
            &wm("Physical size: 1920x1080", "Physical density: 320"),
        );
        assert!(
            display_scaling_outcome(&reset, "TV", P::Reset, &ok_out)
                .await
                .ok
        );
        assert!(
            display_scaling_outcome(&reset, "TV", P::Fhd1080p, &ok_out)
                .await
                .ok
        );

        let unreadable = MockAdb::default().on_shell_err("wm size", "offline");
        assert!(
            !display_scaling_outcome(&unreadable, "TV", P::Reset, &ok_out)
                .await
                .ok
        );
        let failed = crate::adb::AdbOutput {
            stdout: "Error: bad size".into(),
            ..ok_out.clone()
        };
        assert!(
            !display_scaling_outcome(&reset, "TV", P::Reset, &failed)
                .await
                .ok
        );
        let nonzero = crate::adb::AdbOutput {
            exit_code: Some(255),
            ..ok_out
        };
        assert!(
            !display_scaling_outcome(&reset, "TV", P::Reset, &nonzero)
                .await
                .ok
        );
    }

    #[tokio::test]
    async fn a_failed_display_read_is_an_error_not_blank_values() {
        for mock in [
            MockAdb::default().on_shell_err("wm size", "offline"),
            MockAdb::default().on_shell("wm size", ""),
            MockAdb::default().on_shell("wm size", &wm("", "")),
        ] {
            assert!(super::read_display_scaling(&mock, "TV").await.is_err());
        }
    }

    fn ok_reads<'a>(values: &[&'a str]) -> Vec<(&'a str, i32)> {
        values.iter().map(|value| (*value, 0)).collect()
    }

    fn settings_output(values: &[&str]) -> String {
        values
            .iter()
            .map(|value| format!("{value}\n{BATCH_STATUS}0\n"))
            .collect::<Vec<_>>()
            .join(&format!("{BATCH_SEPARATOR}\n"))
    }

    #[tokio::test]
    async fn tweaks_preserve_empty_values_without_shifting_audio_settings() {
        use crate::engine::tuning::{TuningToggleState, WakeupBackend};
        let output = ok_reads(&[
            "",
            "1",
            "0",
            "1",
            "null",
            "400",
            "0.5",
            "1",
            "1",
            "null",
            "3",
            "5,6,99",
            "com.android.dreams.basic/com.android.dreams.basic.BasicDream",
            "1",
            "service_restart_duration=30000,service_min_restart_time_between=60000",
            "null",
            "null",
            "30",
            "  CUR_MAX_CACHED_PROCESSES=8\n  use_compaction=true\n",
            "8",
            "true",
            "null",
            "null",
            "null",
            "null",
        ]);
        let adb = MockAdb::default().on_checked_reads(&super::TWEAK_READS, &output);
        let log = adb.shell_log();
        let tweaks = get_tweaks_for(&adb, "serial").await.unwrap();
        // Twenty-five reads are too long for one call on older adb.
        assert!(log.lock().unwrap().len() > 1);
        assert_eq!(tweaks.background_process_limit, None);
        assert_eq!(tweaks.cached_process_limit, Some(8));
        assert_eq!(tweaks.hdmi_control_enabled.as_deref(), Some(""));
        assert_eq!(
            tweaks.hdmi_control_auto_wakeup_enabled.as_deref(),
            Some("1")
        );
        assert_eq!(tweaks.match_content_frame_rate, None);
        assert_eq!(tweaks.encoded_surround_output.as_deref(), Some("3"));
        assert_eq!(
            tweaks.encoded_surround_output_enabled_formats.as_deref(),
            Some("5,6,99")
        );
        assert_eq!(
            tweaks.screensaver_components.as_deref(),
            Some("com.android.dreams.basic/com.android.dreams.basic.BasicDream")
        );
        assert_eq!(tweaks.screensaver_enabled.as_deref(), Some("1"));
        assert!(tweaks.performance.device_config_supported);
        assert_eq!(
            tweaks.performance.alarm_backend,
            WakeupBackend::GlobalConstants
        );
        assert_eq!(
            tweaks.performance.jobscheduler_backend,
            WakeupBackend::GlobalConstants
        );
        assert_eq!(
            tweaks.performance.max_cached_processes_override.as_deref(),
            Some("8")
        );
        assert_eq!(tweaks.performance.use_compaction_live, Some(true));
        assert_eq!(
            tweaks.performance.use_compaction_override.as_deref(),
            Some("true")
        );
        assert_eq!(
            tweaks.performance.slow_service_restarts,
            TuningToggleState::On
        );
        assert_eq!(tweaks.performance.bg_cpu_limit, TuningToggleState::Off);
        assert_eq!(tweaks.performance.fewer_wakeups, TuningToggleState::Off);
    }

    #[tokio::test]
    async fn tweaks_reject_failed_or_truncated_readback() {
        let mut failed = ok_reads(&["null"; 25]);
        failed[0].1 = 1;
        let adb = MockAdb::default().on_checked_reads(&super::TWEAK_READS, &failed);
        assert!(get_tweaks_for(&adb, "serial").await.is_err());
        let truncated = settings_output(&["null"; 24]);
        for output in [truncated, "null\n".into()] {
            let adb = MockAdb::default().on_shell("settings get", &output);
            assert!(get_tweaks_for(&adb, "serial").await.is_err());
        }
        let adb = MockAdb::default().on_shell_err("settings get", "device offline");
        assert!(get_tweaks_for(&adb, "serial").await.is_err());
    }

    #[tokio::test]
    async fn an_unreadable_cached_limit_or_missing_device_config_is_not_fatal() {
        let mut reads = ok_reads(&["null"; 17]);
        reads.extend(std::iter::repeat_n(("", 1), 8));
        let adb = MockAdb::default().on_checked_reads(&super::TWEAK_READS, &reads);
        let tweaks = get_tweaks_for(&adb, "serial").await.unwrap();
        assert_eq!(tweaks.cached_process_limit, None);
        assert!(!tweaks.performance.device_config_supported);
        assert_eq!(tweaks.performance.alarm_wakeups, None);
        assert_eq!(tweaks.performance.jobscheduler_wakeups, None);
    }

    #[tokio::test]
    async fn set_performance_tuning_requires_pro_before_running_adb() {
        use crate::engine::tuning::{CachedProcessCap, PerformanceTuningAction};
        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = crate::commands::AppState::new(
            std::sync::Arc::new(mock),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let err = super::set_performance_tuning_for(
            &state,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Moderate,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err, "LOCKED:tweaks_write");
        assert!(log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn cached_process_cap_writes_verifies_retries_and_handles_unsupported() {
        use crate::engine::tuning::{CachedProcessCap, PerformanceTuningAction};

        // 1. Supported and confirmed on first readback.
        let ok_readback = settings_output(&["8", "  CUR_MAX_CACHED_PROCESSES=8\n"]);
        let mock = MockAdb::default().on_shell(
            "device_config get activity_manager max_cached_processes",
            &ok_readback,
        );
        let res = super::set_performance_tuning_impl(
            &mock,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Moderate,
            },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok, "{}", res.message);
        assert!(!res.unsupported);

        // 2. Settles after one retry.
        let stale_then_ok = MockAdb::default()
            .on_shell(
                "device_config get activity_manager max_cached_processes",
                &settings_output(&["4", "  CUR_MAX_CACHED_PROCESSES=32\n"]),
            )
            .on_shell(
                "dumpsys activity settings",
                &settings_output(&["  CUR_MAX_CACHED_PROCESSES=4\n"]),
            );
        let res = super::set_performance_tuning_impl(
            &stale_then_ok,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Strict,
            },
            Some(Duration::ZERO),
        )
        .await
        .unwrap();
        assert!(res.ok, "{}", res.message);

        // 3. Still differs after retry -> ok: false.
        let mismatch = MockAdb::default()
            .on_shell(
                "device_config get activity_manager max_cached_processes",
                &settings_output(&["4", "  CUR_MAX_CACHED_PROCESSES=32\n"]),
            )
            .on_shell(
                "dumpsys activity settings",
                &settings_output(&["  CUR_MAX_CACHED_PROCESSES=32\n"]),
            );
        let res = super::set_performance_tuning_impl(
            &mismatch,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Strict,
            },
            Some(Duration::ZERO),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.message.contains("32"), "{}", res.message);

        // 4. Reset deletes and confirms null.
        let reset_ok = MockAdb::default().on_shell(
            "device_config get activity_manager max_cached_processes",
            &settings_output(&["null", "  CUR_MAX_CACHED_PROCESSES=32\n"]),
        );
        let res = super::set_performance_tuning_impl(
            &reset_ok,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Reset,
            },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok, "{}", res.message);

        // 5. Unsupported (exit 127).
        let unsupported = MockAdb::default().on_shell_exit(
            "device_config put",
            "/system/bin/sh: device_config: not found",
            127,
        );
        let res = super::set_performance_tuning_impl(
            &unsupported,
            "TV",
            PerformanceTuningAction::BackgroundProcessCap {
                preset: CachedProcessCap::Moderate,
            },
            None,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.unsupported);
    }

    #[tokio::test]
    async fn app_compaction_verifies_readback_and_handles_unsupported() {
        use crate::engine::tuning::PerformanceTuningAction;
        let ok = MockAdb::default().on_shell(
            "device_config get activity_manager use_compaction",
            &settings_output(&["true", "  use_compaction=true\n"]),
        );
        let res = super::set_performance_tuning_impl(
            &ok,
            "TV",
            PerformanceTuningAction::AppCompaction { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok, "{}", res.message);

        let mismatch = MockAdb::default().on_shell(
            "device_config get activity_manager use_compaction",
            &settings_output(&["true", "  use_compaction=false\n"]),
        );
        let res = super::set_performance_tuning_impl(
            &mismatch,
            "TV",
            PerformanceTuningAction::AppCompaction { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(!res.ok);

        let unsupported = MockAdb::default().on_shell_exit(
            "device_config delete",
            "Can't find service: device_config",
            255,
        );
        let res = super::set_performance_tuning_impl(
            &unsupported,
            "TV",
            PerformanceTuningAction::AppCompaction { enabled: false },
            None,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.unsupported);
    }

    #[tokio::test]
    async fn activity_manager_constants_preserve_unrelated_and_abort_on_failed_preread() {
        use crate::engine::tuning::PerformanceTuningAction;

        // Failed pre-read aborts without writing.
        let bad_read = MockAdb::default()
            .on_shell_err("settings get global activity_manager_constants", "offline");
        let log = bad_read.shell_log();
        let res = super::set_performance_tuning_impl(
            &bad_read,
            "TV",
            PerformanceTuningAction::SlowServiceRestarts { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("settings put") || c.starts_with("settings delete")),
            "{:?}",
            log.lock().unwrap()
        );

        // Existing custom + bg CPU keys are preserved when disabling slow restarts.
        let combined = "custom_flag=1,service_restart_duration=30000,service_min_restart_time_between=60000,power_check_interval=60000,power_check_max_cpu_1=10,power_check_max_cpu_2=10,power_check_max_cpu_3=5,power_check_max_cpu_4=2";
        let expected_after = "custom_flag=1,power_check_interval=60000,power_check_max_cpu_1=10,power_check_max_cpu_2=10,power_check_max_cpu_3=5,power_check_max_cpu_4=2";
        let mock = MockAdb::default()
            .on_shell(
                "settings get global activity_manager_constants",
                &settings_output(&[combined]),
            )
            .on_shell(
                "settings list global",
                &dns_list(&format!("activity_manager_constants={expected_after}")),
            );
        let log = mock.shell_log();
        let res = super::set_performance_tuning_impl(
            &mock,
            "TV",
            PerformanceTuningAction::SlowServiceRestarts { enabled: false },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok, "{}", res.message);
        assert!(log.lock().unwrap().contains(&format!(
            "settings put global activity_manager_constants '{expected_after}'"
        )));

        // If dumpsys activity settings still reports stale constant after retry, fail.
        let stale_dumpsys = MockAdb::default()
            .on_shell(
                "settings get global activity_manager_constants",
                &settings_output(&["null"]),
            )
            .on_shell(
                "settings list global",
                &dns_list(
                    "activity_manager_constants=service_restart_duration=30000,service_min_restart_time_between=60000",
                ),
            )
            .on_shell(
                "dumpsys activity settings",
                &settings_output(&["  service_restart_duration=1000\n"]),
            );
        let res = super::set_performance_tuning_impl(
            &stale_dumpsys,
            "TV",
            PerformanceTuningAction::SlowServiceRestarts { enabled: true },
            Some(Duration::ZERO),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.message.contains("service_restart_duration=1000"));
    }

    #[tokio::test]
    async fn fewer_wakeups_selects_backend_by_sdk_and_verifies_dumpsys() {
        use crate::engine::tuning::PerformanceTuningAction;

        let alarm_expected = "min_interval=900000,allow_while_idle_long_time=1800000";
        let js_api30_after = "heavy_use_factor=0.9,max_job_max_bg_on_normal=2,max_job_max_bg_off_normal=2,min_ready_non_active_jobs_count=10";

        // 1. API 30 (Android 11 / SHIELD): writes global.alarm_manager_constants + global.job_scheduler_constants
        // while preserving unrelated user keys, never calls device_config, and verifies dumpsys.
        let api30 = MockAdb::default()
            .on_shell("getprop ro.build.version.sdk", &settings_output(&["30"]))
            .on_shell(
                "settings get global alarm_manager_constants",
                &settings_output(&["null"]),
            )
            .on_shell(
                "settings get global job_scheduler_constants",
                &settings_output(&["heavy_use_factor=0.9"]),
            )
            .on_shell(
                "settings list global",
                &dns_list(&format!(
                    "alarm_manager_constants={alarm_expected}\njob_scheduler_constants={js_api30_after}"
                )),
            )
            .on_shell(
                "dumpsys alarm",
                &settings_output(&[
                    "  Settings:\n    min_interval=+15m0s0ms\n    allow_while_idle_long_time=+30m0s0ms\n",
                ]),
            )
            .on_shell(
                "dumpsys jobscheduler",
                &settings_output(&[
                    "  Settings:\n    min_ready_non_active_jobs_count=10\n    max_job_max_bg_on_normal=2\n    max_job_max_bg_off_normal=2\n",
                ]),
            );
        let log30 = api30.shell_log();
        let res = super::set_performance_tuning_impl(
            &api30,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok && !res.unsupported, "{}", res.message);
        let cmds30 = log30.lock().unwrap().clone();
        assert!(
            cmds30.iter().any(|c| c.contains(&format!(
                "settings put global job_scheduler_constants '{js_api30_after}'"
            ))),
            "{cmds30:?}"
        );
        assert!(
            !cmds30.iter().any(|c| c.contains("device_config")),
            "API 30 must not write device_config: {cmds30:?}"
        );

        // 2. API 30 stale dumpsys jobscheduler -> retry still shows 6 instead of 2 -> ok: false.
        let stale_js_30 = MockAdb::default()
            .on_shell("getprop ro.build.version.sdk", &settings_output(&["30"]))
            .on_shell(
                "settings get global alarm_manager_constants",
                &settings_output(&["null"]),
            )
            .on_shell(
                "settings get global job_scheduler_constants",
                &settings_output(&["null"]),
            )
            .on_shell(
                "settings list global",
                &dns_list(&format!(
                    "alarm_manager_constants={alarm_expected}\njob_scheduler_constants=max_job_max_bg_on_normal=2,max_job_max_bg_off_normal=2,min_ready_non_active_jobs_count=10"
                )),
            )
            .on_shell(
                "dumpsys alarm",
                &settings_output(&[
                    "  Settings:\n    min_interval=+15m0s0ms\n    allow_while_idle_long_time=+30m0s0ms\n",
                ]),
            )
            .on_shell(
                "dumpsys jobscheduler",
                &settings_output(&[
                    "  Settings:\n    min_ready_non_active_jobs_count=10\n    max_job_max_bg_on_normal=6\n    max_job_max_bg_off_normal=2\n",
                ]),
            );
        let res = super::set_performance_tuning_impl(
            &stale_js_30,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            Some(Duration::ZERO),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            res.message.contains("max_job_max_bg_on_normal=6"),
            "{}",
            res.message
        );

        // 3. API 31 (Android 12): uses device_config alarm_manager + jobscheduler and never touches Settings.Global.
        let api31 = MockAdb::default()
            .on_shell("getprop ro.build.version.sdk", &settings_output(&["31"]))
            .on_shell(
                "device_config get alarm_manager",
                &settings_output(&["900000"]),
            )
            .on_shell(
                "device_config get jobscheduler",
                &settings_output(&["2", "2", "10"]),
            )
            .on_shell(
                "dumpsys alarm",
                &settings_output(&["  Settings:\n    min_interval=+15m0s0ms\n"]),
            )
            .on_shell(
                "dumpsys jobscheduler",
                &settings_output(&[
                    "  Settings:\n    min_ready_non_active_jobs_count=10 \n    concurrency_max_bg_screen_on_normal=2 \n    concurrency_max_bg_screen_off_normal=2 \n",
                ]),
            );
        let log31 = api31.shell_log();
        let res = super::set_performance_tuning_impl(
            &api31,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok && !res.unsupported, "{}", res.message);
        let cmds31 = log31.lock().unwrap().clone();
        assert!(
            cmds31
                .iter()
                .any(|c| c == "device_config put alarm_manager min_interval 900000"),
            "{cmds31:?}"
        );
        assert!(
            cmds31.iter().any(
                |c| c == "device_config put jobscheduler concurrency_max_bg_screen_on_normal 2"
            ),
            "{cmds31:?}"
        );
        assert!(
            !cmds31.iter().any(|c| c.contains("settings put")),
            "API 31 must not write Settings.Global wakeup constants: {cmds31:?}"
        );

        // 4. API 34 (Android 14+): device_config alarm_manager + jobscheduler min_ready_non_active_jobs_count.
        let api34 = MockAdb::default()
            .on_shell("getprop ro.build.version.sdk", &settings_output(&["34"]))
            .on_shell(
                "device_config get alarm_manager",
                &settings_output(&["900000"]),
            )
            .on_shell("device_config get jobscheduler", &settings_output(&["10"]))
            .on_shell(
                "dumpsys alarm",
                &settings_output(&["  Settings:\n    min_interval=+15m0s0ms\n"]),
            )
            .on_shell(
                "dumpsys jobscheduler",
                &settings_output(&["  Settings:\n    min_ready_non_active_jobs_count=10 \n"]),
            );
        let res = super::set_performance_tuning_impl(
            &api34,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok && !res.unsupported, "{}", res.message);

        // 5. API 28 (Android 9): Alarm Manager succeeds & verified, JobScheduler unsupported without touching device_config or job_scheduler_constants.
        let api28 = MockAdb::default()
            .on_shell("getprop ro.build.version.sdk", &settings_output(&["28"]))
            .on_shell(
                "settings get global alarm_manager_constants",
                &settings_output(&["null"]),
            )
            .on_shell(
                "settings list global",
                &dns_list(&format!("alarm_manager_constants={alarm_expected}")),
            )
            .on_shell(
                "dumpsys alarm",
                &settings_output(&[
                    "  Settings:\n    min_interval=+15m0s0ms\n    allow_while_idle_long_time=+30m0s0ms\n",
                ]),
            );
        let log28 = api28.shell_log();
        let res = super::set_performance_tuning_impl(
            &api28,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(res.ok && res.unsupported, "{}", res.message);
        let cmds28 = log28.lock().unwrap().clone();
        assert!(
            !cmds28
                .iter()
                .any(|c| c.contains("job_scheduler_constants") || c.contains("device_config")),
            "{cmds28:?}"
        );

        // 6. Unreadable SDK -> ok: false, unsupported: true, zero writes.
        let no_sdk = MockAdb::default();
        let log_none = no_sdk.shell_log();
        let res = super::set_performance_tuning_impl(
            &no_sdk,
            "TV",
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap();
        assert!(!res.ok && res.unsupported, "{}", res.message);
        assert!(
            !log_none
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("settings put") || c.starts_with("device_config put")),
            "{:?}",
            log_none.lock().unwrap()
        );
    }

    #[test]
    fn cached_limit_parses_only_the_current_value() {
        assert_eq!(
            parse_cached_limit("  CUR_MAX_CACHED_PROCESSES=32\n"),
            Some(32)
        );
        assert_eq!(parse_cached_limit("  max_cached_processes=32\n"), None);
        assert_eq!(parse_cached_limit("CUR_MAX_CACHED_PROCESSES=abc"), None);
        assert_eq!(parse_cached_limit(""), None);
    }

    #[test]
    fn basic_daydream_is_the_aosp_component_name() {
        assert_eq!(
            BASIC_DAYDREAM_COMPONENT,
            "com.android.dreams.basic/com.android.dreams.basic.BasicDream"
        );
    }

    #[test]
    fn accepts_real_dot_hostnames() {
        assert!(is_valid_dns_hostname("dns.adguard.com"));
        assert!(is_valid_dns_hostname("one.one.one.one"));
        assert!(is_valid_dns_hostname("abcd.dns.nextdns.io"));
        assert!(is_valid_dns_hostname("a-b.example-host.net"));
    }

    #[test]
    fn rejects_bad_or_unsafe_hostnames() {
        assert!(!is_valid_dns_hostname("")); // empty
        assert!(!is_valid_dns_hostname("localhost")); // no dot
        assert!(!is_valid_dns_hostname("-bad.com")); // label starts with -
        assert!(!is_valid_dns_hostname("bad-.com")); // label ends with -
        assert!(!is_valid_dns_hostname("a..b")); // empty label
        assert!(!is_valid_dns_hostname("dns.adguard.com; reboot")); // shell metachar
        assert!(!is_valid_dns_hostname("a$(whoami).com")); // injection attempt
        assert!(!is_valid_dns_hostname("space host.com")); // space
    }

    #[test]
    fn builds_put_with_quoted_value() {
        assert_eq!(
            build_setting_command("global", "window_animation_scale", "0.5").unwrap(),
            "settings put global window_animation_scale '0.5'"
        );
        assert_eq!(
            build_setting_command("secure", "match_content_frame_rate", "2").unwrap(),
            "settings put secure match_content_frame_rate '2'"
        );
    }

    #[test]
    fn empty_value_deletes() {
        assert_eq!(
            build_setting_command("system", "foo", "").unwrap(),
            "settings delete system foo"
        );
    }

    #[test]
    fn rejects_bad_namespace_and_bad_key() {
        assert!(build_setting_command("evil", "k", "1").is_err());
        assert!(build_setting_command("global", "x; reboot", "1").is_err());
        assert!(build_setting_command("global", "x`whoami`", "1").is_err());
        assert!(build_setting_command("global", "$(reboot)", "1").is_err());
        assert!(build_setting_command("global", "", "1").is_err());
    }

    #[test]
    fn value_quoting_handles_spaces_and_single_quotes() {
        // Spaces in values (e.g. device names) must be quoted, not rejected.
        let cmd = build_setting_command("global", "device_name", "My Shield TV").unwrap();
        assert!(
            cmd.contains("'My Shield TV'"),
            "spaces in value must be single-quoted: {cmd}"
        );

        // Single quotes inside values use the standard `'\''` idiom.
        let cmd = build_setting_command("secure", "device_name", "it's").unwrap();
        assert!(
            cmd.contains(r"'it'\''s'"),
            "embedded single-quote must use the backslash idiom: {cmd}"
        );
    }

    #[test]
    fn value_metacharacters_are_quoted_not_rejected() {
        // Values containing shell metacharacters are quoted rather than
        // rejected — the device shell cannot interpret them inside single quotes.
        assert!(build_setting_command("global", "k", "1; rm -rf /").is_ok());
        assert!(build_setting_command("global", "k", "a|b").is_ok());
        assert!(build_setting_command("global", "k", "a&b").is_ok());
        assert!(build_setting_command("global", "k", "$(whoami)").is_ok());
        assert!(build_setting_command("global", "k", "`id`").is_ok());
    }
    #[tokio::test]
    async fn write_setting_rejects_mobile_nonzero_and_hidden_stderr_error() {
        for output in [
            crate::adb::AdbOutput {
                stdout: "".into(),
                stderr: "".into(),
                exit_code: Some(1),
            },
            crate::adb::AdbOutput {
                stdout: "ok".into(),
                stderr: "SecurityException: denied".into(),
                exit_code: Some(0),
            },
            crate::adb::AdbOutput {
                stdout: "Failure".into(),
                stderr: "".into(),
                exit_code: Some(0),
            },
        ] {
            let mock = MockAdb::default().on_shell_output("settings put", output);
            let log = mock.shell_log();
            let state = crate::commands::test_support::state_with(mock);
            let result =
                super::write_setting_for(&state, "TV", "secure", "screensaver_enabled", "1")
                    .await
                    .unwrap();
            assert!(!result.ok);
            assert_eq!(
                log.lock().unwrap().len(),
                1,
                "failure must not be treated as verified"
            );
        }
    }

    #[tokio::test]
    async fn write_setting_requires_matching_readback() {
        for (value, expected) in [("1", true), ("0", false)] {
            let mock = MockAdb::default().on_shell(
                "settings list secure",
                &format!("screensaver_enabled={value}\n{BATCH_STATUS}0\n"),
            );
            let state = crate::commands::test_support::state_with(mock);
            assert_eq!(
                super::write_setting_for(&state, "TV", "secure", "screensaver_enabled", "1")
                    .await
                    .unwrap()
                    .ok,
                expected
            );
        }
    }
}
