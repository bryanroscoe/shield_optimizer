//! Snapshot save / load / apply-plan commands.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::State;

use crate::adb::{
    parse_checked_batch, parse_disabled_packages_output, parse_installed_packages_output,
    shell_batch, shell_checked_batch, split_batch,
};
use crate::engine::snapshot::{
    absent_catalog_packages, compute_apply_plan_with_roles, compute_snapshot_drift,
    filter_apply_plan, format_tv_update_context, is_tracked_setting, tracked_setting_keys,
    verified_hardware_id, ApplyPlanInputs, DriftCheckError, DriftCheckInputs, Snapshot,
    SnapshotApplyPlan, SnapshotDriftReport, SnapshotRestoreSelection, SCHEMA_VERSION,
};
use crate::engine::{home_keep_reason, is_valid_package_name, may_be_home_handler};
use crate::license::Feature;

use super::launcher::{
    parse_home_handler_packages, read_current_home, read_enabled_home_handlers,
    set_default_launcher_core, Progress, HOME_HANDLER_QUERY,
};
use super::loader::launchers;
use super::verification::Unconfirmed;
use super::{
    is_valid_setting_key, quote_shell_arg, AppState, LIST_DISABLED_PACKAGES, LIST_PACKAGES,
};

/// Read the device's current values for the tracked setting keys, keyed the
/// same way snapshots store them (`"<ns>.<key>"`). Used so apply-plans can
/// skip settings already at the target value. Every read must complete before
/// a missing value can be treated as absent.
async fn current_settings_map(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let keys = tracked_setting_keys();
    let commands = keys
        .iter()
        .map(|(ns, key)| format!("settings get {ns} {key}"))
        .collect::<Vec<_>>();
    let cmd = commands.iter().map(String::as_str).collect::<Vec<_>>();
    let mut map = std::collections::BTreeMap::new();
    let out = shell_checked_batch(adb, serial, &cmd)
        .await
        .map_err(|e| format!("read snapshot settings: {e}"))?;
    let required = (0..keys.len()).collect::<Vec<_>>();
    let sections = parse_checked_batch(&out.stdout, keys.len(), &required)?;
    for ((ns, key), value) in keys.iter().zip(sections) {
        if value != "null" {
            map.insert(format!("{ns}.{key}"), value);
        }
    }
    Ok(map)
}

/// What a restore plan reads from the device: the installed and disabled
/// package lists and the HOME handlers. Preview and apply need the same
/// reads, so they share one batched shell call (each separate call costs a
/// full RTT on mobile, where every call is serialized behind a single TCP
/// connection).
struct RestoreReads {
    installed: Vec<String>,
    disabled: Vec<String>,
    /// `None` when the HOME query failed or listed nothing (Android 8 has no
    /// `query-activities`); the plan then keeps every possible Home app on.
    home_handlers: Option<Vec<String>>,
}

async fn restore_reads(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<RestoreReads, String> {
    let cmd = [LIST_PACKAGES, LIST_DISABLED_PACKAGES, HOME_HANDLER_QUERY];
    let out = shell_checked_batch(adb, serial, &cmd)
        .await
        .map_err(|e| format!("pm list packages: {e}"))?;
    let sections = parse_checked_batch(&out.stdout, 3, &[0, 1])?;
    let installed = parse_installed_packages_output(&sections[0]);
    // An empty installed list is not a usable input for an apply plan.
    if installed.is_empty() {
        return Err("pm list packages: no packages reported".to_string());
    }
    let disabled = parse_disabled_packages_output(&sections[1]);
    let home_handlers = Some(parse_home_handler_packages(&sections[2])).filter(|h| !h.is_empty());
    Ok(RestoreReads {
        installed,
        disabled,
        home_handlers,
    })
}

/// The installed and disabled packages a snapshot records from. A failed
/// read must fail the save: a "nothing disabled" snapshot is one the
/// Launcher's "Save snapshot first" would trust as a way back, and a "nothing
/// installed" one would record every catalog app as absent.
struct SavedPackageLists {
    installed: Vec<String>,
    disabled: Vec<String>,
}

async fn read_saved_package_lists(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<SavedPackageLists, String> {
    let out = shell_checked_batch(adb, serial, &[LIST_PACKAGES, LIST_DISABLED_PACKAGES])
        .await
        .map_err(|e| format!("pm list packages: {e}"))?;
    let sections = parse_checked_batch(&out.stdout, 2, &[0, 1])
        .map_err(|e| format!("pm list packages: {e}"))?;
    let installed = parse_installed_packages_output(&sections[0]);
    if installed.is_empty() {
        return Err("pm list packages: no packages reported".to_string());
    }
    Ok(SavedPackageLists {
        installed,
        disabled: parse_disabled_packages_output(&sections[1]),
    })
}

/// Read and parse a snapshot, confined to the snapshot directory: the
/// frontend hands us paths and we should not blindly read arbitrary
/// locations.
async fn read_confined_snapshot(
    snapshot_dir: &Path,
    snapshot_path: &str,
) -> Result<Snapshot, String> {
    let canonical_path = tokio::fs::canonicalize(PathBuf::from(snapshot_path))
        .await
        .map_err(|e| format!("snapshot path: {e}"))?;
    let canonical_dir = tokio::fs::canonicalize(snapshot_dir)
        .await
        .map_err(|e| format!("snapshot dir: {e}"))?;
    if !canonical_path.starts_with(&canonical_dir) {
        return Err(format!(
            "snapshot path is outside the configured snapshot directory ({})",
            canonical_dir.display()
        ));
    }
    let contents = tokio::fs::read_to_string(&canonical_path)
        .await
        .map_err(|e| format!("read snapshot: {e}"))?;
    Snapshot::from_json(&contents).map_err(|e| format!("parse snapshot: {e}"))
}

/// Read the device and plan `snap` against it. Preview and apply share it,
/// so the preview shows what apply runs. Also returns the HOME handlers it
/// read, which tell apply which packages are Home apps.
/// What [`plan_for`] read besides the plan, for apply to reuse.
struct PlanReads {
    home_handlers: Option<Vec<String>>,
    /// Read only when the plan still disables something; unknown otherwise.
    roles: crate::engine::ActiveRoles,
    /// True when the target TV positively reported Fire OS (either `AFT*` model
    /// or `com.amazon.tv.launcher` installed). Snapshots never run Android's
    /// HOME switch ladder on Fire OS or touch accessibility settings.
    is_fire_os: bool,
}

async fn plan_for(
    state: &AppState,
    serial: &str,
    snap: &Snapshot,
) -> Result<(SnapshotApplyPlan, PlanReads), String> {
    let adb = state.adb_snapshot().await;
    let reads = restore_reads(adb.as_ref(), serial).await?;
    // This TV's type alone: another connected TV's failed read must not
    // block or change this plan.
    let props = crate::commands::devices::harvest_properties(adb.as_ref(), serial).await?;
    let device_type = crate::engine::detect_device_type(&props);
    let is_fire_os =
        crate::engine::fire_os_evidence(Some(&props), Some(reads.installed.as_slice()))
            == crate::engine::FireOsEvidence::FireOs;
    let current_settings = current_settings_map(adb.as_ref(), serial).await?;
    let current_launcher = read_current_home(adb.as_ref(), serial)
        .await
        .ok()
        .and_then(|r| r.package);
    let catalog = state.app_lists.for_device(device_type);
    let inputs = ApplyPlanInputs {
        target_device_type: device_type,
        currently_installed: &reads.installed,
        currently_disabled: &reads.disabled,
        current_settings: &current_settings,
        current_launcher: current_launcher.as_deref(),
        home_handlers: reads.home_handlers.as_deref(),
        launchers: launchers(),
        catalog: &catalog,
        target_is_fire_os: is_fire_os,
    };
    let no_roles = crate::engine::ActiveRoles::default();
    let plan = compute_apply_plan_with_roles(snap, &inputs, &no_roles);
    // Only a package disable, or the setup helper that follows a stock
    // launcher's, can reach a role holder, so a plan with no package to turn
    // off skips the read. With one, the roles are read and the plan is made
    // again from them, so Home planning sees role holders staying on. Apply
    // plans again, so it reads the roles afresh.
    let (plan, roles) = if plan.packages_to_disable.is_empty() && plan.packages_kept.is_empty() {
        (plan, no_roles)
    } else {
        let roles = super::apps::read_active_roles(adb.as_ref(), serial).await;
        (compute_apply_plan_with_roles(snap, &inputs, &roles), roles)
    };
    Ok((
        plan,
        PlanReads {
            home_handlers: reads.home_handlers,
            roles,
            is_fire_os,
        },
    ))
}

#[derive(Debug, Serialize)]
pub struct SnapshotFile {
    pub path: String,
    pub filename: String,
    pub saved_at: String,
    /// User-given snapshot name (schema v2+); None for older snapshots.
    pub label: Option<String>,
    pub device_name: String,
    pub device_serial: String,
    /// Verified hardware identity (`ro.serialno`) recorded when saved, or `None`.
    pub hardware_id: Option<String>,
    pub device_type: crate::engine::DeviceType,
    pub disabled_count: usize,
    pub settings_count: usize,
    pub launcher: Option<String>,
}

/// `delete_snapshot` — remove a snapshot file from disk. Path is confined to
/// the configured snapshot directory; anything outside is rejected.
#[tauri::command]
pub async fn delete_snapshot(
    state: State<'_, AppState>,
    snapshot_path: String,
) -> Result<(), String> {
    state.require_pro(Feature::Snapshot)?;
    delete_snapshot_file(&state.snapshot_dir, Path::new(&snapshot_path)).await
}

async fn delete_snapshot_file(snapshot_dir: &Path, snapshot_path: &Path) -> Result<(), String> {
    let canonical_path = tokio::fs::canonicalize(snapshot_path)
        .await
        .map_err(|e| format!("snapshot path: {e}"))?;
    let canonical_dir = tokio::fs::canonicalize(snapshot_dir)
        .await
        .map_err(|e| format!("snapshot dir: {e}"))?;
    if !canonical_path.starts_with(&canonical_dir) {
        return Err("snapshot path is outside the snapshot directory".into());
    }
    let metadata = tokio::fs::symlink_metadata(snapshot_path)
        .await
        .map_err(|e| format!("snapshot file: {e}"))?;
    // Deleting a link's resolved target would remove a different file than the
    // entry the user picked. Snapshots are regular JSON files, never links.
    if !metadata.is_file() || canonical_path.extension().and_then(|e| e.to_str()) != Some("json") {
        return Err("snapshot must be a regular JSON file".into());
    }
    tokio::fs::remove_file(&canonical_path)
        .await
        .map_err(|e| format!("delete: {e}"))
}

/// `snapshot_dir_path` — where snapshots are saved on this machine. The UI
/// uses this to surface the path and to feed it into the OS file picker.
///
/// Creates the directory if it doesn't exist yet so the "Open folder" / reveal
/// action works even before the first snapshot is saved. Best-effort: a failure
/// to create still returns the path (the reveal will simply error in the UI).
#[tauri::command]
pub async fn snapshot_dir_path(state: State<'_, AppState>) -> Result<String, String> {
    state.require_pro(Feature::Snapshot)?;
    let _ = tokio::fs::create_dir_all(&state.snapshot_dir).await;
    Ok(state.snapshot_dir.display().to_string())
}

/// `list_snapshots` — return saved snapshots in `snapshot_dir`, newest first.
#[tauri::command]
pub async fn list_snapshots(state: State<'_, AppState>) -> Result<Vec<SnapshotFile>, String> {
    state.require_pro(Feature::Snapshot)?;
    let dir = state.snapshot_dir.clone();
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut out = Vec::new();
    let mut entries = tokio::fs::read_dir(&dir)
        .await
        .map_err(|e| format!("read_dir: {e}"))?;
    while let Some(entry) = entries.next_entry().await.transpose() {
        let entry = entry.map_err(|e| format!("read_dir entry: {e}"))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        // The listing has no row shape for a broken file, so it is logged
        // rather than shown; it stays on disk for the user to inspect.
        let contents = match tokio::fs::read_to_string(&path).await {
            Ok(contents) => contents,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "snapshot list: unreadable file");
                continue;
            }
        };
        let snap = match Snapshot::from_json(&contents) {
            Ok(snap) => snap,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "snapshot list: unparseable file");
                continue;
            }
        };
        let filename = path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("")
            .to_string();
        out.push(SnapshotFile {
            path: path.display().to_string(),
            filename,
            saved_at: snap.saved_at,
            label: snap.label,
            device_name: snap.device_name,
            device_serial: snap.device_serial,
            hardware_id: snap.hardware_id,
            device_type: snap.device_type,
            disabled_count: snap.disabled_packages.len(),
            settings_count: snap.settings.len() + snap.absent_settings.len(),
            launcher: snap.current_launcher,
        });
    }
    // Sort newest first by saved_at (ISO-8601 sorts lexicographically).
    out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
    Ok(out)
}

/// `save_snapshot` — capture current device state to a JSON file.
#[tauri::command]
pub async fn save_snapshot(
    state: State<'_, AppState>,
    serial: String,
    device_name: String,
    label: Option<String>,
) -> Result<SnapshotFile, String> {
    state.require_pro(Feature::Snapshot)?;
    save_snapshot_impl(state.inner(), serial, device_name, label).await
}

async fn save_snapshot_impl(
    state: &AppState,
    serial: String,
    device_name: String,
    label: Option<String>,
) -> Result<SnapshotFile, String> {
    // Empty/whitespace label is treated as "no label".
    let label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let adb = state.adb_snapshot().await;

    // Pull all the inputs the engine needs.
    let lists = read_saved_package_lists(adb.as_ref(), &serial).await?;

    // Current launcher: the HOME role holder, not a setup helper the
    // resolver ranks higher (#122).
    let current_launcher = crate::commands::launcher::read_current_home(adb.as_ref(), &serial)
        .await?
        .package;

    let settings = current_settings_map(adb.as_ref(), &serial).await?;
    let absent_settings = tracked_setting_keys()
        .iter()
        .map(|(ns, key)| format!("{ns}.{key}"))
        .filter(|key| !settings.contains_key(key))
        .collect();

    // A failed read fails the save: a snapshot recorded as Unknown would
    // warn on every restore to the TV it came from, and its absent apps
    // would come from the wrong catalog. Also captures verified ro.serialno
    // so drift checks can match on hardware identity and never IP address.
    let props = crate::commands::devices::harvest_properties(adb.as_ref(), &serial).await?;
    let device_type = crate::engine::detect_device_type(&props);
    let hardware_id = verified_hardware_id(&props.serial_number).map(str::to_string);

    // Android version (prefer harvested prop; fall back to direct getprop).
    let android_version = if !props.android_release.trim().is_empty() {
        props.android_release.trim().to_string()
    } else {
        let ver_out = adb
            .shell(&serial, "getprop ro.build.version.release")
            .await
            .map_err(|e| format!("getprop: {e}"))?;
        ver_out.stdout.trim().to_string()
    };
    let absent_packages =
        absent_catalog_packages(&state.app_lists.for_device(device_type), &lists.installed);

    let saved_at = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let snap = Snapshot {
        schema_version: SCHEMA_VERSION,
        saved_at: saved_at.clone(),
        label: label.clone(),
        device_name: device_name.clone(),
        device_serial: serial.clone(),
        hardware_id: hardware_id.clone(),
        device_type,
        android_version,
        disabled_packages: lists.disabled,
        current_launcher,
        settings,
        absent_settings,
        absent_packages,
    };

    // Write to disk.
    let dir = state.snapshot_dir.clone();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("create snapshot dir: {e}"))?;

    // Filename stem prefers the user's label, falling back to the device name.
    let stem_source = label.as_deref().unwrap_or(&device_name);
    let safe_name: String = stem_source
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let stem = format!("{safe_name}_{stamp}");

    let json = snap
        .to_json()
        .map_err(|e| format!("serialize snapshot: {e}"))?;
    // Staged and published without replacing anything: two saves with the
    // same label in the same second each keep their file, and a failed write
    // never leaves a truncated snapshot behind.
    let path = tokio::task::spawn_blocking(move || {
        super::screenshot::publish_new_file(
            &dir,
            &stem,
            "json",
            "snapshot",
            "Could not reserve a snapshot filename. Earlier snapshots were preserved; save again.",
            |file| std::io::Write::write_all(file, json.as_bytes()),
        )
    })
    .await
    .map_err(|e| format!("save snapshot task: {e}"))??;
    let filename = path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("")
        .to_string();

    Ok(SnapshotFile {
        path: path.display().to_string(),
        filename,
        saved_at: snap.saved_at,
        label: snap.label,
        device_name: snap.device_name,
        device_serial: snap.device_serial,
        hardware_id: snap.hardware_id,
        device_type: snap.device_type,
        disabled_count: snap.disabled_packages.len(),
        settings_count: snap.settings.len() + snap.absent_settings.len(),
        launcher: snap.current_launcher,
    })
}

/// `preview_apply` — compute the plan for applying `snapshot_path` to `serial`
/// without executing it. Lets the UI show the user exactly what would happen
/// before they confirm.
#[tauri::command]
pub async fn preview_apply(
    state: State<'_, AppState>,
    serial: String,
    snapshot_path: String,
) -> Result<SnapshotApplyPlan, String> {
    state.require_pro(Feature::Snapshot)?;
    preview_apply_impl(state.inner(), &serial, &snapshot_path).await
}

async fn preview_apply_impl(
    state: &AppState,
    serial: &str,
    snapshot_path: &str,
) -> Result<SnapshotApplyPlan, String> {
    let snap = read_confined_snapshot(&state.snapshot_dir, snapshot_path).await?;
    Ok(plan_for(state, serial, &snap).await?.0)
}

/// `check_snapshot_drift` — compare a saved snapshot against the connected TV
/// to detect re-enabled apps, reverted settings, or Home app changes after an
/// update. Strictly requires matching verified hardware IDs (`ro.serialno`);
/// never falls back to IP addresses.
#[tauri::command]
pub async fn check_snapshot_drift(
    state: State<'_, AppState>,
    serial: String,
    snapshot_path: String,
) -> Result<SnapshotDriftReport, String> {
    state.require_pro(Feature::Snapshot)?;
    check_snapshot_drift_impl(state.inner(), &serial, &snapshot_path).await
}

async fn check_snapshot_drift_impl(
    state: &AppState,
    serial: &str,
    snapshot_path: &str,
) -> Result<SnapshotDriftReport, String> {
    let snap = read_confined_snapshot(&state.snapshot_dir, snapshot_path).await?;
    let adb = state.adb_snapshot().await;
    let props = crate::commands::devices::harvest_properties(adb.as_ref(), serial).await?;

    // Validate verified hardware ID before running package/settings reads.
    let snap_hw = snap
        .hardware_id
        .as_deref()
        .and_then(verified_hardware_id)
        .ok_or_else(|| DriftCheckError::SnapshotMissingHardwareId.to_string())?;
    let dev_hw = verified_hardware_id(&props.serial_number)
        .ok_or_else(|| DriftCheckError::DeviceMissingHardwareId.to_string())?;
    if snap_hw != dev_hw {
        return Err(DriftCheckError::HardwareIdMismatch.to_string());
    }

    let reads = restore_reads(adb.as_ref(), serial).await?;
    let device_type = crate::engine::detect_device_type(&props);
    let is_fire_os =
        crate::engine::fire_os_evidence(Some(&props), Some(reads.installed.as_slice()))
            == crate::engine::FireOsEvidence::FireOs;
    let current_settings = current_settings_map(adb.as_ref(), serial).await?;
    let current_launcher = if !is_fire_os && snap.current_launcher.is_some() {
        read_current_home(adb.as_ref(), serial)
            .await
            .map_err(|e| format!("Couldn't verify the TV's current Home app: {e}"))?
            .package
    } else {
        None
    };

    // Best-effort TV update context (build timestamp / security patch).
    let (build_date_utc, security_patch) = match shell_batch(
        adb.as_ref(),
        serial,
        &[
            "getprop ro.build.date.utc",
            "getprop ro.build.version.security_patch",
        ],
    )
    .await
    {
        Ok(out) => {
            let parts = split_batch(&out.stdout, 2);
            (
                parts.first().cloned().filter(|s| !s.trim().is_empty()),
                parts.get(1).cloned().filter(|s| !s.trim().is_empty()),
            )
        }
        Err(_) => (None, None),
    };

    let catalog = state.app_lists.for_device(device_type);
    let device_name = props
        .friendly_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let m = props.model.trim();
            if m.is_empty() {
                None
            } else {
                Some(m)
            }
        })
        .unwrap_or(snap.device_name.as_str());
    let update_context = format_tv_update_context(
        build_date_utc.as_deref(),
        security_patch.as_deref(),
        &snap.android_version,
        &props.android_release,
    );

    compute_snapshot_drift(
        &snap,
        &DriftCheckInputs {
            device_name,
            connected_hardware_id: Some(dev_hw),
            android_version: &props.android_release,
            update_context,
            currently_disabled: &reads.disabled,
            currently_installed: &reads.installed,
            current_settings: &current_settings,
            current_launcher: current_launcher.as_deref(),
            catalog: &catalog,
            launchers: launchers(),
            target_is_fire_os: is_fire_os,
        },
    )
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct ApplyResult {
    pub packages_disabled: Vec<String>,
    /// Informational skips, separate from failed actions. Taken from the
    /// executed plan so the result remains accurate after the preview closes.
    pub packages_absent_skipped: Vec<String>,
    pub packages_failed: Vec<String>,
    pub launcher_set: bool,
    pub launcher_message: Option<String>,
    pub settings_written: Vec<String>,
    pub settings_deleted: Vec<String>,
    pub settings_failed: Vec<String>,
    pub summary: String,
}

/// What `disable_from_plan` needs to keep the TV's Home screen.
struct HomeGuard<'a> {
    /// The HOME handlers the plan read, which mark the packages that need a
    /// fresh check before they go.
    handlers: Option<&'a [String]>,
    current_home: Option<&'a str>,
    /// Packages the plan already kept on, for Home or protection.
    kept: Vec<String>,
}

#[derive(Default)]
struct DisableOutcome {
    disabled: Vec<String>,
    /// Display entries: `pkg` or `pkg (reason)`.
    failed: Vec<String>,
    /// Home apps left on at run time.
    kept: Vec<String>,
    /// For each disabled stock launcher with a paired setup helper, the Home
    /// apps read just before it went off.
    inventories: Vec<(String, Vec<String>)>,
    /// Disables Android accepted whose result could not be read back. Listed
    /// as failed, but they may have landed.
    unconfirmed: Vec<String>,
}

/// Execute the disable portion of an apply-plan, in the plan's order.
///
/// Every package that may be a Home app is checked against a fresh read of
/// the Home apps right before it goes: the plan's read is moments old, and a
/// restore must never leave the TV without a Home screen. An unreadable list
/// keeps it on, like the only Home app.
async fn disable_from_plan(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    packages_to_disable: &[String],
    home: HomeGuard<'_>,
    roles: &crate::engine::ActiveRoles,
) -> DisableOutcome {
    let catalog = launchers();
    let mut kept_names = home.kept;
    let mut out = DisableOutcome::default();
    for pkg in packages_to_disable {
        if !is_valid_package_name(pkg) {
            out.failed
                .push(format!("{pkg:?} (invalid package name in snapshot)"));
            continue;
        }
        // The plan already holds these back; this is the last check before
        // the write.
        if let Some(reason) = crate::engine::removal_refusal_reason(pkg, roles) {
            out.failed.push(format!("{pkg} (protected: {reason})"));
            // It stays on, so a setup helper paired with it stays too.
            kept_names.push(pkg.clone());
            continue;
        }
        let mut inventory = None;
        if may_be_home_handler(pkg, home.handlers, home.current_home, catalog) {
            let handlers = read_enabled_home_handlers(adb, serial).await;
            if let Some(reason) = home_keep_reason(
                pkg,
                handlers.as_deref(),
                home.current_home,
                &kept_names,
                catalog,
            ) {
                out.failed.push(format!("{pkg} (kept: {})", reason.label()));
                kept_names.push(pkg.clone());
                out.kept.push(pkg.clone());
                continue;
            }
            inventory = handlers;
        }
        let cmd = format!("pm disable-user --user 0 {pkg}");
        match adb.shell(serial, &cmd).await {
            Ok(result) if super::verification::succeeded(&result) => {
                // A clean write is not proof: read the state back for user 0.
                match super::verification::verify_package(adb, serial, pkg, false).await {
                    Ok(()) => out.disabled.push(pkg.clone()),
                    Err(Unconfirmed::Differs) => {
                        out.failed
                            .push(format!("{pkg} ({})", Unconfirmed::Differs.message()));
                        continue;
                    }
                    // It may have gone off. Not claimed, but the Home
                    // follow-ups below still run as if it had.
                    Err(Unconfirmed::Unreadable) => {
                        out.failed
                            .push(format!("{pkg} ({})", Unconfirmed::Unreadable.message()));
                        out.unconfirmed.push(pkg.clone());
                    }
                }
                if let Some(inventory) = inventory {
                    if !catalog.disable_with_for(pkg).is_empty() {
                        out.inventories.push((pkg.clone(), inventory));
                    }
                }
            }
            _ => out.failed.push(pkg.clone()),
        }
    }
    out
}

/// Name each paired helper that stayed on in the result. Older snapshots
/// list stock alone, so the helper may not be in the plan: name it here
/// rather than imply it went off with stock.
fn report_held_helpers(
    held: &[crate::commands::launcher::HeldHelper],
    packages_failed: &mut Vec<String>,
    kept: &mut Vec<String>,
) {
    for helper in held {
        let prefix = format!("{} (", helper.package);
        if packages_failed.iter().any(|f| f.starts_with(&prefix)) {
            continue;
        }
        if helper.protected {
            packages_failed.push(format!("{} (protected: {})", helper.package, helper.reason));
        } else {
            packages_failed.push(format!(
                "{} (kept: {})",
                helper.package,
                crate::engine::HomeKeepReason::OnlyHomeApp.label()
            ));
            kept.push(helper.package.clone());
        }
    }
}

/// A later, more specific result for an unconfirmed disable replaces its
/// "could not be read back" entry rather than listing the package twice.
fn drop_unconfirmed_entry(failed: &mut Vec<String>, unconfirmed: &[String], pkg: &str) {
    if unconfirmed.iter().any(|p| p == pkg) {
        let entry = format!("{pkg} ({})", Unconfirmed::Unreadable.message());
        failed.retain(|f| f != &entry);
    }
}

/// Set Home for a restore. No stock takeover here: a snapshot that had stock
/// disabled carries that in its disabled-packages list. The plan only names
/// an installed, enabled launcher, so the setter's own setup-helper restore
/// is skipped: a restore never re-enables anything.
async fn switch_launcher(state: &AppState, serial: &str, launcher: &str) -> (bool, Option<String>) {
    match set_default_launcher_core(state, serial, launcher, false, &Progress::Silent).await {
        Ok(r) if r.ok => (
            true,
            Some(format!("{launcher} via {}", r.strategy.unwrap_or_default())),
        ),
        Ok(r) => (false, r.last_error),
        Err(e) => (false, Some(e)),
    }
}

/// `apply_snapshot` — actually run the previewed plan against the device.
/// Honors commitment #7 (reversibility): only `pm disable-user` writes,
/// never re-enables a currently-enabled package the snapshot didn't list.
#[tauri::command]
pub async fn apply_snapshot(
    state: State<'_, AppState>,
    serial: String,
    snapshot_path: String,
    selection: Option<SnapshotRestoreSelection>,
) -> Result<ApplyResult, String> {
    state.require_pro(Feature::Snapshot)?;
    apply_snapshot_path_impl(state.inner(), &serial, &snapshot_path, selection.as_ref()).await
}

async fn apply_snapshot_path_impl(
    state: &AppState,
    serial: &str,
    snapshot_path: &str,
    selection: Option<&SnapshotRestoreSelection>,
) -> Result<ApplyResult, String> {
    let snap = read_confined_snapshot(&state.snapshot_dir, snapshot_path).await?;
    apply_snapshot_with_selection_impl(state, serial, &snap, selection).await
}

#[cfg(test)]
async fn apply_snapshot_impl(
    state: &AppState,
    serial: &str,
    snap: &Snapshot,
) -> Result<ApplyResult, String> {
    apply_snapshot_with_selection_impl(state, serial, snap, None).await
}

async fn apply_snapshot_with_selection_impl(
    state: &AppState,
    serial: &str,
    snap: &Snapshot,
    selection: Option<&SnapshotRestoreSelection>,
) -> Result<ApplyResult, String> {
    let (full_plan, reads) = plan_for(state, serial, snap).await?;
    let catalog = launchers();
    let user_skipped_pkgs: std::collections::HashSet<String> = match selection {
        Some(sel) => {
            let selected: std::collections::HashSet<&str> =
                sel.packages_to_disable.iter().map(String::as_str).collect();
            full_plan
                .packages_to_disable
                .iter()
                .filter(|pkg| !selected.contains(pkg.as_str()))
                .cloned()
                .collect()
        }
        None => std::collections::HashSet::new(),
    };
    let plan = match selection {
        Some(sel) => filter_apply_plan(
            &full_plan,
            sel,
            &reads.roles,
            reads.home_handlers.as_deref(),
            catalog,
        ),
        None => full_plan,
    };
    let adb = state.adb_snapshot().await;

    // 1. Home first, while nothing is disabled yet. `None` skips the whole
    // switch ladder. Fire OS keeps Amazon's launcher as HOME and uses an
    // explicitly consented accessibility service instead, so snapshot restore
    // skips ordinary HOME switching on confirmed Fire OS targets.
    let mut launcher_set = false;
    let mut launcher_message = None;
    if let Some(launcher) = &plan.launcher_skipped_fire_os {
        launcher_message = Some(format!(
            "Skipped Home switch to {launcher} on Fire OS — accessibility launcher settings aren't \
             stored in snapshots; turn your launcher on in Launcher."
        ));
    } else if let Some(launcher) = &plan.launcher_to_set {
        (launcher_set, launcher_message) = switch_launcher(state, serial, launcher).await;
    } else if let Some(launcher) = &plan.launcher_disabled {
        launcher_message = Some(format!(
            "{launcher} is disabled; re-enable it first, then restore"
        ));
    } else if let Some(launcher) = &plan.launcher_not_installed {
        launcher_message = Some(format!("{launcher} isn't installed; skipped"));
    }

    // 2. Disable packages from the plan (additive only — never re-enable).
    let mut packages_failed: Vec<String> = plan
        .packages_kept
        .iter()
        .map(|k| format!("{} (kept: {})", k.package, k.reason))
        .chain(
            plan.packages_protected
                .iter()
                .map(|p| format!("{} (protected: {})", p.package, p.reason)),
        )
        .collect();
    let mut kept: Vec<String> = plan
        .packages_kept
        .iter()
        .map(|k| k.package.clone())
        .collect();
    // The plan's one role read serves the whole run: nothing this disables
    // holds a role, so the roles stay put.
    let roles = &reads.roles;
    let outcome = disable_from_plan(
        adb.as_ref(),
        serial,
        &plan.packages_to_disable,
        HomeGuard {
            handlers: reads.home_handlers.as_deref(),
            current_home: plan.current_launcher.as_deref(),
            kept: kept
                .iter()
                .cloned()
                .chain(plan.packages_protected.iter().map(|p| p.package.clone()))
                .collect(),
        },
        roles,
    )
    .await;
    let mut packages_disabled = outcome.disabled;
    packages_failed.extend(outcome.failed);
    kept.extend(outcome.kept);

    // An enabled stock launcher overrides the polite setters (Shield, Google
    // TV), so with it now off they can finish the switch.
    if !reads.is_fire_os {
        if let Some(launcher) = &plan.launcher_to_set {
            let stock_may_be_off = packages_disabled
                .iter()
                .chain(&outcome.unconfirmed)
                .any(|p| catalog.is_stock(p));
            if !launcher_set && stock_may_be_off {
                (launcher_set, launcher_message) = switch_launcher(state, serial, launcher).await;
            }
        }
    }

    // 3. Settle each disabled stock launcher's setup helper (Google TV's
    // Setup Wraith) now that Home is where the snapshot wants it (#159).
    // Snapshots from older app versions list stock without its helper.
    let mut helper_notes: Vec<String> = Vec::new();
    for (stock, inventory) in &outcome.inventories {
        let mut diagnostics = Vec::new();
        // An unverified stock disable stays unverified in the helper note:
        // another launcher can hold Home with stock still on.
        let stock_state = if outcome.unconfirmed.contains(stock) {
            format!("{stock} may be disabled (it couldn't be read back)")
        } else {
            format!("{stock} is disabled")
        };
        use crate::commands::launcher::PairedHelperOutcome as Outcome;
        match crate::commands::launcher::settle_paired_helpers_after_stock_disable_excluding(
            adb.as_ref(),
            serial,
            stock,
            Some(inventory),
            roles,
            &user_skipped_pkgs,
            &mut diagnostics,
        )
        .await
        {
            Outcome::Untouched | Outcome::Disabled { .. } => {}
            // Older snapshots list stock alone, so the helper may not be in
            // the plan: name it here rather than imply it went off with stock.
            Outcome::Held { held } => {
                report_held_helpers(&held, &mut packages_failed, &mut kept);
                helper_notes.push(format!(
                    "{stock_state}, but {}",
                    crate::commands::launcher::held_helpers_note(&held)
                ));
            }
            Outcome::RolledBack { reason } => {
                packages_disabled.retain(|p| p != stock);
                drop_unconfirmed_entry(&mut packages_failed, &outcome.unconfirmed, stock);
                packages_failed.push(format!("{stock} (setup helper: {reason})"));
            }
            Outcome::LeftOn { protected } => {
                let helper_also_off = catalog
                    .disable_with_for(stock)
                    .iter()
                    .any(|h| packages_disabled.contains(h));
                if helper_also_off {
                    // The snapshot turned the helper off too, and no other
                    // launcher took Home: the TV may have no Home screen.
                    // Bring stock back rather than report the opposite state.
                    let restore = adb.shell(serial, &format!("pm enable {stock}")).await;
                    let restored = matches!(&restore, Ok(out) if out.success() && !out.shell_reported_failure());
                    packages_disabled.retain(|p| p != stock);
                    drop_unconfirmed_entry(&mut packages_failed, &outcome.unconfirmed, stock);
                    packages_failed.push(if restored {
                        format!("{stock} (re-enabled: no other launcher took Home)")
                    } else {
                        format!("{stock} (no other launcher took Home and re-enabling it failed; use Emergency recovery)")
                    });
                } else {
                    report_held_helpers(&protected, &mut packages_failed, &mut kept);
                    helper_notes.push(format!(
                        "{stock_state}, but {}",
                        crate::commands::launcher::left_on_note(&protected)
                    ));
                }
            }
        }
        tracing::info!(serial = %serial, stock = %stock, diagnostics = ?diagnostics, "snapshot: paired helper");
    }

    let (settings_written, settings_deleted, settings_failed) =
        apply_settings_from_plan(adb.as_ref(), serial, &plan).await;

    let mut summary = format!(
        "Disabled {} apps ({} failed). Launcher: {}. {} settings updated, {} reset ({} failed).",
        packages_disabled.len(),
        real_failures(&packages_failed, &kept),
        launcher_outcome(&plan, launcher_set),
        settings_written.len(),
        settings_deleted.len(),
        settings_failed.len()
    );
    if !plan.packages_absent_skipped.is_empty() {
        summary.push_str(&format!(
            " Left {} {} recorded as absent unchanged (this TV's hardware ID isn't verified against the snapshot).",
            plan.packages_absent_skipped.len(),
            if plan.packages_absent_skipped.len() == 1 {
                "app"
            } else {
                "apps"
            }
        ));
    }
    if !plan.packages_protected.is_empty() {
        summary.push_str(&format!(
            " Left {} protected {} on.",
            plan.packages_protected.len(),
            if plan.packages_protected.len() == 1 {
                "app"
            } else {
                "apps"
            }
        ));
    }
    if !kept.is_empty() {
        summary.push_str(&format!(
            " Kept on so the TV keeps a Home screen: {}.",
            kept.join(", ")
        ));
    }
    for note in &helper_notes {
        summary.push(' ');
        summary.push_str(note);
    }

    Ok(ApplyResult {
        packages_disabled,
        packages_absent_skipped: plan.packages_absent_skipped,
        packages_failed,
        launcher_set,
        launcher_message,
        settings_written,
        settings_deleted,
        settings_failed,
        summary,
    })
}

/// Packages kept on for Home ride in `packages_failed` as `pkg (kept: …)`,
/// and protected ones as `pkg (protected: …)`, so every client lists them
/// with the reason. Neither is a failure: the preview named both.
fn real_failures(packages_failed: &[String], kept: &[String]) -> usize {
    packages_failed
        .iter()
        .filter(|entry| {
            !entry.contains(" (protected: ")
                && !kept
                    .iter()
                    .any(|pkg| entry.starts_with(&format!("{pkg} (kept: ")))
        })
        .count()
}

/// The launcher half of the restore summary: set, skipped with the reason,
/// failed, or unchanged when the snapshot named no Home app or Home already
/// matched. A failure's detail is `launcher_message`, which every client shows
/// beside the summary, so it is not repeated here.
fn launcher_outcome(plan: &SnapshotApplyPlan, launcher_set: bool) -> String {
    if launcher_set {
        return "set".to_string();
    }
    if let Some(launcher) = &plan.launcher_skipped_fire_os {
        return format!("skipped ({launcher} not set — configure Fire OS launchers in Launcher)");
    }
    if let Some(launcher) = &plan.launcher_to_set {
        return format!("failed ({launcher} wasn't set as Home)");
    }
    if let Some(launcher) = &plan.launcher_disabled {
        return format!("skipped ({launcher} is disabled; re-enable it first, then restore)");
    }
    if let Some(launcher) = &plan.launcher_not_installed {
        return format!("skipped ({launcher} isn't installed)");
    }
    "unchanged".to_string()
}

async fn apply_settings_from_plan(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    plan: &SnapshotApplyPlan,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut settings_written = Vec::new();
    let mut settings_deleted = Vec::new();
    let mut settings_failed: Vec<String> = plan
        .settings_refused
        .iter()
        .map(|k| format!("{k}: refused (not a setting snapshots restore)"))
        .collect();
    // Apply one setting per shell call. In a `;` batch a single failing
    // `settings put` (e.g. a SecurityException on a protected key) is invisible
    // — `adb shell` exits 0 even when the write fails, so success is read back
    // per key rather than assumed for the batch.
    let writes = plan
        .settings_to_write
        .iter()
        .map(|(key, value)| (key, Some(value)));
    let deletes = plan.settings_to_delete.iter().map(|key| (key, None));
    for (k, value) in writes.chain(deletes) {
        if !is_tracked_setting(k) {
            settings_failed.push(format!("{k}: refused (not a setting snapshots restore)"));
            continue;
        }
        // Key shape is `"ns.subkey"` per the snapshot schema.
        let Some((ns, key)) = k.split_once('.') else {
            settings_failed.push(format!("{k}: malformed key (expected ns.subkey)"));
            continue;
        };
        if !matches!(ns, "global" | "secure" | "system") {
            settings_failed.push(format!("{k}: unrecognized namespace"));
            continue;
        }
        if !is_valid_setting_key(key) {
            settings_failed.push(format!("{k}: key contains invalid characters"));
            continue;
        }
        // Single-quote the value so shell metacharacters inside it are inert;
        // legitimate content (numbers, spaces, device names) passes through.
        let command = match value {
            Some(value) => format!("settings put {ns} {key} {}", quote_shell_arg(value)),
            None => format!("settings delete {ns} {key}"),
        };
        match adb.shell(serial, &command).await {
            Ok(out) if super::verification::succeeded(&out) => {
                if let Err(e) = super::verification::verify_setting(
                    adb,
                    serial,
                    ns,
                    key,
                    value.map(String::as_str),
                )
                .await
                {
                    settings_failed.push(format!("{k}: {}", e.message()));
                    continue;
                }
                if value.is_some() {
                    settings_written.push(k.clone());
                } else {
                    settings_deleted.push(k.clone());
                }
            }
            Ok(out) => {
                settings_failed.push(format!("{k}: {}", super::verification::failure_text(&out)))
            }
            Err(e) => settings_failed.push(format!("{k}: {e}")),
        }
    }

    (settings_written, settings_deleted, settings_failed)
}

#[cfg(test)]
mod tests {
    use super::{
        apply_settings_from_plan, apply_snapshot_impl, current_settings_map, delete_snapshot_file,
        disable_from_plan, read_saved_package_lists, restore_reads, HomeGuard,
    };
    use crate::adb::BATCH_SEPARATOR;
    use crate::commands::test_support::{state_with, MockAdb};
    use crate::engine::snapshot::{Snapshot, SCHEMA_VERSION};
    use crate::engine::DeviceType;

    fn no_home() -> HomeGuard<'static> {
        HomeGuard {
            handlers: None,
            current_home: None,
            kept: Vec::new(),
        }
    }

    #[tokio::test]
    async fn delete_snapshot_removes_only_the_selected_local_file() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("snapshots");
        tokio::fs::create_dir(&dir).await.unwrap();
        let selected = dir.join("selected.json");
        let other = dir.join("other.json");
        tokio::fs::write(&selected, b"selected snapshot")
            .await
            .unwrap();
        tokio::fs::write(&other, b"keep this snapshot")
            .await
            .unwrap();

        delete_snapshot_file(&dir, &selected).await.unwrap();
        assert!(!selected.exists());
        assert_eq!(
            tokio::fs::read(&other).await.unwrap(),
            b"keep this snapshot"
        );
        assert!(delete_snapshot_file(&dir, &selected).await.is_err());
    }

    #[tokio::test]
    async fn delete_snapshot_rejects_outside_paths_directories_and_other_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("snapshots");
        tokio::fs::create_dir(&dir).await.unwrap();
        let outside = root.path().join("outside.json");
        let text = dir.join("notes.txt");
        let directory = dir.join("directory.json");
        tokio::fs::write(&outside, b"outside").await.unwrap();
        tokio::fs::write(&text, b"notes").await.unwrap();
        tokio::fs::create_dir(&directory).await.unwrap();

        for path in [
            &outside,
            &text,
            &directory,
            &dir.join("../outside.json"),
            &dir,
        ] {
            assert!(delete_snapshot_file(&dir, path).await.is_err(), "{path:?}");
            assert!(path.exists(), "rejected path was removed: {path:?}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_snapshot_rejects_symlinks_without_removing_their_targets() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("snapshots");
        tokio::fs::create_dir(&dir).await.unwrap();
        let inside = dir.join("inside.json");
        let outside = root.path().join("outside.json");
        tokio::fs::write(&inside, b"inside").await.unwrap();
        tokio::fs::write(&outside, b"outside").await.unwrap();
        for (name, target) in [
            ("inside-link.json", &inside),
            ("outside-link.json", &outside),
        ] {
            let link = dir.join(name);
            symlink(target, &link).unwrap();
            assert!(delete_snapshot_file(&dir, &link).await.is_err());
            assert!(link.exists());
            assert!(target.exists());
        }
    }

    #[tokio::test]
    async fn snapshot_plan_requires_a_successful_disabled_read() {
        let status = crate::adb::batch::BATCH_STATUS;
        let output = format!("package:com.example\n{status}0\n{BATCH_SEPARATOR}\n{status}1\n");
        let driver = MockAdb::default().on_shell(BATCH_SEPARATOR, &output);
        assert!(restore_reads(&driver, "serial").await.is_err());
    }

    /// Device output for a batched shell: sections joined by the sentinel the
    /// device would echo between sub-commands.
    fn batched(sections: &[&str]) -> String {
        sections
            .iter()
            .map(|s| format!("{s}\n{}0\n", crate::adb::batch::BATCH_STATUS))
            .collect::<Vec<_>>()
            .join(&format!("\n{BATCH_SEPARATOR}\n"))
    }

    #[tokio::test]
    async fn restore_reads_take_every_list_in_one_round_trip_for_user_zero() {
        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&[
                "package:com.example.on\npackage:com.example.off",
                "package:com.example.off",
                "  packageName=com.example.on",
            ]),
        );
        let log = mock.shell_log();

        let reads = restore_reads(&mock, "serial").await.unwrap();
        assert_eq!(reads.installed, ["com.example.on", "com.example.off"]);
        assert_eq!(reads.disabled, ["com.example.off"]);
        assert_eq!(reads.home_handlers.unwrap(), ["com.example.on"]);

        let calls = log.lock().unwrap();
        assert_eq!(
            calls.len(),
            1,
            "installed + disabled + Home apps must cost one round-trip: {calls:?}"
        );
        assert!(calls[0].contains("(pm list packages --user 0)"));
        assert!(calls[0].contains("(pm list packages -d --user 0)"));
    }

    #[tokio::test]
    async fn an_unanswered_home_query_reads_as_unknown_not_as_no_home_apps() {
        // Android 8 has no query-activities.
        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&["package:com.example.on", "", "Unknown command: package"]),
        );
        assert!(restore_reads(&mock, "serial")
            .await
            .unwrap()
            .home_handlers
            .is_none());
    }

    #[tokio::test]
    async fn restore_reads_error_when_the_installed_section_is_empty() {
        // The batch exits with the last sub-command's status, so a failed
        // `pm list packages` reads as success with an empty section — that
        // must surface instead of reducing the apply plan to a no-op.
        let state = MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&["", "", ""]));
        let Err(err) = restore_reads(&state, "serial").await else {
            panic!("empty package listing must be an error");
        };
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn restore_reads_surface_a_transport_failure() {
        let mock = MockAdb::default().on_shell_err(BATCH_SEPARATOR, "device offline");
        let Err(err) = restore_reads(&mock, "serial").await else {
            panic!("a transport error must not be swallowed");
        };
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn a_failed_package_read_fails_the_save_instead_of_recording_none() {
        let status = crate::adb::batch::BATCH_STATUS;
        // Desktop: nonzero exit is a transport error. Mobile: Ok with the
        // exit status in the batch.
        let failed = MockAdb::default().on_shell_err("pm list packages -d", "exit 255");
        assert!(read_saved_package_lists(&failed, "serial").await.is_err());
        let failed = MockAdb::default().on_shell(
            "pm list packages -d",
            &format!(
                "package:com.example.on\n{status}0\n{BATCH_SEPARATOR}\nError: java.lang.SecurityException\n{status}255\n"
            ),
        );
        assert!(read_saved_package_lists(&failed, "serial").await.is_err());
        let truncated = MockAdb::default().on_shell("pm list packages -d", "");
        assert!(read_saved_package_lists(&truncated, "serial")
            .await
            .is_err());
        // Nothing installed is not an answer: it would record every catalog
        // app as absent.
        let empty = MockAdb::default().on_shell("pm list packages -d", &batched(&["", ""]));
        assert!(read_saved_package_lists(&empty, "serial").await.is_err());

        let mock = MockAdb::default().on_shell(
            "pm list packages -d",
            &batched(&[
                "package:com.example.on\npackage:com.example.off",
                "package:com.example.off",
            ]),
        );
        let log = mock.shell_log();
        let lists = read_saved_package_lists(&mock, "serial").await.unwrap();
        assert_eq!(lists.installed, ["com.example.on", "com.example.off"]);
        assert_eq!(lists.disabled, ["com.example.off"]);
        {
            let calls = log.lock().unwrap();
            assert_eq!(calls.len(), 1, "{calls:?}");
            assert!(calls[0].contains("(pm list packages --user 0)"));
            assert!(calls[0].contains("(pm list packages -d --user 0)"));
        }
        // An empty disabled list read successfully is a real answer.
        let none = MockAdb::default().on_shell(
            "pm list packages -d",
            &batched(&["package:com.example.on", ""]),
        );
        assert!(read_saved_package_lists(&none, "serial")
            .await
            .unwrap()
            .disabled
            .is_empty());
    }

    #[tokio::test]
    async fn current_settings_map_pairs_keys_to_values_in_order() {
        // tracked_setting_keys order: window/transition/animator scale,
        // 4x hdmi, match_content_frame_rate, long_press_timeout, encoded
        // surround (2), screensaver_components, screensaver_enabled.
        let values = [
            "0.5", "0.5", "0.5", "1", "null", "0", "1", "2", "400", "null", "", "null", "null",
        ];
        let mock = MockAdb::default().on_checked_reads(
            &setting_reads(),
            &values.iter().map(|v| (*v, 0)).collect::<Vec<_>>(),
        );
        let log = mock.shell_log();
        let map = current_settings_map(&mock, "serial").await.unwrap();
        // Thirteen reads are too long for one call on older adb.
        assert!(log.lock().unwrap().len() > 1);
        assert_eq!(
            map.get("global.window_animation_scale").map(String::as_str),
            Some("0.5")
        );
        assert_eq!(
            map.get("global.hdmi_system_audio_control_enabled")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            map.get("secure.match_content_frame_rate")
                .map(String::as_str),
            Some("2")
        );
        assert_eq!(
            map.get("secure.long_press_timeout").map(String::as_str),
            Some("400")
        );
        // "null" line is dropped, not stored.
        assert!(!map.contains_key("global.hdmi_control_auto_wakeup_enabled"));
        assert_eq!(
            map.get("global.encoded_surround_output_enabled_formats")
                .map(String::as_str),
            Some("")
        );
    }

    fn setting_reads() -> Vec<&'static str> {
        super::tracked_setting_keys()
            .iter()
            .map(|(ns, key)| &*format!("settings get {ns} {key}").leak())
            .collect()
    }

    #[tokio::test]
    async fn settings_capture_rejects_failed_and_truncated_reads() {
        let reads = setting_reads();
        let mut sections = vec![("null", 0); reads.len()];
        // The last read, in the last of the split calls, fails.
        sections.last_mut().unwrap().1 = 1;
        let mock = MockAdb::default().on_checked_reads(&reads, &sections);
        assert!(current_settings_map(&mock, "serial").await.is_err());
        let mock = MockAdb::default().on_shell("settings get", "null\n");
        assert!(current_settings_map(&mock, "serial").await.is_err());
        let mock = MockAdb::default().on_shell_err("settings get", "offline");
        assert!(current_settings_map(&mock, "serial").await.is_err());
    }

    #[tokio::test]
    async fn setting_apply_distinguishes_empty_put_delete_and_failure() {
        let plan = super::SnapshotApplyPlan {
            packages_to_disable: vec![],
            packages_absent_in_snapshot: vec![],
            packages_absent_skipped: vec![],
            packages_already_disabled: vec![],
            packages_not_installed: vec![],
            launcher_to_set: None,
            current_launcher: None,
            launcher_not_installed: None,
            launcher_disabled: None,
            launcher_skipped_fire_os: None,
            packages_kept: vec![],
            packages_protected: vec![],
            cross_device_warning: None,
            settings_already_set: vec![],
            settings_refused: vec![],
            current_values: Default::default(),
            settings_to_write: [(
                "global.encoded_surround_output_enabled_formats".into(),
                String::new(),
            )]
            .into(),
            settings_to_delete: vec![
                "global.encoded_surround_output".into(),
                "global.hdmi_control_enabled".into(),
                "global.bad;key".into(),
            ],
        };
        let mock = MockAdb::default()
            .on_shell(
                "settings list global",
                &batched(&["encoded_surround_output_enabled_formats="]),
            )
            .on_shell_failure(
                "settings delete global hdmi_control_enabled",
                "Error: permission denied",
            );
        let log = mock.shell_log();
        let (written, deleted, failed) = apply_settings_from_plan(&mock, "serial", &plan).await;
        assert_eq!(written, ["global.encoded_surround_output_enabled_formats"]);
        assert_eq!(deleted, ["global.encoded_surround_output"]);
        assert_eq!(failed.len(), 2);
        let calls = log.lock().unwrap();
        let readback = crate::adb::checked_batch_command(&["settings list global"]);
        assert_eq!(
            *calls,
            [
                "settings put global encoded_surround_output_enabled_formats ''",
                readback.as_str(),
                "settings delete global encoded_surround_output",
                readback.as_str(),
                "settings delete global hdmi_control_enabled"
            ]
        );
    }

    fn settings_plan(write: (&str, &str)) -> super::SnapshotApplyPlan {
        super::SnapshotApplyPlan {
            packages_to_disable: vec![],
            packages_absent_in_snapshot: vec![],
            packages_absent_skipped: vec![],
            packages_already_disabled: vec![],
            packages_not_installed: vec![],
            launcher_to_set: None,
            current_launcher: None,
            launcher_not_installed: None,
            launcher_disabled: None,
            launcher_skipped_fire_os: None,
            packages_kept: vec![],
            packages_protected: vec![],
            cross_device_warning: None,
            settings_already_set: vec![],
            settings_refused: vec![],
            current_values: Default::default(),
            settings_to_write: [(write.0.to_string(), write.1.to_string())].into(),
            settings_to_delete: vec![],
        }
    }

    #[tokio::test]
    async fn a_setting_write_that_fails_or_reads_back_different_is_not_restored() {
        let plan = settings_plan(("secure.screensaver_enabled", "1"));
        for mock in [
            MockAdb::default().on_shell_exit("settings put", "", 1),
            MockAdb::default()
                .on_shell("settings list secure", &batched(&["screensaver_enabled=0"])),
            MockAdb::default().on_shell("settings list secure", "screensaver_enabled=1"),
        ] {
            let (written, deleted, failed) = apply_settings_from_plan(&mock, "TV", &plan).await;
            assert!(written.is_empty() && deleted.is_empty());
            assert_eq!(failed.len(), 1, "{failed:?}");
        }
        let confirmed = MockAdb::default()
            .on_shell("settings list secure", &batched(&["screensaver_enabled=1"]));
        let (written, _, failed) = apply_settings_from_plan(&confirmed, "TV", &plan).await;
        assert_eq!(written, ["secure.screensaver_enabled"]);
        assert!(failed.is_empty());
    }

    const STOCK: &str = "com.google.android.tvlauncher";
    const PROJECTIVY: &str = "com.spocky.projengmenu";
    const SETTINGS: &str = "com.android.tv.settings";
    const BLOAT: &str = "com.example.bloat";

    fn home_list(pkgs: &[&str]) -> String {
        pkgs.iter()
            .map(|p| format!("  packageName={p}\n"))
            .collect()
    }

    fn package_list(pkgs: &[&str]) -> String {
        pkgs.iter().map(|p| format!("package:{p}\n")).collect()
    }

    /// A TV `apply_snapshot_impl` can plan against: one profiled device, every
    /// tracked setting unset, these package lists and HOME handlers.
    /// `fresh_home` answers the read taken right before each Home app goes.
    fn restore_tv(
        installed: &[&str],
        disabled: &[&str],
        home: &[&str],
        fresh_home: &str,
    ) -> MockAdb {
        // Readback after each disable: confirm whatever was asked.
        let readback = batched(&[&package_list(installed)]);
        restore_tv_with_readback(installed, disabled, home, fresh_home, &readback)
    }

    fn restore_tv_with_readback(
        installed: &[&str],
        disabled: &[&str],
        home: &[&str],
        fresh_home: &str,
        readback: &str,
    ) -> MockAdb {
        MockAdb::default()
            // A second TV, so a plan is shown to depend on this one alone.
            .on_raw("devices", "serial\tdevice\nother\tdevice\n")
            // Before "settings get": the profile batch also reads a setting.
            .on_shell("getprop ro.product.brand", "profile")
            .on_shell(
                "(pm list packages --user 0)",
                &batched(&[
                    &package_list(installed),
                    &package_list(disabled),
                    &home_list(home),
                ]),
            )
            .on_checked_reads(
                &setting_reads(),
                &vec![("null", 0); super::tracked_setting_keys().len()],
            )
            .on_shell("query-activities", fresh_home)
            .on_shell("(pm list packages -d --user 0 ", readback)
    }

    fn snapshot(launcher: Option<&str>, disabled: &[&str]) -> Snapshot {
        Snapshot {
            schema_version: SCHEMA_VERSION,
            saved_at: "2026-11-05T00:00:00Z".into(),
            label: None,
            device_name: "TV".into(),
            device_serial: "serial".into(),
            hardware_id: Some("HW-TEST-001".into()),
            device_type: DeviceType::Unknown,
            android_version: "11".into(),
            disabled_packages: disabled.iter().map(|p| p.to_string()).collect(),
            current_launcher: launcher.map(str::to_string),
            settings: Default::default(),
            absent_settings: Vec::new(),
            absent_packages: Vec::new(),
        }
    }

    /// A TV whose catalog lists `packages` as Safe review apps.
    fn catalog_state(mock: MockAdb, packages: &[&str]) -> crate::commands::AppState {
        use crate::engine::{ActionMethod, AppCategory, AppEntry, AppListBundle, RiskTier};
        let common = packages
            .iter()
            .map(|pkg| AppEntry {
                package: pkg.to_string(),
                name: pkg.to_string(),
                method: ActionMethod::Disable,
                risk: RiskTier::Safe,
                category: AppCategory::default(),
                optimize_description: String::new(),
                restore_description: String::new(),
                default_optimize: false,
                default_restore: false,
                uninstall_recommended: false,
                play_store: true,
                defunct: false,
                review: true,
                reviewed_at: None,
                sources: Vec::new(),
                device_scope: Vec::new(),
            })
            .collect();
        crate::commands::AppState::new(
            std::sync::Arc::new(mock),
            AppListBundle {
                common,
                shield: Vec::new(),
                googletv: Vec::new(),
            },
            std::env::temp_dir(),
        )
        .with_entitlement(crate::license::Entitlement::Pro)
    }

    #[tokio::test]
    async fn a_restore_skips_an_absent_app_outside_the_current_catalog() {
        const GONE: &str = "com.example.gone";
        let mock = restore_tv(&[SETTINGS, GONE], &[], &[SETTINGS], "");
        let log = mock.shell_log();
        let mut snap = snapshot(None, &[]);
        snap.absent_packages = vec![GONE.into()];
        // Empty catalog: the snapshot's list alone is not enough.
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snap)
            .await
            .unwrap();
        assert!(res.packages_disabled.is_empty());
        assert!(!disabled_any(&log, GONE));
    }

    #[tokio::test]
    async fn a_restore_leaves_absent_apps_unchanged_but_restores_explicit_disables() {
        const GONE: &str = "com.example.gone";
        let mock = restore_tv(&[SETTINGS, BLOAT, GONE], &[], &[SETTINGS], "");
        let log = mock.shell_log();
        let mut snap = snapshot(None, &[BLOAT]);
        snap.absent_packages = vec![GONE.into(), "com.example.missing".into()];
        let res = apply_snapshot_impl(&catalog_state(mock, &[GONE]), "serial", &snap)
            .await
            .unwrap();
        assert_eq!(res.packages_disabled, [BLOAT]);
        assert_eq!(res.packages_absent_skipped, [GONE, "com.example.missing"]);
        assert!(res.packages_failed.is_empty(), "{:?}", res.packages_failed);
        assert!(
            res.summary.starts_with("Disabled 1 apps (0 failed)."),
            "{}",
            res.summary
        );
        assert!(
            res.summary.contains(
                "Left 2 apps recorded as absent unchanged (this TV's hardware ID isn't verified against the snapshot)."
            ),
            "{}",
            res.summary
        );
        assert!(!disabled_any(&log, GONE));
        assert!(
            !log.lock().unwrap().iter().any(|c| c.contains("uninstall")),
            "a restore must never uninstall"
        );
    }

    #[tokio::test]
    async fn a_never_disable_app_recorded_absent_is_skipped_without_an_action() {
        const PROTECTED: &str = "com.android.systemui";
        assert!(crate::engine::is_never_disable(PROTECTED));
        let mock = restore_tv(&[SETTINGS, PROTECTED], &[], &[SETTINGS], "");
        let log = mock.shell_log();
        let mut snap = snapshot(None, &[]);
        snap.absent_packages = vec![PROTECTED.into()];
        let res = apply_snapshot_impl(&catalog_state(mock, &[PROTECTED]), "serial", &snap)
            .await
            .unwrap();
        assert!(res.packages_disabled.is_empty());
        assert!(res.packages_failed.is_empty());
        assert!(res
            .summary
            .contains("Left 1 app recorded as absent unchanged"));
        assert!(!disabled_any(&log, PROTECTED));
    }

    #[tokio::test]
    async fn absent_state_does_not_mutate_enabled_disabled_missing_or_home_apps() {
        const GONE: &str = "com.example.gone";
        for (installed, disabled, home) in [
            (vec![SETTINGS, GONE], vec![], vec![SETTINGS]),
            (vec![SETTINGS, GONE], vec![GONE], vec![SETTINGS]),
            (vec![SETTINGS], vec![], vec![SETTINGS]),
            (vec![GONE], vec![], vec![GONE]),
        ] {
            let mock = restore_tv(&installed, &disabled, &home, "");
            let log = mock.shell_log();
            let mut snap = snapshot(None, &[]);
            snap.absent_packages = vec![GONE.into(), GONE.into()];
            let state = catalog_state(mock, &[GONE]);
            let (plan, _) = super::plan_for(&state, "serial", &snap).await.unwrap();
            assert!(plan.packages_to_disable.is_empty());
            assert_eq!(plan.packages_absent_skipped, [GONE]);
            let result = apply_snapshot_impl(&state, "serial", &snap).await.unwrap();
            assert!(result.packages_disabled.is_empty());
            assert_eq!(result.packages_absent_skipped, [GONE]);
            assert!(result.packages_failed.is_empty());
            let log = log.lock().unwrap();
            assert!(
                !log.iter().any(|c| c.contains("disable-user")
                    || c.contains("pm enable")
                    || c.contains("uninstall")
                    || c.contains("settings put")
                    || c.contains("settings delete")),
                "{log:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_snapshot_cannot_write_or_delete_a_setting_it_does_not_track() {
        for absent in [false, true] {
            let mock = restore_tv(&[SETTINGS], &[], &[SETTINGS], "");
            let log = mock.shell_log();
            let mut snap = snapshot(None, &[]);
            if absent {
                snap.absent_settings = vec!["global.adb_enabled".into()];
            } else {
                snap.settings = [("global.adb_enabled".into(), "0".into())].into();
            }
            let res = apply_snapshot_impl(&state_with(mock), "serial", &snap)
                .await
                .unwrap();
            assert!(res.settings_written.is_empty() && res.settings_deleted.is_empty());
            assert_eq!(
                res.settings_failed,
                ["global.adb_enabled: refused (not a setting snapshots restore)"]
            );
            assert!(
                !log.lock()
                    .unwrap()
                    .iter()
                    .any(|c| c.contains("adb_enabled")),
                "{:?}",
                log.lock().unwrap()
            );
        }
    }

    fn save_tv(profile: &str) -> MockAdb {
        MockAdb::default()
            // The profile batch also reads a setting and the Android version.
            .on_shell("getprop ro.product.brand", profile)
            .on_shell(
                "(pm list packages -d --user 0)",
                &batched(&[&package_list(&[SETTINGS]), ""]),
            )
            .on_checked_reads(
                &setting_reads(),
                &vec![("null", 0); super::tracked_setting_keys().len()],
            )
            .on_shell("getprop ro.build.version.release", "11")
    }

    /// A Pro state whose snapshot directory is `<data_dir>/snapshots`.
    fn state_in(mock: MockAdb, data_dir: &std::path::Path) -> crate::commands::AppState {
        crate::commands::AppState::new(
            std::sync::Arc::new(mock),
            Default::default(),
            data_dir.to_path_buf(),
        )
        .with_entitlement(crate::license::Entitlement::Pro)
    }

    #[tokio::test]
    async fn saves_never_overwrite_each_other_and_a_failed_type_read_saves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("snapshots");
        let state = state_in(save_tv("profile"), root.path());
        let first =
            super::save_snapshot_impl(&state, "serial".into(), "TV".into(), Some("x".into()))
                .await
                .unwrap();
        let second =
            super::save_snapshot_impl(&state, "serial".into(), "TV".into(), Some("x".into()))
                .await
                .unwrap();
        assert_ne!(first.path, second.path);
        for saved in [&first, &second] {
            let text = std::fs::read_to_string(&saved.path).unwrap();
            Snapshot::from_json(&text).unwrap();
        }
        // Only the two snapshots: no staging files left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

        let unreadable = tempfile::tempdir().unwrap();
        let state = state_in(save_tv(""), unreadable.path());
        // Nothing was created, not even the snapshot directory.
        let err = super::save_snapshot_impl(&state, "serial".into(), "TV".into(), None)
            .await
            .unwrap_err();
        assert!(err.contains("device profile"), "{err}");
        assert_eq!(std::fs::read_dir(unreadable.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn another_tvs_failed_read_does_not_block_this_tvs_plan() {
        let mock = restore_tv(&[SETTINGS, BLOAT], &[], &[SETTINGS], "").on_shell_for(
            "other",
            "getprop ro.product.brand",
            "",
        );
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(None, &[BLOAT]))
            .await
            .unwrap();
        assert_eq!(res.packages_disabled, [BLOAT]);
    }

    #[tokio::test]
    async fn only_files_inside_the_snapshot_dir_are_read() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("snapshots");
        std::fs::create_dir(&dir).unwrap();
        let json = snapshot(None, &[BLOAT]).to_json().unwrap();
        let inside = dir.join("inside.json");
        let outside = root.path().join("outside.json");
        std::fs::write(&inside, &json).unwrap();
        std::fs::write(&outside, &json).unwrap();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut rejected = vec![
            outside.display().to_string(),
            dir.join("../outside.json").display().to_string(),
        ];
        #[cfg(unix)]
        {
            let link = dir.join("link.json");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            rejected.push(link.display().to_string());
        }
        assert!(
            super::read_confined_snapshot(&dir, &inside.display().to_string())
                .await
                .is_ok()
        );
        for path in &rejected {
            let err = super::read_confined_snapshot(&dir, path)
                .await
                .expect_err(path);
            assert!(err.contains("outside"), "{path}: {err}");
        }
        // Preview and apply both go through the same confined read.
        let mock = restore_tv(&[SETTINGS, BLOAT], &[], &[SETTINGS], "");
        let log = mock.shell_log();
        let state = state_in(mock, root.path());
        for path in &rejected {
            assert!(super::preview_apply_impl(&state, "serial", path)
                .await
                .is_err());
            assert!(
                super::apply_snapshot_path_impl(&state, "serial", path, None)
                    .await
                    .is_err()
            );
        }
        assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
    }

    fn disabled_any(log: &std::sync::Arc<std::sync::Mutex<Vec<String>>>, pkg: &str) -> bool {
        log.lock()
            .unwrap()
            .iter()
            .any(|c| c == &format!("pm disable-user --user 0 {pkg}"))
    }

    #[tokio::test]
    async fn a_restore_never_disables_the_only_home_app() {
        // Recorded with Projectivy as Home and stock disabled; Projectivy
        // isn't on this TV, so stock is its only launcher.
        let mock = restore_tv(
            &[STOCK, SETTINGS, BLOAT],
            &[],
            &[STOCK, SETTINGS],
            &home_list(&[STOCK, SETTINGS]),
        )
        .on_shell("resolve-activity", &format!("{STOCK}/.MainActivity"));
        let log = mock.shell_log();
        let res = apply_snapshot_impl(
            &state_with(mock),
            "serial",
            &snapshot(Some(PROJECTIVY), &[STOCK, BLOAT]),
        )
        .await
        .unwrap();
        assert_eq!(res.packages_disabled, [BLOAT]);
        assert_eq!(
            res.packages_failed,
            [format!("{STOCK} (kept: only Home app)")]
        );
        assert!(!res.launcher_set);
        assert_eq!(
            res.launcher_message.as_deref(),
            Some("com.spocky.projengmenu isn't installed; skipped")
        );
        assert!(
            res.summary
                .contains("Kept on so the TV keeps a Home screen: com.google.android.tvlauncher."),
            "{}",
            res.summary
        );
        // Keeping the only Home app on is not a failure, and a launcher that
        // isn't on this TV was skipped, not left "unchanged".
        assert!(
            res.summary.starts_with(
                "Disabled 1 apps (0 failed). Launcher: skipped (com.spocky.projengmenu isn't installed)."
            ),
            "{}",
            res.summary
        );
        assert!(!disabled_any(&log, STOCK));
    }

    fn launcher_plan(
        to_set: Option<&str>,
        disabled: Option<&str>,
        not_installed: Option<&str>,
    ) -> super::SnapshotApplyPlan {
        super::SnapshotApplyPlan {
            packages_to_disable: vec![],
            packages_absent_in_snapshot: vec![],
            packages_absent_skipped: vec![],
            packages_already_disabled: vec![],
            packages_not_installed: vec![],
            launcher_to_set: to_set.map(str::to_string),
            current_launcher: None,
            launcher_not_installed: not_installed.map(str::to_string),
            launcher_disabled: disabled.map(str::to_string),
            launcher_skipped_fire_os: None,
            packages_kept: vec![],
            packages_protected: vec![],
            cross_device_warning: None,
            settings_already_set: vec![],
            settings_refused: vec![],
            current_values: Default::default(),
            settings_to_write: Default::default(),
            settings_to_delete: vec![],
        }
    }

    #[test]
    fn the_summary_names_the_launcher_as_set_skipped_failed_or_unchanged() {
        use super::launcher_outcome;
        let to_set = launcher_plan(Some(PROJECTIVY), None, None);
        assert_eq!(launcher_outcome(&to_set, true), "set");
        assert_eq!(
            launcher_outcome(&to_set, false),
            format!("failed ({PROJECTIVY} wasn't set as Home)")
        );
        assert_eq!(
            launcher_outcome(&launcher_plan(None, Some(PROJECTIVY), None), false),
            format!("skipped ({PROJECTIVY} is disabled; re-enable it first, then restore)")
        );
        assert_eq!(
            launcher_outcome(&launcher_plan(None, None, Some(PROJECTIVY)), false),
            format!("skipped ({PROJECTIVY} isn't installed)")
        );
        assert_eq!(
            launcher_outcome(&launcher_plan(None, None, None), false),
            "unchanged"
        );
    }

    #[test]
    fn only_real_failures_are_counted_as_failed() {
        let failed = [
            format!("{STOCK} (kept: only Home app)"),
            // Named in the preview, so not a failure either.
            format!("{BLOAT} (protected: Core system service.)"),
            "com.example.gone".to_string(),
            // Not in `kept`, so a look-alike entry still counts.
            "com.example.other (kept: forged)".to_string(),
        ];
        assert_eq!(super::real_failures(&failed, &[STOCK.to_string()]), 2);
        assert_eq!(super::real_failures(&[], &[STOCK.to_string()]), 0);
    }

    #[tokio::test]
    async fn each_home_app_is_rechecked_right_before_it_goes() {
        // The plan saw Projectivy enabled. When stock's turn comes the Home
        // list says otherwise, or can't be read (Android 8 has no
        // query-activities).
        for (fresh, reason) in [
            (home_list(&[STOCK, SETTINGS]), "only Home app"),
            (
                "Unknown command: package".to_string(),
                "Home apps unreadable",
            ),
        ] {
            let mock = restore_tv(
                &[STOCK, PROJECTIVY, SETTINGS],
                &[],
                &[STOCK, PROJECTIVY, SETTINGS],
                &fresh,
            )
            .on_shell("resolve-activity", &format!("{STOCK}/.MainActivity"));
            let log = mock.shell_log();
            let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(None, &[STOCK]))
                .await
                .unwrap();
            assert!(res.packages_disabled.is_empty());
            assert_eq!(res.packages_failed, [format!("{STOCK} (kept: {reason})")]);
            assert!(!disabled_any(&log, STOCK));
        }
    }

    #[tokio::test]
    async fn a_setup_helper_left_on_is_named_when_the_snapshot_lists_stock_alone() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        const GTV: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";
        let home = [GTV, WRAITH, PROJECTIVY, SETTINGS];
        let mock = restore_tv(&home, &[], &home, &home_list(&home))
            .on_shell("resolve-activity", &format!("{PROJECTIVY}/.Main"))
            .on_shell(
                "default_input_method",
                &format!("{WRAITH}/.Ime\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\n{BATCH_STATUS}0\n"),
            );
        let log = mock.shell_log();
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(None, &[GTV]))
            .await
            .unwrap();
        assert_eq!(res.packages_disabled, [GTV]);
        assert!(!disabled_any(&log, WRAITH));
        assert!(
            res.packages_failed
                .iter()
                .any(|f| f.starts_with(&format!("{WRAITH} (protected: "))),
            "{:?}",
            res.packages_failed
        );
        assert!(res.summary.contains("(0 failed)"), "{}", res.summary);
        assert!(res.summary.contains("was left on"), "{}", res.summary);
        assert!(res.summary.contains("Setup Wraith"), "{}", res.summary);
    }

    /// The held-helper note keeps an unverified stock disable unverified:
    /// Projectivy can hold Home with stock still on.
    #[tokio::test]
    async fn a_held_helper_note_never_claims_an_unread_stock_disable() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        const GTV: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";
        let home = [GTV, WRAITH, PROJECTIVY, SETTINGS];
        let mock = restore_tv_with_readback(
            &home,
            &[],
            &home,
            &home_list(&home),
            &format!("package:{GTV}\n"),
        )
        .on_shell("resolve-activity", &format!("{PROJECTIVY}/.Main"))
        .on_shell(
            "default_input_method",
            &format!("{WRAITH}/.Ime\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\n{BATCH_STATUS}0\n"),
        );
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(None, &[GTV]))
            .await
            .unwrap();
        assert!(res.packages_disabled.is_empty());
        assert!(
            res.packages_failed
                .iter()
                .any(|f| f.starts_with(GTV) && f.contains("could not be read back")),
            "{:?}",
            res.packages_failed
        );
        assert!(res.summary.contains("was left on"), "{}", res.summary);
        assert!(
            res.summary
                .contains(&format!("{GTV} may be disabled (it couldn't be read back)")),
            "{}",
            res.summary
        );
        assert!(
            !res.summary.contains(&format!("{GTV} is disabled")),
            "{}",
            res.summary
        );
    }

    /// Setup Wraith takes Home once stock is off and also holds the
    /// keyboard: the result names it and both reasons it stayed on, and
    /// doesn't offer Disable Setup Wraith, which would refuse it.
    #[tokio::test]
    async fn a_protected_helper_holding_home_is_named_with_both_reasons() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        const GTV: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";
        let home = [GTV, WRAITH, PROJECTIVY, SETTINGS];
        let mock = restore_tv(&home, &[], &home, &home_list(&home))
            .on_shell("resolve-activity", &format!("{WRAITH}/.SetupActivity"))
            .on_shell(
                "default_input_method",
                &format!("{WRAITH}/.Ime\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\n{BATCH_STATUS}0\n"),
            );
        let log = mock.shell_log();
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(None, &[GTV]))
            .await
            .unwrap();
        assert_eq!(res.packages_disabled, [GTV]);
        assert!(!disabled_any(&log, WRAITH));
        assert!(
            res.packages_failed
                .iter()
                .any(|f| f.starts_with(&format!("{WRAITH} (protected: "))),
            "{:?}",
            res.packages_failed
        );
        assert!(
            res.summary.contains("no other launcher holds Home"),
            "{}",
            res.summary
        );
        assert!(res.summary.contains("keyboard in use"), "{}", res.summary);
        assert!(
            !res.summary.contains("Disable Setup Wraith"),
            "{}",
            res.summary
        );
    }

    #[tokio::test]
    async fn a_disabled_snapshot_launcher_is_skipped_and_nothing_is_re_enabled() {
        const GTV: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";
        let mock = restore_tv(
            &[GTV, WRAITH, PROJECTIVY, SETTINGS, BLOAT],
            &[GTV, WRAITH],
            &[PROJECTIVY, SETTINGS],
            &home_list(&[PROJECTIVY, SETTINGS]),
        )
        .on_shell("resolve-activity", &format!("{PROJECTIVY}/.Main"));
        let log = mock.shell_log();
        let res = apply_snapshot_impl(&state_with(mock), "serial", &snapshot(Some(GTV), &[BLOAT]))
            .await
            .unwrap();
        assert!(!res.launcher_set);
        assert_eq!(
            res.launcher_message,
            Some(format!(
                "{GTV} is disabled; re-enable it first, then restore"
            ))
        );
        assert!(
            res.summary.contains(&format!(
                "Launcher: skipped ({GTV} is disabled; re-enable it first, then restore)"
            )),
            "{}",
            res.summary
        );
        assert_eq!(res.packages_disabled, [BLOAT]);
        let calls = log.lock().unwrap();
        assert!(
            !calls.iter().any(|c| c.starts_with("pm enable")
                || c.contains("add-role-holder")
                || c.contains("set-home-activity")),
            "a restore must never re-enable a launcher or its setup helper: {calls:?}"
        );
    }

    #[tokio::test]
    async fn a_restore_sets_home_before_it_disables_anything() {
        const MONET: &str = "com.klevico.monet";
        let mock = restore_tv(
            &[PROJECTIVY, MONET, SETTINGS, BLOAT],
            &[],
            &[PROJECTIVY, MONET, SETTINGS],
            &home_list(&[PROJECTIVY, MONET, SETTINGS]),
        )
        .on_shell_seq(
            "resolve-activity",
            &[&format!("{MONET}/.Main"), &format!("{PROJECTIVY}/.Main")],
        );
        let log = mock.shell_log();
        let res = apply_snapshot_impl(
            &state_with(mock),
            "serial",
            &snapshot(Some(PROJECTIVY), &[MONET, BLOAT]),
        )
        .await
        .unwrap();
        assert!(res.launcher_set, "{:?}", res.launcher_message);
        assert_eq!(res.packages_disabled, [BLOAT, MONET]);
        let calls = log.lock().unwrap();
        let switch = calls.iter().position(|c| c.contains("add-role-holder"));
        let first_disable = calls.iter().position(|c| c.starts_with("pm disable-user"));
        assert!(switch.unwrap() < first_disable.unwrap(), "{calls:?}");
    }

    #[tokio::test]
    async fn stock_that_overrides_the_setters_goes_off_and_then_the_switch_finishes() {
        // Shield: an enabled stock launcher wins over the polite setters, so
        // the switch only lands once the snapshot's stock disable has run.
        let stock_home = format!("{STOCK}/.MainActivity");
        let mock = restore_tv(
            &[STOCK, PROJECTIVY, SETTINGS],
            &[],
            &[STOCK, PROJECTIVY, SETTINGS],
            &home_list(&[STOCK, PROJECTIVY, SETTINGS]),
        )
        .on_shell_seq(
            "resolve-activity",
            &[
                &stock_home,
                &stock_home,
                &stock_home,
                &format!("{PROJECTIVY}/.Main"),
            ],
        );
        let res = apply_snapshot_impl(
            &state_with(mock),
            "serial",
            &snapshot(Some(PROJECTIVY), &[STOCK]),
        )
        .await
        .unwrap();
        assert_eq!(res.packages_disabled, [STOCK]);
        assert!(res.launcher_set, "{:?}", res.launcher_message);
    }

    #[tokio::test]
    async fn disable_from_plan_refuses_the_keyboard_and_webview_in_use() {
        let mock = MockAdb::default().on_shell(
            "(pm list packages -d --user 0 ",
            &batched(&[&package_list(&["com.valid.package"])]),
        );
        let log = mock.shell_log();
        let roles = crate::engine::ActiveRoles {
            keyboard: Some("com.example.keyboard".into()),
            webview: Some("com.android.chrome".into()),
        };
        let pkgs = vec![
            "com.example.keyboard".to_string(),
            "com.android.chrome".to_string(),
            "com.valid.package".to_string(),
        ];
        let out = disable_from_plan(&mock, "serial", &pkgs, no_home(), &roles).await;
        assert_eq!(out.disabled, ["com.valid.package"]);
        assert_eq!(out.failed.len(), 2, "{:?}", out.failed);
        assert!(out
            .failed
            .iter()
            .all(|f| f.contains(" (protected: The TV reports it as the ")));
        let issued = log.lock().unwrap().clone();
        assert!(
            !issued
                .iter()
                .any(|c| c.contains("com.example.keyboard") || c.contains("com.android.chrome")),
            "{issued:?}"
        );
    }

    fn role_reads(log: &std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> usize {
        log.lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains("default_input_method"))
            .count()
    }

    #[tokio::test]
    async fn preview_names_protected_apps_and_apply_refuses_them_with_the_reason() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        const LEANBACK: &str = "com.google.android.leanback.ime";
        const KEYBOARD: &str = "com.example.keyboard";
        let roles = format!(
            "{KEYBOARD}/.KeyboardService\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\
             Current WebView package (name, version): (com.android.chrome, 120.0)\n{BATCH_STATUS}0\n"
        );
        let mock = restore_tv(&[SETTINGS, LEANBACK, KEYBOARD, BLOAT], &[], &[SETTINGS], "")
            .on_shell("default_input_method", &roles);
        let log = mock.shell_log();
        let state = catalog_state(mock, &[]);
        let snap = snapshot(None, &[LEANBACK, KEYBOARD, BLOAT]);

        let (plan, _) = super::plan_for(&state, "serial", &snap).await.unwrap();
        assert_eq!(plan.packages_to_disable, [BLOAT]);
        let held: Vec<(&str, &str)> = plan
            .packages_protected
            .iter()
            .map(|p| (p.package.as_str(), p.reason.as_str()))
            .collect();
        assert_eq!(held.len(), 2, "{held:?}");
        assert!(held[0].0 == LEANBACK && held[0].1.starts_with("Leanback Keyboard"));
        assert!(held[1].0 == KEYBOARD && held[1].1.contains("keyboard in use"));
        assert_eq!(role_reads(&log), 1, "preview reads the roles once");

        let res = apply_snapshot_impl(&state, "serial", &snap).await.unwrap();
        assert_eq!(res.packages_disabled, [BLOAT]);
        assert_eq!(res.packages_failed.len(), 2, "{:?}", res.packages_failed);
        assert!(res.packages_failed[0]
            .starts_with(&format!("{LEANBACK} (protected: Leanback Keyboard")));
        assert!(
            res.packages_failed[1].starts_with(&format!("{KEYBOARD} (protected: The TV reports"))
        );
        assert!(
            res.summary.starts_with("Disabled 1 apps (0 failed)."),
            "{}",
            res.summary
        );
        assert!(
            res.summary.contains("Left 2 protected apps on."),
            "{}",
            res.summary
        );
        assert_eq!(role_reads(&log), 2, "apply reads the roles once, afresh");
        assert!(!disabled_any(&log, LEANBACK));
        assert!(!disabled_any(&log, KEYBOARD));
        assert!(disabled_any(&log, BLOAT));
    }

    #[tokio::test]
    async fn a_restore_with_nothing_to_disable_reads_no_roles() {
        let mock = restore_tv(&[SETTINGS], &[], &[SETTINGS], "");
        let log = mock.shell_log();
        let state = catalog_state(mock, &[]);
        let mut snap = snapshot(None, &[]);
        snap.settings
            .insert("global.window_animation_scale".into(), "0.5".into());
        apply_snapshot_impl(&state, "serial", &snap).await.unwrap();
        assert_eq!(role_reads(&log), 0);
    }

    #[tokio::test]
    async fn disable_from_plan_records_invalid_name_without_aborting() {
        // A snapshot file might contain a malformed or injected package name.
        // The invalid entry must go to packages_failed; valid ones still run.
        // Empty stdout = pm success; the readback confirms both valid ones.
        let mock = MockAdb::default().on_shell(
            "(pm list packages -d --user 0 ",
            &batched(&[&package_list(&["com.valid.package", "com.another.valid"])]),
        );
        let pkgs = vec![
            "com.valid.package".to_string(),
            "evil; reboot".to_string(),
            "com.another.valid".to_string(),
        ];
        let out = disable_from_plan(&mock, "serial", &pkgs, no_home(), &Default::default()).await;
        assert_eq!(out.disabled, ["com.valid.package", "com.another.valid"]);
        assert_eq!(out.failed.len(), 1, "exactly the invalid entry should fail");
        assert!(
            out.failed[0].contains("invalid package name"),
            "failure reason missing from message: {}",
            out.failed[0]
        );
    }

    #[tokio::test]
    async fn disable_from_plan_records_pm_failure_without_aborting() {
        // `pm disable-user` reports failure via stdout while `adb shell` still
        // exits 0 — that package must land in packages_failed, the others must
        // still succeed.
        let mock = MockAdb::default()
            .on_shell_failure(
                "pm disable-user --user 0 com.fails.pkg",
                "Failure [not installed for user 0]",
            )
            .on_shell(
                "(pm list packages -d --user 0 ",
                &batched(&[&package_list(&["com.ok.one", "com.ok.two"])]),
            );
        let pkgs = vec![
            "com.ok.one".to_string(),
            "com.fails.pkg".to_string(),
            "com.ok.two".to_string(),
        ];
        let out = disable_from_plan(&mock, "serial", &pkgs, no_home(), &Default::default()).await;
        assert_eq!(out.disabled, ["com.ok.one", "com.ok.two"]);
        assert_eq!(out.failed, ["com.fails.pkg"]);
    }

    #[tokio::test]
    async fn a_disable_that_exits_nonzero_or_is_not_confirmed_is_a_failure() {
        for mock in [
            MockAdb::default().on_shell_exit("pm disable-user", "", 1),
            // The write looked clean, but user 0 still has it enabled.
            MockAdb::default().on_shell("(pm list packages -d --user 0 ", &batched(&[""])),
            // A readback that never completed proves nothing.
            MockAdb::default().on_shell(
                "(pm list packages -d --user 0 ",
                "package:com.example.app\n",
            ),
        ] {
            let out = disable_from_plan(
                &mock,
                "TV",
                &["com.example.app".into()],
                no_home(),
                &Default::default(),
            )
            .await;
            assert!(out.disabled.is_empty());
            assert_eq!(out.failed.len(), 1, "{:?}", out.failed);
        }
    }

    #[tokio::test]
    async fn an_unreadable_stock_disable_is_not_claimed_but_the_switch_still_finishes() {
        // The stock disable may have landed even though its readback was cut
        // off, so the launcher switch that needs stock off still runs.
        let stock_home = format!("{STOCK}/.MainActivity");
        let mock = restore_tv_with_readback(
            &[STOCK, PROJECTIVY, SETTINGS],
            &[],
            &[STOCK, PROJECTIVY, SETTINGS],
            &home_list(&[STOCK, PROJECTIVY, SETTINGS]),
            &format!("package:{STOCK}\n"),
        )
        .on_shell_seq(
            "resolve-activity",
            &[
                &stock_home,
                &stock_home,
                &stock_home,
                &format!("{PROJECTIVY}/.Main"),
            ],
        );
        let res = apply_snapshot_impl(
            &state_with(mock),
            "serial",
            &snapshot(Some(PROJECTIVY), &[STOCK]),
        )
        .await
        .unwrap();
        assert!(res.packages_disabled.is_empty());
        assert_eq!(res.packages_failed.len(), 1, "{:?}", res.packages_failed);
        assert!(
            res.packages_failed[0].contains("could not be read back"),
            "{:?}",
            res.packages_failed
        );
        assert!(res.launcher_set, "{:?}", res.launcher_message);
    }

    fn props_batch(name: &str, model: &str, android: &str, hw_id: &str) -> String {
        let sections = [
            name,
            "NVIDIA",
            model,
            "mdarcy",
            "NVIDIA",
            android,
            "30",
            "PPR1.180610.011",
            "tegra",
            "tv",
            hw_id,
            "true",
            "mdarcy",
            "",
        ];
        sections.join(&format!("\n{BATCH_SEPARATOR}\n"))
    }

    #[tokio::test]
    async fn save_snapshot_records_verified_hardware_id_and_drift_refuses_mismatch() {
        let root = tempfile::tempdir().unwrap();
        let save_mock = MockAdb::default()
            .on_shell(
                "getprop ro.product.brand",
                &props_batch(
                    "Living room Shield",
                    "SHIELD Android TV",
                    "11",
                    "0323220012345",
                ),
            )
            .on_shell(
                "(pm list packages -d --user 0)",
                &batched(&[&package_list(&[SETTINGS, BLOAT]), &package_list(&[BLOAT])]),
            )
            .on_checked_reads(
                &setting_reads(),
                &vec![("null", 0); super::tracked_setting_keys().len()],
            );
        let state = state_in(save_mock, root.path());
        let saved = super::save_snapshot_impl(
            &state,
            "192.168.1.42:5555".into(),
            "Living room Shield".into(),
            Some("After setup".into()),
        )
        .await
        .unwrap();
        assert_eq!(saved.hardware_id.as_deref(), Some("0323220012345"));

        // Another TV at the SAME IP address but different hardware ID is refused.
        let other_tv = MockAdb::default().on_shell(
            "getprop ro.product.brand",
            &props_batch("Bedroom Shield", "SHIELD Android TV", "11", "9999999999999"),
        );
        let other_state = state_in(other_tv, root.path());
        let err = super::check_snapshot_drift_impl(&other_state, "192.168.1.42:5555", &saved.path)
            .await
            .unwrap_err();
        assert!(err.contains("different TV"), "{err}");

        // Same hardware ID after update (BLOAT re-enabled) reports drift + update context.
        let mut settings_vals = vec![("null", 0); super::tracked_setting_keys().len()];
        settings_vals[0] = ("1.0", 0);
        let drifted_tv = MockAdb::default()
            .on_shell(
                "getprop ro.product.brand",
                &props_batch(
                    "Living room Shield",
                    "SHIELD Android TV",
                    "11",
                    "0323220012345",
                ),
            )
            .on_shell(
                "getprop ro.build.date.utc",
                &format!("1765324800\n{BATCH_SEPARATOR}\n2026-12-05\n"),
            )
            .on_shell(
                "(pm list packages -d --user 0)",
                &batched(&[&package_list(&[SETTINGS, BLOAT]), "", ""]),
            )
            .on_checked_reads(&setting_reads(), &settings_vals);
        let drifted_state = state_in(drifted_tv, root.path());
        let report =
            super::check_snapshot_drift_impl(&drifted_state, "192.168.1.99:5555", &saved.path)
                .await
                .unwrap();
        assert_eq!(report.snapshot_name, "After setup");
        assert_eq!(report.device_name, "Living room Shield");
        assert_eq!(
            report.update_context.as_deref(),
            Some("firmware built Dec 10, 2025")
        );
        assert!(report
            .items
            .iter()
            .any(|i| i.key == BLOAT && i.change == "re-enabled"));
        assert!(report
            .items
            .iter()
            .any(|i| i.key == "global.window_animation_scale"));
    }

    #[tokio::test]
    async fn apply_snapshot_with_selection_only_mutates_selected_items() {
        let mut snap = snapshot(Some(PROJECTIVY), &[BLOAT, "com.example.skip"]);
        snap.settings
            .insert("global.window_animation_scale".into(), "0.5".into());
        snap.settings
            .insert("global.hdmi_control_enabled".into(), "0".into());

        let mock = restore_tv(
            &[SETTINGS, BLOAT, "com.example.skip", PROJECTIVY],
            &[],
            &[SETTINGS, PROJECTIVY],
            &home_list(&[SETTINGS, PROJECTIVY]),
        )
        .on_checked_reads(
            &["settings list global"],
            &[("window_animation_scale=0.5", 0)],
        );
        let log = mock.shell_log();
        let selection = super::SnapshotRestoreSelection {
            packages_to_disable: vec![BLOAT.into()],
            apply_launcher: false,
            settings_to_write: vec!["global.window_animation_scale".into()],
            settings_to_delete: Vec::new(),
        };
        let res = super::apply_snapshot_with_selection_impl(
            &state_with(mock),
            "serial",
            &snap,
            Some(&selection),
        )
        .await
        .unwrap();
        assert_eq!(res.packages_disabled, [BLOAT]);
        assert!(!res.launcher_set);
        assert_eq!(res.settings_written, ["global.window_animation_scale"]);
        let ran = log.lock().unwrap();
        assert!(!ran.iter().any(|c| c.contains("com.example.skip")));
        assert!(!ran.iter().any(|c| {
            (c.contains("settings put") || c.contains("settings delete"))
                && c.contains("hdmi_control_enabled")
        }));
        assert!(!ran.iter().any(|c| c.contains("set-home-activity")));
    }

    #[tokio::test]
    async fn apply_snapshot_with_selection_preserves_user_skipped_setup_helper() {
        const GTV: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";
        let home = [GTV, WRAITH, PROJECTIVY, SETTINGS];
        let mock = restore_tv(&home, &[], &home, &home_list(&home))
            .on_shell("resolve-activity", &format!("{PROJECTIVY}/.Main"));
        let log = mock.shell_log();
        let snap = snapshot(None, &[GTV, WRAITH]);
        let selection = super::SnapshotRestoreSelection {
            packages_to_disable: vec![GTV.into()],
            apply_launcher: false,
            settings_to_write: Vec::new(),
            settings_to_delete: Vec::new(),
        };
        let res = super::apply_snapshot_with_selection_impl(
            &state_with(mock),
            "serial",
            &snap,
            Some(&selection),
        )
        .await
        .unwrap();
        assert_eq!(res.packages_disabled, [GTV]);
        assert!(!disabled_any(&log, WRAITH));
        assert!(res.packages_failed.is_empty(), "{:?}", res.packages_failed);
        assert!(res.summary.contains("(0 failed)"), "{}", res.summary);
    }

    #[tokio::test]
    async fn check_snapshot_drift_errors_when_home_unreadable_and_reports_unset_home() {
        let root = tempfile::tempdir().unwrap();
        let snap_dir = root.path().join("snapshots");
        std::fs::create_dir_all(&snap_dir).unwrap();
        let mut snap = snapshot(Some(PROJECTIVY), &[BLOAT]);
        snap.hardware_id = Some("0323220012345".into());
        let snap_path = snap_dir.join("home-drift.json");
        std::fs::write(&snap_path, snap.to_json().unwrap()).unwrap();
        let snap_path_str = snap_path.display().to_string();

        let unreadable_tv = MockAdb::default()
            .on_shell(
                "getprop ro.product.brand",
                &props_batch(
                    "Living room Shield",
                    "SHIELD Android TV",
                    "11",
                    "0323220012345",
                ),
            )
            .on_shell(
                "(pm list packages -d --user 0)",
                &batched(&[
                    &package_list(&[SETTINGS, BLOAT, PROJECTIVY]),
                    &package_list(&[BLOAT]),
                    &home_list(&[PROJECTIVY]),
                ]),
            )
            .on_checked_reads(
                &setting_reads(),
                &vec![("null", 0); super::tracked_setting_keys().len()],
            )
            .on_shell_err("resolve-activity", "device offline");
        let err = super::check_snapshot_drift_impl(
            &state_in(unreadable_tv, root.path()),
            "192.168.1.42:5555",
            &snap_path_str,
        )
        .await
        .unwrap_err();
        assert!(
            err.contains("Couldn't verify the TV's current Home app"),
            "{err}"
        );

        let chooser_tv = MockAdb::default()
            .on_shell(
                "getprop ro.product.brand",
                &props_batch(
                    "Living room Shield",
                    "SHIELD Android TV",
                    "11",
                    "0323220012345",
                ),
            )
            .on_shell(
                "(pm list packages -d --user 0)",
                &batched(&[
                    &package_list(&[SETTINGS, BLOAT, PROJECTIVY]),
                    &package_list(&[BLOAT]),
                    &home_list(&[PROJECTIVY]),
                ]),
            )
            .on_checked_reads(
                &setting_reads(),
                &vec![("null", 0); super::tracked_setting_keys().len()],
            )
            .on_shell(
                "resolve-activity",
                "android/com.android.internal.app.ResolverActivity",
            );
        let report = super::check_snapshot_drift_impl(
            &state_in(chooser_tv, root.path()),
            "192.168.1.42:5555",
            &snap_path_str,
        )
        .await
        .unwrap();
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].kind, crate::engine::DriftItemKind::Launcher);
        assert_eq!(report.items[0].change, "unset");
        assert_eq!(report.items[0].actual, "no default (Home chooser)");
    }
}
