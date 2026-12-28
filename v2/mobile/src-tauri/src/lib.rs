//! ATV Optimizer mobile Tauri entry point.
//!
//! This crate wires the shared core to an Android wireless-ADB transport. Host
//! builds compile the same code with a stub transport so CI can validate the
//! Rust command surface before Android hardware is available.

// clippy's `double_must_use` fires on the futures that
// `#[async_trait]` generates for every trait method. The attribute is the
// macro's, not ours, so there is nothing to change at the call sites.
#![allow(clippy::double_must_use)]
mod app_review_commands;
mod billing_commands;
mod bug_report_commands;
mod export_commands;
mod file_commands;
mod import_commands;
mod play_billing;
mod remote2_commands;
mod remote2_manager;
mod remote_lifecycle;
mod scrcpy_resource;
mod wireless_adb;
mod wireless_commands;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use atv_optimizer_core::commands::{
    apps, devices, diagnostics, fire_os, health, input, launcher, license, loader, logcat,
    mac_address, optimize, reboot, recovery, screenshot, shell, snapshot, telemetry, tuning,
    tv_companion, wake, AppState, FreeDisableStatus,
};
use atv_optimizer_core::engine;
use atv_optimizer_core::engine::telemetry::AppKind;
use atv_optimizer_core::engine::telemetry_diag::{adb_diag, AdbSource};
use atv_optimizer_core::license::{parse_license, validate_license_key, Entitlement, LicenseInfo};
use atv_optimizer_core::telemetry::{
    install_panic_hook, load_cached_support_rules, spawn_support_refresh, Telemetry,
    TelemetryConfig,
};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};
use wireless_adb::WirelessAdb;
use wireless_commands::MobileState;

/// On-disk record of an activated license. Persisted to
/// `app_data_dir()/license.json` so Pro survives restarts.
#[derive(Debug, Serialize, Deserialize)]
struct LicenseFile {
    key: String,
    entitlement: Entitlement,
}

fn license_path(data_dir: &Path) -> PathBuf {
    data_dir.join("license.json")
}

fn persist_license(data_dir: &Path, file: &LicenseFile) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("create license dir: {e}"))?;
    let json = serde_json::to_string(file).map_err(|e| format!("serialize license: {e}"))?;
    let path = license_path(data_dir);
    write_replacing(&path, json.as_bytes()).map_err(|e| format!("persist license: {e}"))
}

/// Write through a temp file in the same folder, so a crash leaves the old
/// file or the new one, never a truncated mix.
pub(crate) fn write_replacing(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut temp, bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map(|_| ()).map_err(|e| e.error)
}

/// Read the persisted entitlement at startup. Returns `Free` when there is no
/// license file, it can't be read/parsed, or the stored key no longer
/// validates — so a tampered or stale file safely degrades to Free.
fn read_persisted_entitlement(data_dir: &Path) -> (Entitlement, Option<LicenseInfo>) {
    let path = license_path(data_dir);
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return (Entitlement::Free, None);
    };
    match serde_json::from_str::<LicenseFile>(&contents) {
        // The dev key validates in debug builds but carries no decodable info.
        Ok(file) if validate_license_key(&file.key) => {
            (Entitlement::Pro, parse_license(&file.key).ok())
        }
        Ok(_) => {
            tracing::warn!("license.json present but key no longer validates; treating as Free");
            (Entitlement::Free, None)
        }
        Err(e) => {
            tracing::warn!(error = %e, "failed to parse license.json; treating as Free");
            (Entitlement::Free, None)
        }
    }
}

/// `activate_license` — validate a key and, if valid, flip the live entitlement
/// to Pro and persist it. Returns the resulting entitlement.
#[tauri::command]
async fn activate_license(
    state: State<'_, AppState>,
    billing: State<'_, billing_commands::BillingCore>,
    key: String,
) -> Result<Entitlement, String> {
    // Google Play builds unlock Pro only through Play billing (Payments policy).
    if !billing.distribution().allows_license_keys() {
        return Err(
            "License keys aren't used in the Google Play version. Use Buy Pro or Restore purchases."
                .into(),
        );
    }
    let key = key.trim().to_string();
    // The verifier's error carries the user-facing reason (expired, bad
    // signature, malformed). The dev key is accepted by validate_license_key
    // in debug builds without decoding to a LicenseInfo.
    let info = match parse_license(&key) {
        Ok(info) => Some(info),
        Err(_) if validate_license_key(&key) => None,
        Err(e) => return Err(e.to_string()),
    };
    let file = LicenseFile {
        key,
        entitlement: Entitlement::Pro,
    };
    // Persist before changing live state. A storage failure must not leave the
    // current process in Pro while the next launch silently falls back to Free.
    persist_license(&state.data_dir, &file)?;
    state.set_license_info(info);
    billing.set_license_pro(true);
    billing_commands::sync_entitlement(&state, &billing);
    tracing::info!("license activated; entitlement set to Pro");
    Ok(state.entitlement())
}

/// `get_entitlement` — the current live entitlement, for the frontend to gate UI.
#[tauri::command]
async fn get_entitlement(state: State<'_, AppState>) -> Result<Entitlement, String> {
    Ok(state.entitlement())
}

/// `free_disable_status` — remaining and configured Free-tier trial disables.
#[tauri::command]
async fn free_disable_status(state: State<'_, AppState>) -> Result<FreeDisableStatus, String> {
    Ok(state.free_disable_status())
}

/// The last `lines` lines of the on-disk debug log. An absent log is not an
/// error — it is empty.
fn debug_log_tail(data_dir: &Path, lines: usize) -> Result<Vec<String>, String> {
    let path = data_dir.join("debug.log");
    match std::fs::read_to_string(&path) {
        Ok(contents) => Ok(diagnostics::tail_lines(&contents, lines)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("read debug log: {e}")),
    }
}

/// `read_debug_log` — return the last ~500 lines of the on-disk debug log for
/// the More screen. An absent log is not an error — returns an empty string.
#[tauri::command]
async fn read_debug_log(state: State<'_, AppState>) -> Result<String, String> {
    Ok(debug_log_tail(&state.data_dir, 500)?.join("\n"))
}

/// `collect_diagnostics` — the bug-report text the More screen copies to the
/// clipboard. Nothing is sent anywhere. The same narrow bundle desktop builds
/// (app and phone facts, one TV's identity, its Home apps, the Support ID),
/// with this app's own debug-log tail. No package inventory, no device logs.
#[tauri::command]
async fn collect_diagnostics(
    state: State<'_, AppState>,
    serial: Option<String>,
    public_report: Option<bool>,
) -> Result<String, String> {
    if public_report == Some(true) {
        // Build public reports from an allowlist. A raw log could hold a
        // previous TV's name or an identifier the active profile cannot scrub.
        return Ok(format!(
            "## ATV Optimizer diagnostics\n\n- App version: {}\n- OS: {} ({})\n- TV connection: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if serial.is_some() { "connected" } else { "disconnected" },
        ));
    }
    // An unreadable log costs the tail, never the report.
    let tail = debug_log_tail(&state.data_dir, diagnostics::LOG_TAIL_LINES)
        .unwrap_or_else(|e| vec![format!("({e})")]);
    Ok(diagnostics::collect_diagnostics_text(
        state.inner(),
        diagnostics::HostDiagnostics {
            app_version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            adb_path: Some("(not applicable: built-in wireless ADB client, no adb binary)"),
            log_tail: &tail,
        },
        serial.as_deref(),
    )
    .await)
}

/// Host-dev fallback when Tauri's app-scoped data dir is unavailable. On Android
/// `dirs::data_local_dir()` returns None (dirs-sys hard-codes a None home there),
/// so this is only used off-device where the current dir is writable.
fn default_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ATVOptimizer")
}

/// Install the tracing subscriber: logcat/stdout plus a plain-text
/// file layer at `data_dir/debug.log` that the More screen can surface. Called
/// once from `setup`, after the data dir is known.
fn init_logging(data_dir: &Path) {
    use tracing_subscriber::prelude::*;

    let _ = std::fs::create_dir_all(data_dir);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let file_appender = tracing_appender::rolling::never(data_dir, "debug.log");

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file_appender),
        )
        .try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_atv_adb::init())
        .plugin(tauri_plugin_atv_billing::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // On Android the dirs crate returns no writable location, so resolve
            // the app-scoped data dir through Tauri's path resolver (already
            // namespaced by the bundle identifier — no extra segment needed).
            // `app_data_dir()` failing here is fatal for logging/persistence, so
            // fall back to a dev-writable dir (logging isn't up yet, so this
            // pre-init failure can't be logged to file).
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| default_data_dir());
            init_logging(&data_dir);
            tracing::info!(data_dir = %data_dir.display(), "resolved data dir");
            // Before any transfer can start: interrupted pulls and backups
            // otherwise hold app-private space nothing lists or frees.
            if let Some(reclaimed) = file_commands::reclaim_at_startup(&data_dir) {
                if reclaimed != file_commands::Reclaimed::default() {
                    tracing::info!(?reclaimed, "removed interrupted transfers");
                }
            }
            // Sweep any abandoned installed-APK verification temp copies from a
            // previous crashed run so they cannot linger in app-private storage.
            let verify_staging = data_dir.join("sideload-staging");
            if let Ok(entries) = std::fs::read_dir(&verify_staging) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
            // Share copies a file into the cache; drop copies left from an earlier run.
            if let Ok(cache_dir) = app.path().app_cache_dir() {
                export_commands::prune_at_startup(&cache_dir);
                // Picked files staged for an upload or install that never finished.
                if let Some(removed) = import_commands::clean_at_startup(&cache_dir) {
                    if removed > 0 {
                        tracing::info!(removed, "removed staged imports");
                    }
                }
            }
            match scrcpy_resource::materialize(&data_dir) {
                Ok(path) => tracing::info!(path = %path.display(), "scrcpy server materialized"),
                Err(e) => tracing::warn!(error = %e, "scrcpy server materialization failed; remote input will use shell fallback"),
            }

            let app_lists = match loader::load_embedded_app_lists() {
                Ok(lists) => {
                    tracing::info!(total = lists.total(), "app lists loaded");
                    lists
                }
                Err(e) => {
                    tracing::error!(error = %e, "failed to load embedded app lists");
                    engine::AppListBundle::default()
                }
            };

            // Restore Pro if a valid license was persisted; default Free.
            let (entitlement, license_info) = read_persisted_entitlement(&data_dir);
            // Play is a second, independent source: a recently verified
            // purchase counts until the launch query below confirms or drops it.
            let billing = billing_commands::BillingCore::from_build(
                &app.config().identifier,
                billing_commands::read_cache(&data_dir),
                entitlement == Entitlement::Pro,
                chrono::Utc::now().timestamp_millis(),
            );
            let entitlement = billing.effective();
            tracing::info!(?entitlement, "startup entitlement");

            // Anonymous reports: a complete no-op unless this build was compiled
            // with ATVOPT_TELEMETRY_URL, and the user can turn them off in More.
            // A Google Play pre-launch / Firebase Test Lab device sends nothing at
            // all: its crawler never meets a TV and types at random.
            let mut telemetry_config =
                TelemetryConfig::for_build(AppKind::Mobile, env!("CARGO_PKG_VERSION"));
            if tauri_plugin_atv_adb::AdbExt::adb(app).is_test_lab() {
                tracing::info!("Firebase Test Lab device: anonymous reports are off");
                telemetry_config.base_url = None;
            }
            let telemetry = Telemetry::new(telemetry_config, &data_dir);
            install_panic_hook(telemetry.clone());
            // No adb binary or server on the phone: the in-process client.
            telemetry.set_adb_facts(adb_diag(AdbSource::Builtin, None, None));
            telemetry.start();

            let auth_reports = telemetry.clone();
            let wireless = Arc::new(
                WirelessAdb::new(data_dir.join("adb_key"))
                    .with_parallel_commands(atv_direct_adb::PARALLEL_COMMANDS)
                    .with_auth_diagnostics(data_dir.join("adb-auth-history.json"), move |auth| {
                        use atv_optimizer_core::engine::telemetry_diag::Diag;
                        let reason = auth.reason();
                        let once = auth.routine_key();
                        auth_reports.record_diagnostic(reason, None, once.as_deref(), Diag { auth: Some(auth), ..Default::default() });
                    }),
            );
            let remote2_manager = remote2_manager::Remote2Manager::new(data_dir.clone());
            let state = AppState::new(wireless.clone(), app_lists, data_dir)
                .with_known_names(loader::load_known_names())
                .with_entitlement(entitlement)
                .with_free_disable_limit(1)
                .with_telemetry(telemetry);
            state.set_license_info(
                license_info.filter(|_| billing.distribution().allows_license_keys()),
            );
            load_cached_support_rules(&state);
            app.manage(state);
            spawn_support_refresh(app.handle().clone());
            app.manage(MobileState { wireless });
            app.manage(remote2_manager);
            app.manage(remote_lifecycle::RemoteLifecycle::default());
            app.manage(export_commands::ExportGate::default());
            app.manage(import_commands::ImportStore::default());
            app.manage(bug_report_commands::PreparedBugReport::default());
            app.manage(app_review_commands::PreparedAppReview::default());
            app.manage(billing);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                billing_commands::refresh(&handle, true).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            wireless_commands::wireless_discover,
            wireless_commands::phone_network,
            wireless_commands::tv_runtime_info,
            wireless_commands::wireless_pair,
            wireless_commands::wireless_connect,
            wireless_commands::wireless_connect_self,
            wireless_commands::wireless_cancel_connect,
            wireless_commands::wireless_disconnect,
            wireless_commands::wireless_status,
            wireless_commands::remote_volume_keys,
            wireless_commands::find_remote,
            activate_license,
            get_entitlement,
            free_disable_status,
            billing_commands::billing_status,
            billing_commands::billing_refresh,
            billing_commands::billing_purchase,
            billing_commands::billing_tip,
            license::license_info,
            read_debug_log,
            collect_diagnostics,
            bug_report_commands::prepare_bug_report,
            bug_report_commands::redact_bug_note,
            bug_report_commands::send_bug_report,
            app_review_commands::prepare_app_review,
            app_review_commands::send_app_review,
            logcat::read_device_logs,
            shell::run_shell,
            devices::list_devices,
            devices::device_profile,
            devices::rename_device,
            mac_address::device_mac_address,
            wake::wake_device,
            health::health_report,
            health::media_report,
            health::resource_sample,
            health::network_check,
            health::crash_digest,
            health::app_list_for_device,
            health::report_all,
            launcher::list_launchers,
            launcher::current_launcher,
            launcher::channel_provider_disabled,
            launcher::set_default_launcher,
            launcher::disable_launcher,
            launcher::set_home_any,
            launcher::disable_stock_launcher,
            launcher::disable_setup_helper,
            launcher::fire_os_launcher_status,
            launcher::enable_fire_os_launcher,
            launcher::disable_fire_os_launcher,
            fire_os::open_app_details,
            fire_os::open_fire_os_setting,
            fire_os::list_fire_os_uninstallable_apps,
            apps::force_stop,
            apps::clear_app_data,
            screenshot::take_screenshot,
            screenshot::capture_screen_frame,
            apps::package_states,
            apps::list_other_packages,
            apps::user_installed_packages,
            apps::list_installed_packages,
            apps::app_memory_map,
            apps::app_storage_map,
            apps::app_apk_size,
            apps::app_usage_map,
            apps::safety_info,
            apps::process_safety_info,
            apps::trim_caches,
            apps::trim_memory,
            apps::list_disabled_system_updates,
            apps::reclaim_disabled_system_updates,
            apps::disable_package,
            apps::enable_package,
            apps::uninstall_package,
            apps::reinstall_existing,
            apps::set_app_permission,
            apps::app_permission_state,
            apps::set_app_op,
            apps::get_app_op,
            apps::app_background_state,
            apps::set_app_background_restriction,
            apps::boot_packages,
            apps::recent_background_packages,
            apps::open_play_store,
            input::remote_open,
            input::remote_close,
            input::send_text,
            input::send_key,
            input::open_settings,
            input::volume_route,
            input::open_volume_setup,
            input::list_launchable_apps,
            input::get_app_icon,
            input::launch_app,
            input::remote_warm,
            recovery::panic_recovery,
            reboot::reboot_device,
            optimize::prepare_optimize,
            optimize::apply_performance_settings,
            tuning::get_tweaks,
            tuning::write_setting,
            tuning::get_display_scaling,
            tuning::set_display_scaling,
            tuning::get_private_dns,
            tuning::set_private_dns,
            tuning::set_performance_tuning,
            snapshot::delete_snapshot,
            snapshot::snapshot_dir_path,
            snapshot::list_snapshots,
            snapshot::save_snapshot,
            snapshot::apply_snapshot,
            snapshot::preview_apply,
            snapshot::check_snapshot_drift,
            file_commands::list_remote_dir,
            file_commands::pull_file,
            file_commands::backup_apk,
            file_commands::restore_apk_backup,
            file_commands::list_backups,
            file_commands::delete_backup,
            file_commands::find_files,
            file_commands::delete_path,
            file_commands::list_storage_volumes,
            export_commands::export_file,
            import_commands::import_pick,
            import_commands::discard_import,
            import_commands::upload_conflicts,
            import_commands::upload_imported,
            import_commands::inspect_imported_apks,
            import_commands::install_imported_apks,
            import_commands::install_verified_launcher_apk,
            import_commands::install_companion_apk,
            tv_companion::companion_status,
            tv_companion::launch_companion_on_tv,
            telemetry::telemetry_settings,
            telemetry::set_telemetry_enabled,
            telemetry::dismiss_telemetry_notice,
            telemetry::telemetry_action,
            telemetry::telemetry_error,
            remote2_commands::remote2_discover,
            remote2_commands::remote2_list_saved,
            remote2_commands::remote2_pair_start,
            remote2_commands::remote2_pair_finish,
            remote2_commands::remote2_pair_cancel,
            remote2_commands::remote2_connect,
            remote2_commands::remote2_disconnect,
            remote2_commands::remote2_status,
            remote2_commands::remote2_send_key,
            remote2_commands::remote2_send_text,
            remote2_commands::remote2_launch_app,
            remote2_commands::remote2_rename,
            remote2_commands::remote2_forget,
            remote2_commands::remote2_verify_adb_link,
            remote2_commands::remote2_take_launch_target,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ATV Optimizer mobile application")
        .run(|app_handle, event| {
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::WindowEvent { event, .. } = event {
                remote_lifecycle::handle_window_event(app_handle, &event);
            }
            #[cfg(not(target_os = "android"))]
            let _ = (app_handle, event);
        });
}

#[cfg(test)]
mod license_tests {
    use super::{persist_license, read_persisted_entitlement, LicenseFile};
    use atv_optimizer_core::license::{Entitlement, TEST_LICENSE_KEY};

    #[test]
    fn persisted_valid_license_round_trips() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = LicenseFile {
            key: TEST_LICENSE_KEY.to_string(),
            entitlement: Entitlement::Pro,
        };
        persist_license(dir.path(), &file).expect("persist license");
        let (entitlement, info) = read_persisted_entitlement(dir.path());
        assert_eq!(entitlement, Entitlement::Pro);
        // Debug builds synthesize a LicenseInfo for the dev key (key_id 0).
        assert_eq!(info.map(|i| i.key_id), Some(0));
    }

    #[test]
    fn persistence_failure_is_reported() {
        let dir = tempfile::tempdir().expect("temp dir");
        let not_a_dir = dir.path().join("file");
        std::fs::write(&not_a_dir, "occupied").expect("write blocker");
        let file = LicenseFile {
            key: TEST_LICENSE_KEY.to_string(),
            entitlement: Entitlement::Pro,
        };
        assert!(persist_license(&not_a_dir, &file).is_err());
    }

    #[test]
    fn a_rewrite_replaces_the_file_and_leaves_no_temp() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("license.json");
        std::fs::write(&path, "old").unwrap();
        super::write_replacing(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
