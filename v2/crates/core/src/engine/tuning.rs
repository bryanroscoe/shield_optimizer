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

/// Managed `global.alarm_manager_constants` entries for fewer background wake-ups.
pub const ALARM_MANAGER_WAKEUPS_ENTRIES: &[(&str, &str)] = &[
    ("min_interval", "900000"),
    ("allow_while_idle_long_time", "1800000"),
];

/// Managed `device_config` (`jobscheduler` namespace) entries for fewer background wake-ups.
pub const JOBSCHEDULER_WAKEUPS_ENTRIES: &[(&str, &str)] = &[
    ("max_job_max_bg_on_normal", "2"),
    ("max_job_max_bg_off_normal", "2"),
    ("min_ready_non_active_jobs_count", "10"),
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
    pub alarm_wakeups: TuningToggleState,
    pub jobscheduler_wakeups: Option<TuningToggleState>,
    pub alarm_manager_constants: Option<String>,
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
    pub device_config_supported: bool,
    pub activity_settings: &'a ActivitySettingsSnapshot,
    pub activity_manager_constants: Option<&'a str>,
    pub alarm_manager_constants: Option<&'a str>,
    pub max_cached_processes_override: Option<&'a str>,
    pub use_compaction_override: Option<&'a str>,
    pub job_max_bg_on_normal: Option<&'a str>,
    pub job_max_bg_off_normal: Option<&'a str>,
    pub job_min_ready_non_active: Option<&'a str>,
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
    let alarm_wakeups = evaluate_constants_entries(
        inputs.alarm_manager_constants,
        ALARM_MANAGER_WAKEUPS_ENTRIES,
    );

    let (max_cached_processes_override, use_compaction_override, jobscheduler_wakeups) =
        if inputs.device_config_supported {
            let js_values = [
                ("max_job_max_bg_on_normal", inputs.job_max_bg_on_normal),
                ("max_job_max_bg_off_normal", inputs.job_max_bg_off_normal),
                (
                    "min_ready_non_active_jobs_count",
                    inputs.job_min_ready_non_active,
                ),
            ];
            let js_state = evaluate_device_config_entries(&js_values, JOBSCHEDULER_WAKEUPS_ENTRIES);
            (
                inputs.max_cached_processes_override.map(str::to_string),
                inputs.use_compaction_override.map(str::to_string),
                Some(js_state),
            )
        } else {
            (None, None, None)
        };

    let fewer_wakeups = match jobscheduler_wakeups {
        Some(js) => match (alarm_wakeups, js) {
            (TuningToggleState::On, TuningToggleState::On) => TuningToggleState::On,
            (TuningToggleState::Off, TuningToggleState::Off) => TuningToggleState::Off,
            _ => TuningToggleState::Custom,
        },
        None => alarm_wakeups,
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
        jobscheduler_wakeups,
        alarm_manager_constants: inputs.alarm_manager_constants.map(str::to_string),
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
                    ("max_job_max_bg_on_normal", None),
                    ("max_job_max_bg_off_normal", None),
                    ("min_ready_non_active_jobs_count", None),
                ],
                JOBSCHEDULER_WAKEUPS_ENTRIES
            ),
            TuningToggleState::Off
        );
        assert_eq!(
            evaluate_device_config_entries(
                &[
                    ("max_job_max_bg_on_normal", Some("2")),
                    ("max_job_max_bg_off_normal", Some("2")),
                    ("min_ready_non_active_jobs_count", Some("10")),
                ],
                JOBSCHEDULER_WAKEUPS_ENTRIES
            ),
            TuningToggleState::On
        );
        assert_eq!(
            evaluate_device_config_entries(
                &[
                    ("max_job_max_bg_on_normal", Some("2")),
                    ("max_job_max_bg_off_normal", None),
                    ("min_ready_non_active_jobs_count", Some("10")),
                ],
                JOBSCHEDULER_WAKEUPS_ENTRIES
            ),
            TuningToggleState::Custom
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
    fn build_performance_state_handles_android_10_plus_and_legacy_devices() {
        let activity_settings = ActivitySettingsSnapshot {
            cur_max_cached_processes: Some(8),
            max_cached_processes: Some(8),
            use_compaction: Some(true),
            activity_constants: BTreeMap::new(),
        };

        let modern = build_performance_state(PerformanceStateInputs {
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: Some(
                "service_restart_duration=30000,service_min_restart_time_between=60000",
            ),
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            max_cached_processes_override: Some("8"),
            use_compaction_override: Some("true"),
            job_max_bg_on_normal: Some("2"),
            job_max_bg_off_normal: Some("2"),
            job_min_ready_non_active: Some("10"),
        });
        assert!(modern.device_config_supported);
        assert_eq!(modern.max_cached_processes_override.as_deref(), Some("8"));
        assert_eq!(modern.use_compaction_live, Some(true));
        assert_eq!(modern.use_compaction_override.as_deref(), Some("true"));
        assert_eq!(modern.slow_service_restarts, TuningToggleState::On);
        assert_eq!(modern.bg_cpu_limit, TuningToggleState::Off);
        assert_eq!(modern.alarm_wakeups, TuningToggleState::On);
        assert_eq!(modern.jobscheduler_wakeups, Some(TuningToggleState::On));
        assert_eq!(modern.fewer_wakeups, TuningToggleState::On);

        // Partial wakeups: alarm on, jobscheduler off -> Custom.
        let mixed = build_performance_state(PerformanceStateInputs {
            device_config_supported: true,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            max_cached_processes_override: None,
            use_compaction_override: None,
            job_max_bg_on_normal: None,
            job_max_bg_off_normal: None,
            job_min_ready_non_active: None,
        });
        assert_eq!(mixed.alarm_wakeups, TuningToggleState::On);
        assert_eq!(mixed.jobscheduler_wakeups, Some(TuningToggleState::Off));
        assert_eq!(mixed.fewer_wakeups, TuningToggleState::Custom);

        // Legacy (< Android 10): device_config unsupported, fewer_wakeups follows alarm_wakeups.
        let legacy = build_performance_state(PerformanceStateInputs {
            device_config_supported: false,
            activity_settings: &activity_settings,
            activity_manager_constants: None,
            alarm_manager_constants: Some("min_interval=900000,allow_while_idle_long_time=1800000"),
            max_cached_processes_override: Some("8"),
            use_compaction_override: Some("true"),
            job_max_bg_on_normal: Some("2"),
            job_max_bg_off_normal: Some("2"),
            job_min_ready_non_active: Some("10"),
        });
        assert!(!legacy.device_config_supported);
        assert_eq!(legacy.max_cached_processes_override, None);
        assert_eq!(legacy.use_compaction_override, None);
        assert_eq!(legacy.jobscheduler_wakeups, None);
        assert_eq!(legacy.fewer_wakeups, TuningToggleState::On);
    }
}
