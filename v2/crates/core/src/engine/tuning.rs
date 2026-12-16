//! Pure performance & memory tuning logic: constants parsing/composition,
//! `dumpsys activity settings` / `device_config` readback parsing, and state
//! evaluation. No I/O or ADB calls live here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Managed `global.activity_manager_constants` entries for slow service restarts.
pub const SLOW_SERVICE_RESTARTS_ENTRIES: &[(&str, &str)] = &[
    ("service_restart_duration", "30000"),
    ("service_min_restart_time_between", "60000"),
];

/// Managed `global.activity_manager_constants` entries for background CPU limits.
pub const BG_CPU_LIMIT_ENTRIES: &[(&str, &str)] = &[
    ("power_check_interval", "60000"),
    ("power_check_max_cpu_1", "10"),
    ("power_check_max_cpu_2", "10"),
    ("power_check_max_cpu_3", "5"),
    ("power_check_max_cpu_4", "2"),
];

/// Managed `global.alarm_manager_constants` entries for fewer background wake-ups (API 26–30).
pub const ALARM_MANAGER_WAKEUPS_ENTRIES: &[(&str, &str)] = &[
    ("min_interval", "900000"),
    ("allow_while_idle_long_time", "1800000"),
];

/// Managed `device_config` (`alarm_manager` namespace) entries for fewer background wake-ups (API 31+).
pub const ALARM_MANAGER_API31_PLUS_ENTRIES: &[(&str, &str)] = &[("min_interval", "900000")];

/// Managed `global.job_scheduler_constants` entries for Android 10 (API 29).
pub const JOBSCHEDULER_API29_ENTRIES: &[(&str, &str)] = &[
    ("max_job_max_bg_on_normal", "2"),
    ("max_job_max_bg_off_normal", "2"),
];

/// Managed `global.job_scheduler_constants` entries for Android 11 (API 30).
pub const JOBSCHEDULER_API30_ENTRIES: &[(&str, &str)] = &[
    ("max_job_max_bg_on_normal", "2"),
    ("max_job_max_bg_off_normal", "2"),
    ("min_ready_non_active_jobs_count", "10"),
];

/// Managed `device_config` (`jobscheduler` namespace) entries for Android 12–13 (API 31–33).
pub const JOBSCHEDULER_API31_33_ENTRIES: &[(&str, &str)] = &[
    ("concurrency_max_bg_screen_on_normal", "2"),
    ("concurrency_max_bg_screen_off_normal", "2"),
    ("min_ready_non_active_jobs_count", "10"),
];

/// Managed `device_config` (`jobscheduler` namespace) entries for Android 14+ (API 34+).
pub const JOBSCHEDULER_API34_PLUS_ENTRIES: &[(&str, &str)] =
    &[("min_ready_non_active_jobs_count", "10")];

const RECOGNIZED_ALARM_KEYS: &[&str] = &["min_interval", "allow_while_idle_long_time"];

const RECOGNIZED_JOBSCHEDULER_KEYS: &[&str] = &[
    "max_job_max_bg_on_normal",
    "max_job_max_bg_off_normal",
    "min_ready_non_active_jobs_count",
    "concurrency_max_bg_screen_on_normal",
    "concurrency_max_bg_screen_off_normal",
];

const RECOGNIZED_ACTIVITY_CONSTANTS: &[&str] = &[
    "service_restart_duration",
    "service_min_restart_time_between",
    "power_check_interval",
    "power_check_max_cpu_1",
    "power_check_max_cpu_2",
    "power_check_max_cpu_3",
    "power_check_max_cpu_4",
];

/// Presets for `device_config put activity_manager max_cached_processes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CachedProcessCap {
    Moderate,
    Strict,
    Reset,
}

impl CachedProcessCap {
    /// Numeric limit and `device_config` string value, or `None` for Reset.
    pub fn target_value(self) -> Option<(u32, &'static str)> {
        match self {
            CachedProcessCap::Moderate => Some((8, "8")),
            CachedProcessCap::Strict => Some((4, "4")),
            CachedProcessCap::Reset => None,
        }
    }
}

/// Backend used for AlarmManager or JobScheduler wake-up limits on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeupBackend {
    GlobalConstants,
    DeviceConfig,
    Unsupported,
}

/// Evaluation of a multi-key or threshold-based tuning setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuningToggleState {
    On,
    Off,
    Custom,
}

/// Typed action accepted by `set_performance_tuning`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PerformanceTuningAction {
    BackgroundProcessCap { preset: CachedProcessCap },
    AppCompaction { enabled: bool },
    SlowServiceRestarts { enabled: bool },
    BgCpuLimit { enabled: bool },
    FewerWakeups { enabled: bool },
}

/// Performance & memory tuning snapshot derived from live device state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PerformanceTuningState {
    pub device_config_supported: bool,
    pub max_cached_processes_override: Option<String>,
    pub use_compaction_live: Option<bool>,
    pub use_compaction_override: Option<String>,
    pub slow_service_restarts: TuningToggleState,
    pub bg_cpu_limit: TuningToggleState,
    pub activity_manager_constants: Option<String>,
    pub fewer_wakeups: TuningToggleState,
    pub alarm_wakeups: Option<TuningToggleState>,
    pub alarm_backend: WakeupBackend,
    pub jobscheduler_wakeups: Option<TuningToggleState>,
    pub jobscheduler_backend: WakeupBackend,
    pub alarm_manager_constants: Option<String>,
    pub job_scheduler_constants: Option<String>,
}

/// Parsed fields from `dumpsys activity settings`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivitySettingsSnapshot {
    pub cur_max_cached_processes: Option<u32>,
    pub max_cached_processes: Option<u32>,
    pub use_compaction: Option<bool>,
    pub activity_constants: BTreeMap<String, String>,
}

/// Borrowed inputs for building [`PerformanceTuningState`].
pub struct PerformanceStateInputs<'a> {
    pub android_sdk: Option<u32>,
    pub device_config_supported: bool,
    pub activity_settings: &'a ActivitySettingsSnapshot,
    pub activity_manager_constants: Option<&'a str>,
    pub alarm_manager_constants: Option<&'a str>,
    pub job_scheduler_constants: Option<&'a str>,
    pub max_cached_processes_override: Option<&'a str>,
    pub use_compaction_override: Option<&'a str>,
    pub alarm_min_interval_override: Option<&'a str>,
    pub job_concurrency_max_bg_on_normal: Option<&'a str>,
    pub job_concurrency_max_bg_off_normal: Option<&'a str>,
    pub job_min_ready_non_active: Option<&'a str>,
}

/// Parse `ro.build.version.sdk` output into a positive integer SDK level.
pub fn parse_sdk_version(raw: &str) -> Option<u32> {
    raw.trim().parse::<u32>().ok().filter(|&v| v > 0)
}

/// Select the AlarmManager configuration backend and managed entries for `sdk`.
pub fn alarm_config_for_sdk(
    sdk: Option<u32>,
    device_config_supported: bool,
) -> (WakeupBackend, &'static [(&'static str, &'static str)]) {
    match sdk {
        Some(26..=30) => (
            WakeupBackend::GlobalConstants,
            ALARM_MANAGER_WAKEUPS_ENTRIES,
        ),
        Some(s) if s >= 31 && device_config_supported => (
            WakeupBackend::DeviceConfig,
            ALARM_MANAGER_API31_PLUS_ENTRIES,
        ),
        _ => (WakeupBackend::Unsupported, &[]),
    }
}

/// Select the JobScheduler configuration backend and managed entries for `sdk`.
pub fn jobscheduler_config_for_sdk(
    sdk: Option<u32>,
    device_config_supported: bool,
) -> (WakeupBackend, &'static [(&'static str, &'static str)]) {
    match sdk {
        Some(29) => (WakeupBackend::GlobalConstants, JOBSCHEDULER_API29_ENTRIES),
        Some(30) => (WakeupBackend::GlobalConstants, JOBSCHEDULER_API30_ENTRIES),
        Some(31..=33) if device_config_supported => {
            (WakeupBackend::DeviceConfig, JOBSCHEDULER_API31_33_ENTRIES)
        }
        Some(s) if s >= 34 && device_config_supported => {
            (WakeupBackend::DeviceConfig, JOBSCHEDULER_API34_PLUS_ENTRIES)
        }
        _ => (WakeupBackend::Unsupported, &[]),
    }
}

/// Parse an Android duration string (e.g. `+15m0s0ms`, `+1d2h3m4s5ms`, or bare milliseconds
/// `900000`) into milliseconds. Rejects negative, empty, or malformed values.
pub fn parse_android_duration_ms(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let body = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if body.is_empty() {
        return None;
    }
    if body.bytes().all(|b| b.is_ascii_digit()) {
        return body.parse::<u64>().ok();
    }

    const UNITS: &[(&str, u64)] = &[
        ("ms", 1),
        ("s", 1_000),
        ("m", 60_000),
        ("h", 3_600_000),
        ("d", 86_400_000),
    ];

    let mut total: u64 = 0;
    let mut rest = body;
    let mut parsed_any = false;
    while !rest.is_empty() {
        let digits_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits_len == 0 {
            return None;
        }
        let num = rest[..digits_len].parse::<u64>().ok()?;
        let after_num = &rest[digits_len..];
        let (multiplier, next_rest) = UNITS
            .iter()
            .find_map(|&(suffix, mult)| after_num.strip_prefix(suffix).map(|r| (mult, r)))?;
        let chunk = num.checked_mul(multiplier)?;
        total = total.checked_add(chunk)?;
        rest = next_rest;
        parsed_any = true;
    }
    parsed_any.then_some(total)
}

/// Format milliseconds using AOSP `TimeUtils.formatDuration` notation
/// (e.g. `900000` -> `"+15m0s0ms"`, `0` -> `"0"`).
pub fn format_android_duration_ms(ms: u64) -> String {
    if ms == 0 {
        return "0".to_string();
    }
    let d = ms / 86_400_000;
    let rem = ms % 86_400_000;
    let h = rem / 3_600_000;
    let rem = rem % 3_600_000;
    let m = rem / 60_000;
    let rem = rem % 60_000;
    let s = rem / 1_000;
    let ms_rem = rem % 1_000;

    let mut out = String::from("+");
    if d > 0 {
        out.push_str(&format!("{d}d"));
    }
    if d > 0 || h > 0 {
        out.push_str(&format!("{h}h"));
    }
    if d > 0 || h > 0 || m > 0 {
        out.push_str(&format!("{m}m"));
    }
    if d > 0 || h > 0 || m > 0 || s > 0 {
        out.push_str(&format!("{s}s"));
    }
    out.push_str(&format!("{ms_rem}ms"));
    out
}

/// Parse recognized `AlarmManagerService` `Settings:` constants from `dumpsys alarm`
/// into millisecond values. When a `Settings:` header is present, only the indented
/// block immediately beneath it is scanned.
pub fn parse_alarm_settings(text: &str) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    let has_settings_header = text.lines().any(|line| line.trim() == "Settings:");
    let mut in_settings = !has_settings_header;
    let mut settings_indent = 0usize;

    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if has_settings_header {
            if !in_settings {
                if trimmed == "Settings:" {
                    in_settings = true;
                    settings_indent = indent;
                }
                continue;
            }
            if !trimmed.is_empty() && indent <= settings_indent {
                break;
            }
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if let Some(ms) =
                parse_android_duration_ms(v).filter(|_| RECOGNIZED_ALARM_KEYS.contains(&key))
            {
                out.insert(key.to_string(), ms);
            }
        }
    }
    out
}

/// Parse recognized `JobSchedulerService` / `JobConcurrencyManager` integer settings
/// from `dumpsys jobscheduler`.
pub fn parse_jobscheduler_settings(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if !RECOGNIZED_JOBSCHEDULER_KEYS.contains(&key) {
            continue;
        }
        let Some(token) = v.split_whitespace().next() else {
            continue;
        };
        if token.parse::<u32>().is_ok() {
            out.insert(key.to_string(), token.to_string());
        }
    }
    out
}

/// Parse an Android `key1=val1,key2=val2` constants string into ordered,
/// deduplicated `(key, value)` pairs. Later duplicates update the earlier entry
/// in place to preserve key order without retaining duplicates.
pub fn parse_constants_list(raw: &str) -> Vec<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Vec::new();
    }
    let mut entries: Vec<(String, String)> = Vec::new();
    for item in trimmed.split(',') {
        let Some((k, v)) = item.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        let value = v.trim().to_string();
        if let Some((_, existing_val)) = entries.iter_mut().find(|(ek, _)| ek == key) {
            *existing_val = value;
        } else {
            entries.push((key.to_string(), value));
        }
    }
    entries
}

/// Compose an Android `key=value,...` constants string by either setting
/// `managed` entries (`enabled = true`) or removing only `managed` keys
/// (`enabled = false`), preserving unrelated keys and sibling managed entries.
/// Returns `None` when no keys remain so the caller can `settings delete`.
pub fn compose_constants_list(
    existing: Option<&str>,
    managed: &[(&str, &str)],
    enabled: bool,
) -> Option<String> {
    let mut entries = existing.map(parse_constants_list).unwrap_or_default();
    if enabled {
        for &(key, value) in managed {
            if let Some((_, existing_val)) = entries.iter_mut().find(|(ek, _)| ek == key) {
                *existing_val = value.to_string();
            } else {
                entries.push((key.to_string(), value.to_string()));
            }
        }
    } else {
        entries.retain(|(ek, _)| !managed.iter().any(|(mk, _)| ek == mk));
    }

    if entries.is_empty() {
        None
    } else {
        Some(
            entries
                .into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(","),
        )
    }
}

/// Evaluate whether `managed` keys in an Android constants string are all set to
/// their managed values (`On`), completely absent (`Off`), or partially/differently
/// configured (`Custom`).
pub fn evaluate_constants_entries(
    raw: Option<&str>,
    managed: &[(&str, &str)],
) -> TuningToggleState {
    let entries = raw.map(parse_constants_list).unwrap_or_default();
    let any_present = managed
        .iter()
        .any(|(mk, _)| entries.iter().any(|(ek, _)| ek == mk));
    if !any_present {
        return TuningToggleState::Off;
    }
    let all_match = managed.iter().all(|(mk, mv)| {
        entries
            .iter()
            .find(|(ek, _)| ek == mk)
            .is_some_and(|(_, ev)| ev == mv)
    });
    if all_match {
        TuningToggleState::On
    } else {
        TuningToggleState::Custom
    }
}

/// Evaluate `device_config` key/value pairs against `expected` defaults.
pub fn evaluate_device_config_entries(
    values: &[(&str, Option<&str>)],
    expected: &[(&str, &str)],
) -> TuningToggleState {
    let value_for = |key: &str| -> Option<&str> {
        values.iter().find(|(k, _)| *k == key).and_then(|(_, v)| *v)
    };
    let any_present = expected.iter().any(|(k, _)| value_for(k).is_some());
    if !any_present {
        return TuningToggleState::Off;
    }
    let all_match = expected
        .iter()
        .all(|(k, v)| value_for(k).is_some_and(|actual| actual == *v));
    if all_match {
        TuningToggleState::On
    } else {
        TuningToggleState::Custom
    }
}

/// Parse `dumpsys activity settings` output into [`ActivitySettingsSnapshot`].
/// Only `CUR_MAX_CACHED_PROCESSES=` populates `cur_max_cached_processes`;
/// `max_cached_processes=` is stored separately so #99's distinction holds.
pub fn parse_activity_settings(text: &str) -> ActivitySettingsSnapshot {
    let mut snapshot = ActivitySettingsSnapshot::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("CUR_MAX_CACHED_PROCESSES=") {
            if let Ok(parsed) = val.trim().parse::<u32>() {
                snapshot.cur_max_cached_processes = Some(parsed);
            }
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("max_cached_processes=") {
            if let Ok(parsed) = val.trim().parse::<u32>() {
                snapshot.max_cached_processes = Some(parsed);
            }
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("use_compaction=") {
            match val.trim() {
                "true" => snapshot.use_compaction = Some(true),
                "false" => snapshot.use_compaction = Some(false),
                _ => {}
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if RECOGNIZED_ACTIVITY_CONSTANTS.contains(&key) {
                snapshot
                    .activity_constants
                    .insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    snapshot
}

/// Normalize a `device_config get` stdout response (`"null"` or empty -> `None`).
pub fn parse_device_config_value(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "null" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Return `true` when `device_config` is absent or unsupported (e.g. Android 9
/// and older). Permission refusals (`SecurityException`, `Permission Denial`)
/// return `false` so they surface as refused rather than unsupported.
pub fn is_device_config_unsupported(exit_code: Option<i32>, stdout: &str, stderr: &str) -> bool {
    let combined = format!("{stdout}\n{stderr}").to_lowercase();
    if combined.contains("securityexception") || combined.contains("permission denial") {
        return false;
    }
    exit_code == Some(127)
        || combined.contains("not found")
        || combined.contains("can't find service")
        || combined.contains("unknown command")
        || combined.contains("no such file")
}

/// Detect error text emitted on stdout by `device_config` even when exit code is 0.
pub fn is_device_config_error_output(stdout: &str) -> bool {
    stdout.lines().any(|line| {
        let trimmed = line.trim();
        let lower = trimmed.to_lowercase();
        trimmed.contains("Error")
            || trimmed.contains("Failure")
            || trimmed.contains("Exception")
            || lower.contains("can't find service")
            || lower.contains("unknown command")
            || lower.contains("not found")
    })
}

/// Build the full [`PerformanceTuningState`] from parsed live reads.
pub fn build_performance_state(inputs: PerformanceStateInputs<'_>) -> PerformanceTuningState {
    let slow_service_restarts = evaluate_constants_entries(
        inputs.activity_manager_constants,
        SLOW_SERVICE_RESTARTS_ENTRIES,
    );
    let bg_cpu_limit =
        evaluate_constants_entries(inputs.activity_manager_constants, BG_CPU_LIMIT_ENTRIES);

    let (alarm_backend, alarm_entries) =
        alarm_config_for_sdk(inputs.android_sdk, inputs.device_config_supported);
    let alarm_wakeups = match alarm_backend {
        WakeupBackend::GlobalConstants => Some(evaluate_constants_entries(
            inputs.alarm_manager_constants,
            alarm_entries,
        )),
        WakeupBackend::DeviceConfig => {
            let values = [("min_interval", inputs.alarm_min_interval_override)];
            Some(evaluate_device_config_entries(&values, alarm_entries))
        }
        WakeupBackend::Unsupported => None,
    };

    let (jobscheduler_backend, js_entries) =
        jobscheduler_config_for_sdk(inputs.android_sdk, inputs.device_config_supported);
    let jobscheduler_wakeups = match jobscheduler_backend {
        WakeupBackend::GlobalConstants => Some(evaluate_constants_entries(
            inputs.job_scheduler_constants,
            js_entries,
        )),
        WakeupBackend::DeviceConfig => {
            let js_values = [
                (
                    "concurrency_max_bg_screen_on_normal",
                    inputs.job_concurrency_max_bg_on_normal,
                ),
                (
                    "concurrency_max_bg_screen_off_normal",
                    inputs.job_concurrency_max_bg_off_normal,
                ),
                (
                    "min_ready_non_active_jobs_count",
                    inputs.job_min_ready_non_active,
                ),
            ];
            Some(evaluate_device_config_entries(&js_values, js_entries))
        }
        WakeupBackend::Unsupported => None,
    };

    let (max_cached_processes_override, use_compaction_override) = if inputs.device_config_supported
    {
        (
            inputs.max_cached_processes_override.map(str::to_string),
            inputs.use_compaction_override.map(str::to_string),
        )
    } else {
        (None, None)
    };

    let fewer_wakeups = match (alarm_wakeups, jobscheduler_wakeups) {
        (Some(TuningToggleState::On), Some(TuningToggleState::On)) => TuningToggleState::On,
        (Some(TuningToggleState::Off), Some(TuningToggleState::Off)) => TuningToggleState::Off,
        (Some(_), Some(_)) => TuningToggleState::Custom,
        (Some(a), None) => a,
        (None, Some(j)) => j,
        (None, None) => TuningToggleState::Off,
    };

    PerformanceTuningState {
        device_config_supported: inputs.device_config_supported,
        max_cached_processes_override,
        use_compaction_live: inputs.activity_settings.use_compaction,
        use_compaction_override,
        slow_service_restarts,
        bg_cpu_limit,
        activity_manager_constants: inputs.activity_manager_constants.map(str::to_string),
        fewer_wakeups,
        alarm_wakeups,
        alarm_backend,
        jobscheduler_wakeups,
        jobscheduler_backend,
        alarm_manager_constants: inputs.alarm_manager_constants.map(str::to_string),
        job_scheduler_constants: inputs.job_scheduler_constants.map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_constants_list_handles_empty_null_spaces_and_deduplicates_in_place() {
        assert!(parse_constants_list("").is_empty());
        assert!(parse_constants_list("   ").is_empty());
        assert!(parse_constants_list("null").is_empty());

        let parsed = parse_constants_list(
            " foo = 1 , service_restart_duration = 1000 , foo = 2 , , bar=baz ",
        );
        assert_eq!(
            parsed,
            vec![
                ("foo".to_string(), "2".to_string()),
                ("service_restart_duration".to_string(), "1000".to_string()),
                ("bar".to_string(), "baz".to_string()),
            ]
        );
    }

    #[test]
    fn compose_constants_list_preserves_siblings_and_unrelated_keys_across_toggles() {
        // Start with an unrelated user/OEM key.
        let initial = Some("custom_oem_flag=42");

        // Enable slow restarts: preserves custom_oem_flag.
        let with_slow =
            compose_constants_list(initial, SLOW_SERVICE_RESTARTS_ENTRIES, true).unwrap();
        assert_eq!(
            with_slow,
            "custom_oem_flag=42,service_restart_duration=30000,service_min_restart_time_between=60000"
        );

        // Enable bg CPU limit: preserves custom_oem_flag and slow restarts.
        let with_both =
            compose_constants_list(Some(&with_slow), BG_CPU_LIMIT_ENTRIES, true).unwrap();
        assert_eq!(
            with_both,
            "custom_oem_flag=42,service_restart_duration=30000,service_min_restart_time_between=60000,power_check_interval=60000,power_check_max_cpu_1=10,power_check_max_cpu_2=10,power_check_max_cpu_3=5,power_check_max_cpu_4=2"
        );

        // Disable slow restarts: bg CPU limit and custom_oem_flag stay intact.
        let only_cpu =
            compose_constants_list(Some(&with_both), SLOW_SERVICE_RESTARTS_ENTRIES, false).unwrap();
        assert_eq!(
            only_cpu,
            "custom_oem_flag=42,power_check_interval=60000,power_check_max_cpu_1=10,power_check_max_cpu_2=10,power_check_max_cpu_3=5,power_check_max_cpu_4=2"
        );

        // Disable bg CPU limit: unrelated custom_oem_flag remains.
        let only_custom =
            compose_constants_list(Some(&only_cpu), BG_CPU_LIMIT_ENTRIES, false).unwrap();
        assert_eq!(only_custom, "custom_oem_flag=42");

        // When no unrelated keys exist, disabling returns None so settings delete runs.
        let both_no_custom =
            compose_constants_list(None, SLOW_SERVICE_RESTARTS_ENTRIES, true).unwrap();
        let both_no_custom =
            compose_constants_list(Some(&both_no_custom), BG_CPU_LIMIT_ENTRIES, true).unwrap();
        let after_slow_off =
            compose_constants_list(Some(&both_no_custom), SLOW_SERVICE_RESTARTS_ENTRIES, false)
                .unwrap();
        assert_eq!(
            compose_constants_list(Some(&after_slow_off), BG_CPU_LIMIT_ENTRIES, false),
            None
        );
    }

    #[test]
    fn compose_constants_list_updates_existing_managed_keys_in_place_without_duplicates() {
        let existing = Some(
            "service_restart_duration=1000,other=9,service_restart_duration=2000,service_min_restart_time_between=10000",
        );
        let updated =
            compose_constants_list(existing, SLOW_SERVICE_RESTARTS_ENTRIES, true).unwrap();
        assert_eq!(
            updated,
            "service_restart_duration=30000,other=9,service_min_restart_time_between=60000"
        );
    }

    #[test]
    fn evaluate_constants_entries_distinguishes_on_off_and_custom() {
        assert_eq!(
            evaluate_constants_entries(None, SLOW_SERVICE_RESTARTS_ENTRIES),
            TuningToggleState::Off
        );
        assert_eq!(
            evaluate_constants_entries(Some("other=1"), SLOW_SERVICE_RESTARTS_ENTRIES),
            TuningToggleState::Off
        );
        assert_eq!(
            evaluate_constants_entries(
                Some(
                    "other=1,service_restart_duration=30000,service_min_restart_time_between=60000"
                ),
                SLOW_SERVICE_RESTARTS_ENTRIES
            ),
            TuningToggleState::On
        );
        // Only one of the two keys present -> Custom.
        assert_eq!(
            evaluate_constants_entries(
                Some("service_restart_duration=30000"),
                SLOW_SERVICE_RESTARTS_ENTRIES
            ),
            TuningToggleState::Custom
        );
        // Both present, different value -> Custom.
        assert_eq!(
            evaluate_constants_entries(
                Some("service_restart_duration=15000,service_min_restart_time_between=60000"),
                SLOW_SERVICE_RESTARTS_ENTRIES
            ),
            TuningToggleState::Custom
        );
    }

    #[test]
    fn evaluate_device_config_entries_distinguishes_on_off_and_custom() {
        assert_eq!(
            evaluate_device_config_entries(
                &[
                    ("concurrency_max_bg_screen_on_normal", None),
                    ("concurrency_max_bg_screen_off_normal", None),
                    ("min_ready_non_active_jobs_count", None),
                ],
                JOBSCHEDULER_API31_33_ENTRIES
            ),
            TuningToggleState::Off
        );
        assert_eq!(
            evaluate_device_config_entries(
                &[
                    ("concurrency_max_bg_screen_on_normal", Some("2")),
                    ("concurrency_max_bg_screen_off_normal", Some("2")),
                    ("min_ready_non_active_jobs_count", Some("10")),
                ],
                JOBSCHEDULER_API31_33_ENTRIES
            ),
            TuningToggleState::On
        );
        assert_eq!(
            evaluate_device_config_entries(
                &[
                    ("concurrency_max_bg_screen_on_normal", Some("2")),
                    ("concurrency_max_bg_screen_off_normal", None),
                    ("min_ready_non_active_jobs_count", Some("10")),
                ],
                JOBSCHEDULER_API31_33_ENTRIES
            ),
            TuningToggleState::Custom
        );
    }

    #[test]
    fn sdk_and_backend_selectors_match_aosp_matrix() {
        assert_eq!(parse_sdk_version(" 30\n"), Some(30));
        assert_eq!(parse_sdk_version("0"), None);
        assert_eq!(parse_sdk_version("abc"), None);
        assert_eq!(parse_sdk_version(""), None);

        // None / <26
        assert_eq!(
            alarm_config_for_sdk(None, true).0,
            WakeupBackend::Unsupported
        );
        assert_eq!(
            alarm_config_for_sdk(Some(25), true).0,
            WakeupBackend::Unsupported
        );
        assert_eq!(
            jobscheduler_config_for_sdk(None, true).0,
            WakeupBackend::Unsupported
        );

        // API 28 (Android 9): Alarm global constants, JobScheduler unsupported
        assert_eq!(
            alarm_config_for_sdk(Some(28), false),
            (
                WakeupBackend::GlobalConstants,
                ALARM_MANAGER_WAKEUPS_ENTRIES
            )
        );
        assert_eq!(
            jobscheduler_config_for_sdk(Some(28), false).0,
            WakeupBackend::Unsupported
        );

        // API 29 (Android 10): GlobalConstants for both; JS has 2 keys
        assert_eq!(
            jobscheduler_config_for_sdk(Some(29), true),
            (WakeupBackend::GlobalConstants, JOBSCHEDULER_API29_ENTRIES)
        );

        // API 30 (Android 11 SHIELD): GlobalConstants for both; JS has 3 keys
        assert_eq!(
            alarm_config_for_sdk(Some(30), true),
            (
                WakeupBackend::GlobalConstants,
                ALARM_MANAGER_WAKEUPS_ENTRIES
            )
        );
        assert_eq!(
            jobscheduler_config_for_sdk(Some(30), true),
            (WakeupBackend::GlobalConstants, JOBSCHEDULER_API30_ENTRIES)
        );

        // API 31–33 (Android 12–13): DeviceConfig for both (if supported)
        for sdk in [31, 33] {
            assert_eq!(
                alarm_config_for_sdk(Some(sdk), true),
                (
                    WakeupBackend::DeviceConfig,
                    ALARM_MANAGER_API31_PLUS_ENTRIES
                )
            );
            assert_eq!(
                jobscheduler_config_for_sdk(Some(sdk), true),
                (WakeupBackend::DeviceConfig, JOBSCHEDULER_API31_33_ENTRIES)
            );
            assert_eq!(
                alarm_config_for_sdk(Some(sdk), false).0,
                WakeupBackend::Unsupported
            );
            assert_eq!(
                jobscheduler_config_for_sdk(Some(sdk), false).0,
                WakeupBackend::Unsupported
            );
        }

        // API 34+ (Android 14+): DeviceConfig; JS drops legacy integer concurrency keys
        assert_eq!(
            alarm_config_for_sdk(Some(34), true),
            (
                WakeupBackend::DeviceConfig,
                ALARM_MANAGER_API31_PLUS_ENTRIES
            )
        );
        assert_eq!(
            jobscheduler_config_for_sdk(Some(34), true),
            (WakeupBackend::DeviceConfig, JOBSCHEDULER_API34_PLUS_ENTRIES)
        );
    }

    #[test]
    fn android_duration_parsing_and_formatting_roundtrip() {
        assert_eq!(parse_android_duration_ms("0"), Some(0));
        assert_eq!(parse_android_duration_ms("900000"), Some(900_000));
        assert_eq!(parse_android_duration_ms("+15m0s0ms"), Some(900_000));
        assert_eq!(parse_android_duration_ms("+30m0s0ms"), Some(1_800_000));
        assert_eq!(
            parse_android_duration_ms("+1d2h3m4s5ms"),
            Some(86_400_000 + 2 * 3_600_000 + 3 * 60_000 + 4 * 1_000 + 5)
        );
        assert_eq!(parse_android_duration_ms("-500ms"), None);
        assert_eq!(parse_android_duration_ms("+"), None);
        assert_eq!(parse_android_duration_ms(""), None);
        assert_eq!(parse_android_duration_ms("15x"), None);

        assert_eq!(format_android_duration_ms(0), "0");
        assert_eq!(format_android_duration_ms(60_000), "+1m0s0ms");
        assert_eq!(format_android_duration_ms(900_000), "+15m0s0ms");
        assert_eq!(format_android_duration_ms(1_800_000), "+30m0s0ms");
        assert_eq!(
            format_android_duration_ms(86_400_000 + 2 * 3_600_000 + 3 * 60_000 + 4 * 1_000 + 5),
            "+1d2h3m4s5ms"
        );
    }

    #[test]
    fn alarm_and_jobscheduler_dumpsys_parsers_extract_expected_keys() {
        let alarm_dump = concat!(
            "Current Alarm Manager state:\n",
            "  Settings:\n",
            "    min_futurity=+5s0ms\n",
            "    min_interval=+15m0s0ms\n",
            "    allow_while_idle_long_time=+30m0s0ms\n",
            "    app_standby_window=+1h0m0s0ms\n",
            "  Next wake lock:\n",
            "    min_interval=999\n",
        );
        let parsed_alarm = parse_alarm_settings(alarm_dump);
        assert_eq!(parsed_alarm.get("min_interval").copied(), Some(900_000));
        assert_eq!(
            parsed_alarm.get("allow_while_idle_long_time").copied(),
            Some(1_800_000)
        );

        let js_api30_dump = concat!(
            "  Settings:\n",
            "    min_ready_non_active_jobs_count=10\n",
            "    max_job_max_bg_on_normal=2\n",
            "    max_job_max_bg_off_normal=2\n",
        );
        let parsed_30 = parse_jobscheduler_settings(js_api30_dump);
        assert_eq!(
            parsed_30
                .get("min_ready_non_active_jobs_count")
                .map(String::as_str),
            Some("10")
        );
        assert_eq!(
            parsed_30
                .get("max_job_max_bg_on_normal")
                .map(String::as_str),
            Some("2")
        );
        assert_eq!(
            parsed_30
                .get("max_job_max_bg_off_normal")
                .map(String::as_str),
            Some("2")
        );

        let js_api31_dump = concat!(
            "  Settings:\n",
            "    min_ready_non_active_jobs_count=10 \n",
            "  Concurrency:\n",
            "    concurrency_max_bg_screen_on_normal=2 \n",
            "    concurrency_max_bg_screen_off_normal=2 \n",
        );
        let parsed_31 = parse_jobscheduler_settings(js_api31_dump);
        assert_eq!(
            parsed_31
                .get("min_ready_non_active_jobs_count")
                .map(String::as_str),
            Some("10")
        );
        assert_eq!(
            parsed_31
                .get("concurrency_max_bg_screen_on_normal")
                .map(String::as_str),
            Some("2")
        );
        assert_eq!(
            parsed_31
                .get("concurrency_max_bg_screen_off_normal")
                .map(String::as_str),
            Some("2")
        );
    }

    #[test]
    fn parse_activity_settings_parses_real_shield_capture_fixture() {
        let fixture = include_str!(
            "../../tests/fixtures/devices/shield-tv-pro/dumpsys-activity-settings.txt"
        );
        let parsed = parse_activity_settings(fixture);
        assert_eq!(parsed.cur_max_cached_processes, Some(32));
        assert_eq!(parsed.max_cached_processes, Some(32));
        assert_eq!(parsed.use_compaction, Some(false));
        assert_eq!(
            parsed
                .activity_constants
                .get("service_restart_duration")
                .map(String::as_str),
            Some("1000")
        );
        assert_eq!(
            parsed
                .activity_constants
                .get("service_min_restart_time_between")
                .map(String::as_str),
            Some("10000")
        );
        assert_eq!(
            parsed
                .activity_constants
                .get("power_check_interval")
                .map(String::as_str),
            Some("300000")
        );
        assert_eq!(
            parsed
                .activity_constants
                .get("power_check_max_cpu_1")
                .map(String::as_str),
            Some("25")
        );
        assert_eq!(
            parsed
                .activity_constants
                .get("power_check_max_cpu_4")
                .map(String::as_str),
            Some("2")
        );

        // #99 invariant: max_cached_processes= alone does not populate CUR_MAX_CACHED_PROCESSES.
        let only_max = parse_activity_settings("  max_cached_processes=8\n");
        assert_eq!(only_max.cur_max_cached_processes, None);
        assert_eq!(only_max.max_cached_processes, Some(8));
    }

    #[test]
    fn device_config_unsupported_never_swallows_permission_denials() {
        assert!(is_device_config_unsupported(Some(127), "", ""));
        assert!(is_device_config_unsupported(
            Some(1),
            "",
            "/system/bin/sh: device_config: not found"
        ));
        assert!(is_device_config_unsupported(
            Some(255),
            "Can't find service: device_config",
            ""
        ));
        assert!(is_device_config_unsupported(
            Some(1),
            "Unknown command: device_config",
            ""
        ));
        assert!(!is_device_config_unsupported(
            Some(255),
            "",
            "java.lang.SecurityException: Permission Denial: reading device_config"
        ));
        assert!(!is_device_config_unsupported(
            Some(127),
            "SecurityException: denied",
            ""
        ));
        assert!(!is_device_config_unsupported(Some(0), "8", ""));
    }

    #[test]
    fn device_config_value_and_error_output_helpers() {
        assert_eq!(parse_device_config_value(""), None);
        assert_eq!(parse_device_config_value("null\n"), None);
        assert_eq!(parse_device_config_value(" 8 \n"), Some("8".to_string()));

        assert!(!is_device_config_error_output("null\n"));
        assert!(!is_device_config_error_output("true\n"));
        assert!(is_device_config_error_output("Error: no such namespace\n"));
        assert!(is_device_config_error_output(
            "Can't find service: device_config\n"
        ));
        assert!(is_device_config_error_output(
            "java.lang.SecurityException\n"
        ));
    }

    #[test]
    fn build_performance_state_handles_sdk_backends_accurately() {
        let activity_settings = ActivitySettingsSnapshot {
            cur_max_cached_processes: Some(8),
            max_cached_processes: Some(8),
            use_compaction: Some(true),
            activity_constants: BTreeMap::new(),
        };

        // API 30 (Android 11 / SHIELD): global.job_scheduler_constants + global.alarm_manager_constants
        let api30 = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(30),
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: Some(
                "service_restart_duration=30000,service_min_restart_time_between=60000",
            ),
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            job_scheduler_constants: Some(
                "max_job_max_bg_on_normal=2,max_job_max_bg_off_normal=2,min_ready_non_active_jobs_count=10",
            ),
            max_cached_processes_override: Some("8"),
            use_compaction_override: Some("true"),
            alarm_min_interval_override: None,
            job_concurrency_max_bg_on_normal: None,
            job_concurrency_max_bg_off_normal: None,
            job_min_ready_non_active: None,
        });
        assert!(api30.device_config_supported);
        assert_eq!(api30.alarm_backend, WakeupBackend::GlobalConstants);
        assert_eq!(api30.jobscheduler_backend, WakeupBackend::GlobalConstants);
        assert_eq!(api30.max_cached_processes_override.as_deref(), Some("8"));
        assert_eq!(api30.use_compaction_live, Some(true));
        assert_eq!(api30.use_compaction_override.as_deref(), Some("true"));
        assert_eq!(api30.slow_service_restarts, TuningToggleState::On);
        assert_eq!(api30.bg_cpu_limit, TuningToggleState::Off);
        assert_eq!(api30.alarm_wakeups, Some(TuningToggleState::On));
        assert_eq!(api30.jobscheduler_wakeups, Some(TuningToggleState::On));
        assert_eq!(api30.fewer_wakeups, TuningToggleState::On);

        // API 29 (Android 10): only the two concurrency keys exist in job_scheduler_constants
        let api29 = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(29),
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            job_scheduler_constants: Some("max_job_max_bg_on_normal=2,max_job_max_bg_off_normal=2"),
            max_cached_processes_override: None,
            use_compaction_override: None,
            alarm_min_interval_override: None,
            job_concurrency_max_bg_on_normal: None,
            job_concurrency_max_bg_off_normal: None,
            job_min_ready_non_active: None,
        });
        assert_eq!(api29.jobscheduler_backend, WakeupBackend::GlobalConstants);
        assert_eq!(api29.jobscheduler_wakeups, Some(TuningToggleState::On));
        assert_eq!(api29.fewer_wakeups, TuningToggleState::On);

        // API 31 (Android 12): ignores Settings.Global and reads device_config namespaces
        let api31 = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(31),
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: None,
            job_scheduler_constants: None,
            max_cached_processes_override: None,
            use_compaction_override: None,
            alarm_min_interval_override: Some("900000"),
            job_concurrency_max_bg_on_normal: Some("2"),
            job_concurrency_max_bg_off_normal: Some("2"),
            job_min_ready_non_active: Some("10"),
        });
        assert_eq!(api31.alarm_backend, WakeupBackend::DeviceConfig);
        assert_eq!(api31.jobscheduler_backend, WakeupBackend::DeviceConfig);
        assert_eq!(api31.alarm_wakeups, Some(TuningToggleState::On));
        assert_eq!(api31.jobscheduler_wakeups, Some(TuningToggleState::On));
        assert_eq!(api31.fewer_wakeups, TuningToggleState::On);

        // API 34 (Android 14+): only min_ready_non_active_jobs_count for JobScheduler
        let api34 = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(34),
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: None,
            job_scheduler_constants: None,
            max_cached_processes_override: None,
            use_compaction_override: None,
            alarm_min_interval_override: Some("900000"),
            job_concurrency_max_bg_on_normal: None,
            job_concurrency_max_bg_off_normal: None,
            job_min_ready_non_active: Some("10"),
        });
        assert_eq!(api34.alarm_wakeups, Some(TuningToggleState::On));
        assert_eq!(api34.jobscheduler_wakeups, Some(TuningToggleState::On));
        assert_eq!(api34.fewer_wakeups, TuningToggleState::On);

        // Partial wakeups on API 30: alarm on, jobscheduler off -> Custom.
        let mixed = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(30),
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            job_scheduler_constants: None,
            max_cached_processes_override: None,
            use_compaction_override: None,
            alarm_min_interval_override: None,
            job_concurrency_max_bg_on_normal: None,
            job_concurrency_max_bg_off_normal: None,
            job_min_ready_non_active: None,
        });
        assert_eq!(mixed.alarm_wakeups, Some(TuningToggleState::On));
        assert_eq!(mixed.jobscheduler_wakeups, Some(TuningToggleState::Off));
        assert_eq!(mixed.fewer_wakeups, TuningToggleState::Custom);

        // Legacy (API 28): device_config unsupported, alarm_manager_constants supported, jobscheduler unsupported.
        let legacy = build_performance_state(PerformanceStateInputs {
            android_sdk: Some(28),
            device_config_supported: false,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            job_scheduler_constants: None,
            max_cached_processes_override: Some("8"),
            use_compaction_override: Some("true"),
            alarm_min_interval_override: None,
            job_concurrency_max_bg_on_normal: Some("2"),
            job_concurrency_max_bg_off_normal: Some("2"),
            job_min_ready_non_active: Some("10"),
        });
        assert!(!legacy.device_config_supported);
        assert_eq!(legacy.max_cached_processes_override, None);
        assert_eq!(legacy.use_compaction_override, None);
        assert_eq!(legacy.alarm_backend, WakeupBackend::GlobalConstants);
        assert_eq!(legacy.jobscheduler_backend, WakeupBackend::Unsupported);
        assert_eq!(legacy.alarm_wakeups, Some(TuningToggleState::On));
        assert_eq!(legacy.jobscheduler_wakeups, None);
        assert_eq!(legacy.fewer_wakeups, TuningToggleState::On);

        // Unknown SDK -> never guess backend.
        let unknown_sdk = build_performance_state(PerformanceStateInputs {
            android_sdk: None,
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: None,
            job_scheduler_constants: None,
            max_cached_processes_override: None,
            use_compaction_override: None,
            alarm_min_interval_override: None,
            job_concurrency_max_bg_on_normal: None,
            job_concurrency_max_bg_off_normal: None,
            job_min_ready_non_active: None,
        });
        assert_eq!(unknown_sdk.alarm_backend, WakeupBackend::Unsupported);
        assert_eq!(unknown_sdk.jobscheduler_backend, WakeupBackend::Unsupported);
        assert_eq!(unknown_sdk.alarm_wakeups, None);
        assert_eq!(unknown_sdk.jobscheduler_wakeups, None);
        assert_eq!(unknown_sdk.fewer_wakeups, TuningToggleState::Off);
    }
}
