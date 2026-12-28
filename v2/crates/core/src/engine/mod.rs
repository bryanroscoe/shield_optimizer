//! Engine — pure logic with no I/O.
//!
//! Per architectural commitment #1 (see `v2/README.md`): nothing in this module
//! should call ADB, read files, or make network requests. The engine returns
//! plans that the host layer (Tauri commands) is responsible for executing
//! through the ADB driver.

pub mod apk_abis;
pub mod apk_icon;
pub mod apk_verify;
pub mod app_lists;
pub mod app_review;
pub mod background;
pub mod bug_report;
pub mod cast_name;
pub mod crashes;
pub mod detection;
pub mod diagnostics;
pub mod fire_os;
pub mod install_outcome;
pub mod launch;
pub mod launcher;
pub mod log_redact;
pub mod logcat;
pub mod maintenance;
pub mod media;
pub mod net_check;
pub mod optimize;
pub mod remote_keys;
pub mod remote_links;
pub mod safety;
pub mod snapshot;
pub mod support;
pub mod telemetry;
pub mod telemetry_diag;
pub mod tuning;
pub mod tv_companion;
pub mod types;
pub mod volume_route;

pub use app_lists::{AppList, AppListBundle};
pub use background::{
    check_boot_receivers_error, check_procstats_error, classify_restriction_state,
    is_appop_unsupported_output, is_valid_appop_package, parse_appop_mode, parse_boot_receivers,
    parse_procstats_recent, restriction_refusal_reason, target_ops_for_mode,
    verify_restriction_readback, AppOpMode, BackgroundOpStatus, BackgroundRestrictionLevel,
    BackgroundRestrictionMode, BackgroundRestrictionResult, BackgroundRestrictionState,
    RecentBackgroundApp, KEEP_ASLEEP_OPS, STRICT_BACKGROUND_OPS,
};
pub use detection::{
    detect_device_type, fire_os_evidence, is_fire_tv, tv_evidence, DeviceType, FireOsEvidence,
    TvEvidence, AMAZON_LAUNCHER_PACKAGE,
};
pub use diagnostics::{format_diagnostics, DeviceDiagnostics, DiagnosticsInput};
pub use fire_os::{
    classify_apk_path, open_app_details_command, parse_am_start_outcome, parse_du_kb,
    parse_fire_os_version, parse_uninstallable_provider_output, sort_uninstallable_apps,
    FireOsAppCopyState, FireOsSetting, FireOsUninstallableApp, FireOsUninstallableReport,
    FireOsVersion, UninstallableProviderRead, MAX_UNINSTALLABLE_APPS, SYSTEM_APP_UNINSTALL_URI,
};
pub use launcher::{
    active_fire_os_launcher, add_accessibility_service, components_match,
    format_accessibility_services, home_keep_reason, is_last_enabled_home_handler,
    is_valid_component_name, is_valid_package_name, launcher_rows, may_be_home_handler,
    normalize_component_name, paired_transient_holders, parse_accessibility_enabled,
    parse_accessibility_services, pick_current_home, plan_home_safe_disables,
    registered_fire_os_launchers, remove_accessibility_service,
    should_restore_accessibility_disabled, system_accessibility_use, FireOsLauncherConfig,
    HomeKeepReason, HomeReading, LauncherCatalog, LauncherEntry, LauncherStatus,
    SystemAccessibilityUse, ACCESSIBILITY_SHORTCUT_TARGET_KEY, SYSTEM_ACCESSIBILITY_FEATURES,
};
pub use media::{
    build_capabilities, parse_media_codecs, surround_mode, video_formats, AudioPassthrough,
    Decoder, DisplayModeEntry, MediaCapabilities, SurroundMode, Verdict, VerdictLevel, VideoFormat,
};
pub use optimize::{compute_plan, OptimizeInputs, OptimizePlan};
pub use safety::{
    active_role_reason, classify as classify_safety, classify_with_catalog, classify_with_sources,
    eligible_for_free_disable, is_never_disable, removal_refusal_reason, shell_command_blocked,
    ActiveRoles, CatalogVerdict, Safety, SafetySource,
};
pub use snapshot::{
    compute_snapshot_drift, filter_apply_plan, format_tv_update_context, verified_hardware_id,
    DriftCheckError, DriftCheckInputs, DriftItem, DriftItemKind, Snapshot, SnapshotApplyPlan,
    SnapshotDriftReport, SnapshotError, SnapshotRestoreSelection, SCHEMA_VERSION,
};
pub use support::{classify_support, parse_support_rules, SupportInfo, SupportRules, SupportTier};
pub use tv_companion::{
    companion_launch_shell_command, evaluate_self_adb, format_sha256_hex, is_loopback_host,
    normalize_sha256_hex, parse_companion_readiness, validate_companion_package,
    verify_companion_sha256, CompanionDistribution, CompanionReadiness, CompanionVerifyError,
    SelfAdbMode, SelfAdbPolicyInput, SelfAdbRefusalCode, SelfAdbVerdict, COMPANION_MAIN_ACTIVITY,
    COMPANION_PACKAGE_ID, MAX_COMPANION_APK_BYTES, SELF_ADB_DEFAULT_PORT, SELF_ADB_HOST,
};
pub use types::{
    ActionMethod, AppCategory, AppEntry, Device, DeviceProperties, DeviceStatus, InstallSource,
    OptimizeAction, OptimizeMode, OptimizePlanItem, RiskTier, SkipReason,
};
