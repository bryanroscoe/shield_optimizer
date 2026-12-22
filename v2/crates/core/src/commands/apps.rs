//! Per-package action commands — disable / enable / uninstall.
//!
//! Honors the reversibility model (architectural commitment #7): disable is
//! a `pm disable-user --user 0` (reversible via enable), uninstall is a
//! `pm uninstall --user 0` (semi-reversible via `cmd package install-existing`
//! or Play Store).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use tauri::State;

use crate::adb::{
    parse_checked_batch, parse_checked_batch_raw, parse_current_webview_package,
    parse_default_input_method, parse_disabled_packages_output, parse_diskstats_package_sizes,
    parse_installed_packages_output, parse_permission_granted, parse_pm_path_apks,
    parse_stat_sizes_total, parse_total_pss_by_process, parse_usage_stats, shell_checked_batch,
    AdbError, AppStorage, AppUsage,
};
use crate::engine::background::{
    check_boot_receivers_error, check_procstats_error, classify_restriction_state,
    is_appop_unsupported_output, is_valid_appop_package, parse_appop_mode, parse_boot_receivers,
    parse_procstats_recent, restriction_refusal_reason, target_ops_for_mode,
    verify_restriction_readback, AppOpMode, BackgroundOpStatus, BackgroundRestrictionMode,
    BackgroundRestrictionResult, BackgroundRestrictionState, RecentBackgroundApp,
    STRICT_BACKGROUND_OPS,
};
use crate::engine::maintenance::{
    check_scoped_system_update_uninstall_support, find_reclaimable_system_updates,
    has_data_app_path, kb_to_mb_1dp, mb_delta, parse_df_data_available_kb,
    parse_foreground_packages, parse_mem_available_kb, parse_system_packages_with_paths,
    select_trimmable_processes,
};
use crate::engine::telemetry_diag::{DISK_STATS_EMPTY, MEMINFO_EMPTY, USAGE_STATS_EMPTY};
use crate::engine::{
    active_role_reason, classify_safety, classify_with_sources, eligible_for_free_disable,
    is_last_enabled_home_handler, is_valid_package_name, ActiveRoles, CatalogVerdict, DeviceType,
    Safety,
};
use crate::license::{Entitlement, Feature};

use super::AppState;

/// Reject malformed package names before they're interpolated into a shell
/// command. Packages from `pm list` are well-formed, but the custom-launcher
/// and any manual-entry path are user-controlled — this keeps a stray value
/// from injecting shell syntax into `adb shell`. Returns an error result to
/// surface verbatim if the name is invalid.
fn reject_invalid_package(package: &str) -> Option<ActionResult> {
    if is_valid_package_name(package) {
        return None;
    }
    Some(ActionResult {
        ok: false,
        message: format!("Refusing to act on invalid package name: {package:?}"),
        partial: false,
    })
}

/// `safety_info` — pure lookup the frontend uses to decide between "show a
/// loud confirm", "show a hard block badge", and "no extra ceremony".
/// Cheap; doesn't touch the device.
#[tauri::command]
pub fn safety_info(state: State<'_, AppState>, package: String) -> Safety {
    safety_for(state.inner(), &package)
}

/// Classify a package against the rule tables *and* the reviewed app lists.
///
/// The catalog is a reviewed source and has to be consulted here: without it,
/// every curated app that is not also in one of the two rule tables would
/// report "role and effects unknown" while its own description sits in the
/// next column.
pub fn safety_for(state: &AppState, package: &str) -> Safety {
    let catalog = state.app_lists.find(package).map(|entry| CatalogVerdict {
        risk: entry.risk,
        description: entry.optimize_description.as_str(),
    });
    let custom_launcher = super::loader::launchers()
        .custom
        .iter()
        .any(|entry| entry.package == package);
    classify_with_sources(package, catalog, custom_launcher)
}

/// `process_safety_info` — classify a *process* name from a memory report.
///
/// Deliberately does **not** consult the app catalog. A row in Top Memory Users
/// is a process name from `dumpsys meminfo`, which is not verified ownership of
/// the package it resembles — the UI says so on that table. Looking it up in
/// the catalog would let an unverified string inherit a curated "safe to
/// remove" verdict, which is exactly the identity claim the memory table is
/// built not to make.
///
/// The rule tables still apply: they only ever make a verdict *more*
/// conservative, so a process that looks like a protected package is still
/// flagged.
///
/// A process may carry a `:name` suffix (`com.android.systemui:screenshot`);
/// it runs in the package before the colon, so that is what is classified.
#[tauri::command]
pub fn process_safety_info(process: String) -> Safety {
    let package = process.split(':').next().unwrap_or(&process);
    classify_safety(package)
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackageState {
    Enabled,
    Disabled,
    Missing,
}

/// `package_states` — query user 0 for the current state of each package
/// in `packages`. One batched shell call (`pm list packages` +
/// `pm list packages -d`), then categorize.
#[tauri::command]
pub async fn package_states(
    state: State<'_, AppState>,
    serial: String,
    packages: Vec<String>,
) -> Result<HashMap<String, PackageState>, String> {
    package_states_impl(state.inner(), &serial, packages).await
}

/// Device-free core of `package_states` so it can run against a mock driver.
pub async fn package_states_impl(
    state: &AppState,
    serial: &str,
    packages: Vec<String>,
) -> Result<HashMap<String, PackageState>, String> {
    let adb = state.adb_snapshot().await;
    // Match the user targeted by typed disable and uninstall actions.
    let cmd = [super::LIST_PACKAGES, super::LIST_DISABLED_PACKAGES];
    let out = shell_checked_batch(&*adb, serial, &cmd)
        .await
        .map_err(|e| format!("pm list packages: {e}"))?;
    let sections = parse_checked_batch(&out.stdout, 2, &[0, 1])?;

    let installed_set: HashSet<String> = parse_installed_packages_output(&sections[0])
        .into_iter()
        .collect();
    // An Android device always has installed packages. An empty result must
    // not make every requested package appear missing, even with exit zero.
    if installed_set.is_empty() {
        return Err("pm list packages: no packages reported".to_string());
    }
    let disabled_set: HashSet<String> = parse_disabled_packages_output(&sections[1])
        .into_iter()
        .collect();

    let mut out = HashMap::with_capacity(packages.len());
    for pkg in packages {
        let s = if disabled_set.contains(&pkg) {
            PackageState::Disabled
        } else if installed_set.contains(&pkg) {
            PackageState::Enabled
        } else {
            PackageState::Missing
        };
        out.insert(pkg, s);
    }
    Ok(out)
}

/// `user_installed_packages` — what this TV's user installed
/// (`pm list packages -3 --user 0`). The App List suggests Uninstall only for
/// an ordinary store app in this list; anything else, and every app when this
/// read fails or comes back empty, gets Disable.
#[tauri::command]
pub async fn user_installed_packages(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<String>, String> {
    user_installed_packages_impl(state.inner(), &serial).await
}

pub async fn user_installed_packages_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<String>, String> {
    let adb = state.adb_snapshot().await;
    let out = shell_checked_batch(&*adb, serial, &[super::LIST_THIRD_PARTY_PACKAGES])
        .await
        .map_err(|e| format!("pm list packages -3: {e}"))?;
    let sections = parse_checked_batch(&out.stdout, 1, &[0])
        .map_err(|e| format!("pm list packages -3: {e}"))?;
    Ok(parse_installed_packages_output(&sections[0]))
}

#[derive(Serialize)]
pub struct OtherPackage {
    pub package: String,
    /// Preinstalled: not in `pm list packages -3`, and nothing else. A
    /// Play-installed Amazon or Google app is third-party, whatever its
    /// package prefix says.
    pub system: bool,
    pub enabled: bool,
    /// Friendly name from the known-names map or, for an all-installed read,
    /// the app catalog. Lets the UI search by a real name instead of only the
    /// package id. `None` for unrecognized packages.
    pub name: Option<String>,
    /// One line on what the app is, from the known-names map. Display only:
    /// it never changes the verdict, which stays Unknown for these packages.
    pub description: Option<String>,
}

/// `list_other_packages` — every installed package that is NOT in this
/// device's curated catalog, so the App List can act on the long tail
/// (sideloaded apps like SmartTube most of all — they get the same Backup /
/// Copy / Disable tools). Third-party first, then system, names ascending.
///
/// "This device's catalog" is exactly what `app_list_for_device` returns for
/// `device_type`, so every installed package lands in one section or the
/// other. A Shield-only entry on a Google TV is an other package here, not
/// lost between the two. Callers should pass the type they gave
/// `app_list_for_device`; without it the device is profiled again.
#[tauri::command]
pub async fn list_other_packages(
    state: State<'_, AppState>,
    serial: String,
    device_type: Option<DeviceType>,
) -> Result<Vec<OtherPackage>, String> {
    list_other_packages_impl(state.inner(), &serial, device_type).await
}

pub async fn list_other_packages_impl(
    state: &AppState,
    serial: &str,
    device_type: Option<DeviceType>,
) -> Result<Vec<OtherPackage>, String> {
    let device_type = match device_type {
        Some(device_type) => device_type,
        None => {
            let adb = state.adb_snapshot().await;
            // Unknown lists only the common catalog, so a failed profile read
            // can show a curated app in both sections but never in neither.
            super::devices::device_type_for(&*adb, serial)
                .await
                .unwrap_or(DeviceType::Unknown)
        }
    };
    list_packages_impl(state, serial, Some(device_type)).await
}

/// `list_installed_packages` — every installed package, including entries in
/// the curated catalog. This read-only view is used by workflows such as APK
/// backup that need a complete picker rather than the App List's "other only"
/// view.
#[tauri::command]
pub async fn list_installed_packages(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<OtherPackage>, String> {
    list_installed_packages_impl(state.inner(), &serial).await
}

pub async fn list_installed_packages_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<OtherPackage>, String> {
    list_packages_impl(state, serial, None).await
}

/// `excluding_catalog_of`: leave out the curated catalog for that device type;
/// `None` lists every installed package.
async fn list_packages_impl(
    state: &AppState,
    serial: &str,
    excluding_catalog_of: Option<DeviceType>,
) -> Result<Vec<OtherPackage>, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    let adb = state.adb_snapshot().await;

    // Third-party classification is optional; installed and disabled state
    // must both be known before exposing app actions.
    let cmd = [
        super::LIST_PACKAGES,
        super::LIST_THIRD_PARTY_PACKAGES,
        super::LIST_DISABLED_PACKAGES,
    ];
    let batched = timeout(
        Duration::from_secs(15),
        shell_checked_batch(&*adb, serial, &cmd),
    )
    .await
    .map_err(|_| "pm list packages timed out".to_string())?
    .map_err(|e| format!("pm list packages: {e}"))?;
    let sections = parse_checked_batch(&batched.stdout, 3, &[0, 2])?;

    let all_pkgs = parse_installed_packages_output(&sections[0]);
    // Exit zero with no installed packages is still an unusable device read.
    if all_pkgs.is_empty() {
        return Err("pm list packages: no packages reported".to_string());
    }
    if sections[1].is_empty() {
        tracing::debug!("pm list packages -3 returned nothing; treating all as system");
    }

    let third: HashSet<String> = parse_installed_packages_output(&sections[1])
        .into_iter()
        .collect();
    let disabled: HashSet<String> = parse_disabled_packages_output(&sections[2])
        .into_iter()
        .collect();
    // Names come from every list: a Shield-only app on a Google TV is listed
    // here, and its catalog name is still the right one to show.
    let catalog_names: HashMap<&str, &str> = state
        .app_lists
        .common
        .iter()
        .chain(state.app_lists.shield.iter())
        .chain(state.app_lists.googletv.iter())
        .map(|e| (e.package.as_str(), e.name.as_str()))
        .collect();
    let excluded: HashSet<String> = excluding_catalog_of
        .map(|device_type| {
            state
                .app_lists
                .for_device(device_type)
                .into_iter()
                .map(|e| e.package)
                .collect()
        })
        .unwrap_or_default();

    let mut out: Vec<OtherPackage> = all_pkgs
        .into_iter()
        .filter(|p| !excluded.contains(p))
        .map(|package| OtherPackage {
            system: !third.contains(&package),
            enabled: !disabled.contains(&package),
            name: state
                .known_names
                .get(&package)
                .map(|known| known.name.clone())
                .or_else(|| {
                    catalog_names
                        .get(package.as_str())
                        .map(|name| (*name).to_string())
                }),
            description: state
                .known_names
                .get(&package)
                .and_then(|known| known.description.clone()),
            package,
        })
        .collect();
    out.sort_by(|a, b| {
        a.system
            .cmp(&b.system)
            .then_with(|| a.package.cmp(&b.package))
    });
    Ok(out)
}

/// `app_memory_map` — package → resident RAM (MB), from a single `dumpsys
/// meminfo`. Lazy companion to the App List: the UI loads the list first, then
/// fetches this and flags which apps are actually using RAM right now. Most
/// apps return nothing (not running) — the ones that do are the real signal,
/// e.g. an unused video app quietly holding background RAM.
#[tauri::command]
pub async fn app_memory_map(
    state: State<'_, AppState>,
    serial: String,
) -> Result<HashMap<String, f64>, String> {
    app_memory_map_impl(state.inner(), &serial).await
}

pub async fn app_memory_map_impl(
    state: &AppState,
    serial: &str,
) -> Result<HashMap<String, f64>, String> {
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(serial, "dumpsys meminfo")
        .await
        .map_err(|e| format!("dumpsys meminfo: {e}"))?;
    let map = parse_total_pss_by_process(&out.stdout);
    // A running device always has processes. An empty table is a failed read,
    // and returning it as Ok would read as "no app is running".
    if map.is_empty() {
        return Err(MEMINFO_EMPTY.to_string());
    }
    Ok(map)
}

const USAGE_ROWS_ONLY: &str = "dumpsys usagestats | grep appLaunchCount=";

/// `app_usage_map` — package → last-used + launch count, from a single
/// `dumpsys usagestats`. Powers the "Review / remove if unused" signal: an app
/// never opened (or not in months) is a strong candidate to disable/uninstall.
#[tauri::command]
pub async fn app_usage_map(
    state: State<'_, AppState>,
    serial: String,
) -> Result<HashMap<String, AppUsage>, String> {
    app_usage_map_impl(state.inner(), &serial).await
}

pub async fn app_usage_map_impl(
    state: &AppState,
    serial: &str,
) -> Result<HashMap<String, AppUsage>, String> {
    let adb = state.adb_snapshot().await;
    // The full report is mostly event history and can pass the mobile
    // transport's output cap, which fails the call. Only the per-package rows
    // are parsed, and each sits on one line, so the TV filters them first.
    // A filter that fails or finds nothing falls back to the full report.
    if let Ok(out) = adb.shell(serial, USAGE_ROWS_ONLY).await {
        if out.success() {
            let map = parse_usage_stats(&out.stdout);
            if !map.is_empty() {
                return Ok(map);
            }
        }
    }
    let out = adb
        .shell(serial, "dumpsys usagestats")
        .await
        .map_err(|e| format!("dumpsys usagestats: {e}"))?;
    let map = parse_usage_stats(&out.stdout);
    // The launcher and system UI alone always leave rows. No rows at all is an
    // unreadable report, which must not read as "no app was ever used".
    if map.is_empty() {
        return Err(USAGE_STATS_EMPTY.to_string());
    }
    Ok(map)
}

/// `app_storage_map` — package → installed storage, from one `dumpsys
/// diskstats`. These are disk figures, not memory, and they come from the
/// cache Android refreshes on its own schedule. An output with no package
/// table is an error so the UI can say "unavailable" instead of showing
/// every app as taking no space.
#[tauri::command]
pub async fn app_storage_map(
    state: State<'_, AppState>,
    serial: String,
) -> Result<HashMap<String, AppStorage>, String> {
    app_storage_map_impl(state.inner(), &serial).await
}

pub async fn app_storage_map_impl(
    state: &AppState,
    serial: &str,
) -> Result<HashMap<String, AppStorage>, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    let adb = state.adb_snapshot().await;
    let out = timeout(
        Duration::from_secs(15),
        adb.shell(serial, "dumpsys diskstats"),
    )
    .await
    .map_err(|_| "dumpsys diskstats timed out".to_string())?
    .map_err(|e| format!("dumpsys diskstats: {e}"))?;
    parse_diskstats_package_sizes(&out.stdout).ok_or_else(|| DISK_STATS_EMPTY.to_string())
}

/// `app_apk_size` — fallback for one package diskstats has no row for: the
/// summed size of its APK files from `pm path` + `stat`. Read-only. It covers
/// the APKs only — not compiled code, data or cache — and the caller labels it
/// that way.
#[tauri::command]
pub async fn app_apk_size(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<AppStorage, String> {
    app_apk_size_impl(state.inner(), &serial, &package).await
}

pub async fn app_apk_size_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<AppStorage, String> {
    if let Some(rejected) = reject_invalid_package(package) {
        return Err(rejected.message);
    }
    let adb = state.adb_snapshot().await;
    let path_out = match adb.shell(serial, &format!("pm path {package}")).await {
        Ok(out) => out,
        Err(AdbError::NonZeroExit {
            code: Some(1),
            ref stderr,
        }) if stderr.trim().is_empty() || stderr.contains("Remote shell returned no output") => {
            return Err(format!(
                "package {package} not found (pm path returned no APK)"
            ));
        }
        Err(e) => return Err(format!("pm path: {e}")),
    };
    let paths = parse_pm_path_apks(&path_out.stdout)
        .ok_or_else(|| format!("package {package} not found (pm path reported no readable APK)"))?;
    let stat_out = adb
        .shell(serial, &format!("stat -c %s {}", paths.join(" ")))
        .await
        .map_err(|e| format!("stat: {e}"))?;
    let total = parse_stat_sizes_total(&stat_out.stdout, paths.len())
        .ok_or_else(|| "stat could not size every APK".to_string())?;
    Ok(AppStorage {
        app_bytes: Some(total),
        data_bytes: None,
        cache_bytes: None,
    })
}

#[derive(Serialize)]
pub struct ActionResult {
    pub ok: bool,
    /// `pm` stdout/stderr — surfaced to the UI so the user can see the actual
    /// error message when something fails (e.g. "Failure [DELETE_FAILED_…]").
    pub message: String,
    /// `ok` is false, yet part of the change landed (stock off, its setup
    /// helper left on). The UI words it as a warning, not a failure.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
}

/// `disable_package` — `pm disable-user --user 0 <pkg>`. Reversible.
///
/// Refuses outright if `package` is on the engine's NEVER_DISABLE list —
/// these would brick the device or break ADB. The user can't override this
/// from the UI; they'd have to use `adb shell` directly.
#[tauri::command]
pub async fn disable_package(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    disable_package_impl(&state, &serial, &package).await
}

/// Shared implementation so tests can drive it without Tauri's `State`.
pub(crate) async fn disable_package_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(package) {
        return Ok(rejection);
    }
    if let Safety::NeverDisable { reason, .. } = classify_safety(package) {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing to disable {package}: {reason}"),
            partial: false,
        });
    }
    // The launcher screen refuses to disable the last enabled HOME handler,
    // and this is the path the app list and the optimize wizard use, so the
    // same guard applies here. A third-party launcher is only Caution to the
    // safety rules, so nothing else stops it.
    //
    // Free users get a tightly scoped trial allowance (when configured by the
    // host app): disabling a reviewed `Safe` non-launcher package, serialized
    // across concurrent calls and counted only after the TV confirms success.
    let mut using_free_disable = false;
    let _free_guard = if state.entitlement() == Entitlement::Free {
        let launchers = super::loader::launchers();
        let is_launcher =
            launchers.contains(package) || launchers.is_transient_home_holder(package);
        let verdict = safety_for(state, package);
        if !eligible_for_free_disable(&verdict, is_launcher) {
            return Err(format!("LOCKED:{}", Feature::CuratedDebloat.code()));
        }
        let guard = state.lock_free_disable().await;
        if state.entitlement() == Entitlement::Free {
            if state.free_disable_status().remaining == 0 {
                return Err(format!("LOCKED:{}", Feature::CuratedDebloat.code()));
            }
            using_free_disable = true;
            Some(guard)
        } else {
            None
        }
    } else {
        None
    };
    let roles = match guard_active_roles(state, serial, package, "disable").await {
        Ok(roles) => roles,
        Err(refusal) => return Ok(refusal),
    };
    let handlers = match guard_last_home_handler(state, serial, package, "disable").await {
        Ok(handlers) => handlers,
        Err(refusal) => return Ok(refusal),
    };
    // Even an unlisted Home handler on the TV cannot use the Free trial disable.
    if using_free_disable
        && handlers
            .as_deref()
            .is_some_and(|list| list.iter().any(|h| h == package))
    {
        return Err(format!("LOCKED:{}", Feature::CuratedDebloat.code()));
    }
    // A stock launcher with a paired setup helper (Google TV's Setup Wraith):
    // the Home apps read before disabling it let the helper follow (#157).
    let pairs_helper = !super::loader::launchers()
        .disable_with_for(package)
        .is_empty();
    let inventory = if pairs_helper { handlers } else { None };
    let outcome = run(
        state,
        serial,
        &format!("pm disable-user --user 0 {package}"),
    )
    .await
    .map(with_refusal_hint);
    if !pairs_helper {
        if using_free_disable && matches!(&outcome, Ok(r) if r.ok) {
            state.record_free_disable_used();
        }
        return outcome;
    }
    // An errored or failure-marked disable may still have landed (the
    // takeover path assumes the same), and stock off with its helper on is
    // the unsafe state, so ask the device rather than trust the reply.
    let landed = match &outcome {
        Ok(r) if r.ok => true,
        _ => {
            let adb = state.adb_snapshot().await;
            matches!(
                adb.shell(serial, &super::list_disabled_package(package)).await,
                Ok(out) if out.success()
                    && out.stdout.lines().any(|l| l.trim() == format!("package:{package}"))
            )
        }
    };
    let mut result = match outcome {
        Ok(r) if r.ok => r,
        Ok(r) if landed => ActionResult {
            ok: true,
            message: r.message,
            partial: false,
        },
        Err(_) if landed => ActionResult {
            ok: true,
            message: format!("{package} was disabled (the device's reply was lost)."),
            partial: false,
        },
        other => return other,
    };
    if result.ok {
        let adb = state.adb_snapshot().await;
        let mut diagnostics = Vec::new();
        use super::launcher::PairedHelperOutcome as Outcome;
        match super::launcher::settle_paired_helpers_after_stock_disable(
            &*adb,
            serial,
            package,
            inventory.as_deref(),
            &roles,
            &mut diagnostics,
        )
        .await
        {
            Outcome::Untouched => {}
            Outcome::Disabled { target } => result.message.push_str(&format!(
                " Google TV's setup helper (Setup Wraith) was disabled too, so {target} keeps the Home button."
            )),
            // Not-ok for the same reason as `LeftOn`: stock is off, and the
            // helper left on can take the Home button back.
            Outcome::Held { held } => {
                result.ok = false;
                result.partial = true;
                result.message = format!(
                    "{package} was disabled, but {}",
                    crate::commands::launcher::held_helpers_note(&held)
                );
            }
            Outcome::RolledBack { reason } => {
                result.ok = false;
                result.message = format!(
                    "Couldn't disable Google TV's setup helper after disabling {package}: {reason}."
                );
            }
            // Reported as not-ok so every caller shows it: a success toast
            // would hide that the helper can still take the Home button.
            Outcome::LeftOn { protected } => {
                result.ok = false;
                result.partial = true;
                result.message = format!(
                    "{package} was disabled, but {}",
                    crate::commands::launcher::left_on_note(&protected)
                );
            }
        }
        tracing::info!(serial, package, diagnostics = ?diagnostics, "stock disable: paired helper");
    }
    Ok(result)
}

/// Who holds the keyboard and WebView roles now, in one round trip. Each
/// role stands alone: one that failed to read, or that the TV didn't name,
/// is unknown, which refuses nothing (see [`ActiveRoles`]), while the other
/// still counts.
pub(crate) async fn read_active_roles(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> ActiveRoles {
    let cmd = [
        "settings --user 0 get secure default_input_method",
        "dumpsys webviewupdate",
    ];
    let Ok(out) = shell_checked_batch(adb, serial, &cmd).await else {
        return ActiveRoles::default();
    };
    // No required sections: a failed subcommand reads as an empty section,
    // so its role is unknown and the other role is kept.
    let Ok(sections) = parse_checked_batch(&out.stdout, 2, &[]) else {
        return ActiveRoles::default();
    };
    ActiveRoles {
        keyboard: parse_default_input_method(&sections[0]),
        webview: parse_current_webview_package(&sections[1]),
    }
}

/// A fresh role read for one action, taken right before its write. Never
/// cached across actions: the user can pick another keyboard or WebView on
/// the TV between two of them.
pub(crate) async fn fresh_active_roles(state: &AppState, serial: &str) -> ActiveRoles {
    let adb = state.adb_snapshot().await;
    read_active_roles(&*adb, serial).await
}

/// `Err(refusal)` when `package` is the keyboard or WebView the device
/// reports in use, `Ok` with the roles read otherwise. Read close to the
/// change: the role can move between the list being shown and the button
/// being pressed.
async fn guard_active_roles(
    state: &AppState,
    serial: &str,
    package: &str,
    verb: &str,
) -> Result<ActiveRoles, ActionResult> {
    let roles = fresh_active_roles(state, serial).await;
    match active_role_reason(package, &roles) {
        Some(reason) => Err(ActionResult {
            ok: false,
            message: format!("Refusing to {verb} {package}: {reason}"),
            partial: false,
        }),
        None => Ok(roles),
    }
}

/// `Err(refusal)` when disabling or uninstalling `package` would leave the
/// device without an enabled launcher, `Ok` with the Home apps read (if they
/// could be) otherwise. This guards against a foot-gun; the brick-prevention
/// list is `classify_safety`, applied before it.
///
/// An unreadable Home list (Android 8 has no `query-activities`) refuses only
/// a package that may itself be Home: a catalog launcher or setup helper, or
/// the app Home resolves to now. Unrelated apps carry no Home risk, so they
/// are never blocked on it.
async fn guard_last_home_handler(
    state: &AppState,
    serial: &str,
    package: &str,
    verb: &str,
) -> Result<Option<Vec<String>>, ActionResult> {
    let catalog = super::loader::launchers();
    let adb = state.adb_snapshot().await;
    if let Some(handlers) = super::launcher::read_enabled_home_handlers(&*adb, serial).await {
        if is_last_enabled_home_handler(package, &handlers, catalog) {
            return Err(ActionResult {
                ok: false,
                message: format!(
                    "Refusing to {verb} {package}: it's the only enabled launcher left on this \
                     device. Enable another launcher first."
                ),
                partial: false,
            });
        }
        return Ok(Some(handlers));
    }
    let is_home = catalog.contains(package)
        || catalog.is_transient_home_holder(package)
        || super::launcher::read_current_home(&*adb, serial)
            .await
            .ok()
            .and_then(|r| r.package)
            .is_some_and(|home| home == package);
    if is_home {
        return Err(ActionResult {
            ok: false,
            message: format!(
                "Refusing to {verb} {package}: this TV's Home apps couldn't be read, so it can't \
                 be proven another launcher stays enabled. Nothing was changed."
            ),
            partial: false,
        });
    }
    Ok(None)
}

/// `enable_package` — `pm enable <pkg>`. Reverses a previous disable.
#[tauri::command]
pub async fn enable_package(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    enable_package_impl(&state, &serial, &package).await
}

/// Public so the mobile billing tests can prove re-enabling stays free after a refund.
pub async fn enable_package_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(package) {
        return Ok(rejection);
    }
    let mut result = with_refusal_hint(run(state, serial, &format!("pm enable {package}")).await?);
    // App List and Optimize Restore bring a disabled stock launcher back
    // through here, so its paired setup helper (Setup Wraith) follows (#158).
    if result.ok
        && !super::loader::launchers()
            .disable_with_for(package)
            .is_empty()
    {
        let adb = state.adb_snapshot().await;
        let mut diagnostics = Vec::new();
        if let Some(warning) =
            super::launcher::reenable_paired_helpers(&*adb, serial, package, &mut diagnostics).await
        {
            // Not-ok so Optimize and the App List show it rather than a plain
            // "Enabled": stock is back, the helper is not.
            result.ok = false;
            result.message = format!("{package} was enabled. {warning}");
        }
        tracing::info!(serial, package, diagnostics = ?diagnostics, "stock enable: paired helper");
    }
    Ok(result)
}

#[derive(Debug, Clone, Serialize)]
pub struct TrimCachesResult {
    pub ok: bool,
    pub message: String,
    pub fstrim_ok: bool,
    pub before_available_mb: Option<f64>,
    pub after_available_mb: Option<f64>,
    pub freed_mb: Option<f64>,
}

/// `trim_caches` — ask the package manager to clear app caches device-wide,
/// run best-effort `sm fstrim`, and measure `/data` space freed.
#[tauri::command]
pub async fn trim_caches(
    state: State<'_, AppState>,
    serial: String,
) -> Result<TrimCachesResult, String> {
    trim_caches_impl(state.inner(), &serial).await
}

pub async fn trim_caches_impl(state: &AppState, serial: &str) -> Result<TrimCachesResult, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    let adb = state.adb_snapshot().await;
    let first = timeout(
        Duration::from_secs(20),
        shell_checked_batch(
            &*adb,
            serial,
            &["df -k /data", "pm trim-caches 999999999999 2>&1"],
        ),
    )
    .await
    .map_err(|_| "Couldn't confirm cache clearing within 20 seconds.".to_string())?
    .map_err(|e| format!("Couldn't clear app caches ({e})"))?;

    let sections = parse_checked_batch_raw(&first.stdout, 2)?;
    let before_kb = (sections[0].0 == 0)
        .then(|| parse_df_data_available_kb(&sections[0].1))
        .flatten();
    let trim_out = &sections[1].1;
    let trim_failed = sections[1].0 != 0
        || trim_out.contains("Failure")
        || trim_out.contains("Error")
        || trim_out.contains("Exception");
    if trim_failed {
        let detail = if trim_out.trim().is_empty() {
            format!("exit status {}", sections[1].0)
        } else {
            trim_out.trim().to_string()
        };
        return Ok(TrimCachesResult {
            ok: false,
            message: format!("Couldn't clear app caches ({detail})"),
            fstrim_ok: false,
            before_available_mb: before_kb.map(kb_to_mb_1dp),
            after_available_mb: None,
            freed_mb: None,
        });
    }

    let fstrim_ok = match timeout(Duration::from_secs(15), adb.shell(serial, "sm fstrim")).await {
        Ok(Ok(out)) => out.success() && !out.shell_reported_failure(),
        _ => false,
    };

    let after_kb = match timeout(Duration::from_secs(10), adb.shell(serial, "df -k /data")).await {
        Ok(Ok(out)) if out.success() => parse_df_data_available_kb(&out.stdout),
        _ => None,
    };

    let (before_available_mb, after_available_mb, freed_mb) = mb_delta(before_kb, after_kb);
    let message = match freed_mb {
        Some(delta) if delta > 0.0 => format!("Caches cleared. {delta:.1} MB freed."),
        Some(_) => "Caches cleared. No extra space was available right away.".to_string(),
        None => "Caches cleared. Couldn't measure the space freed.".to_string(),
    };

    Ok(TrimCachesResult {
        ok: true,
        message,
        fstrim_ok,
        before_available_mb,
        after_available_mb,
        freed_mb,
    })
}

/// `force_stop` — `am force-stop <pkg>`. Kills the app's processes; it
/// restarts on next launch, so unlike disable nothing persists and no safety
/// gate beyond name validation is needed.
#[tauri::command]
pub async fn force_stop(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(&package) {
        return Ok(rejection);
    }
    run(&state, &serial, &format!("am force-stop {package}")).await
}

/// `clear_app_data` — `pm clear --user 0 <pkg>`, strictly restricted to
/// confirmed non-system, non-protected apps.
#[tauri::command]
pub async fn clear_app_data(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    clear_app_data_impl(state.inner(), &serial, &package).await
}

pub async fn clear_app_data_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(package) {
        return Ok(rejection);
    }
    if let Safety::NeverDisable { reason, .. } = classify_safety(package) {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing to clear data for {package}: {reason}"),
            partial: false,
        });
    }

    let adb = state.adb_snapshot().await;
    let third_party_out = shell_checked_batch(&*adb, serial, &[super::LIST_THIRD_PARTY_PACKAGES])
        .await
        .and_then(|out| {
            parse_checked_batch(&out.stdout, 1, &[0]).map_err(crate::adb::AdbError::Transport)
        });
    let Ok(sections) = third_party_out else {
        return Ok(ActionResult {
            ok: false,
            message: format!(
                "Refusing to clear data for {package}: couldn't verify whether it is a non-system app."
            ),
            partial: false,
        });
    };
    let third_party: HashSet<String> = parse_installed_packages_output(&sections[0])
        .into_iter()
        .collect();
    if !third_party.contains(package) {
        return Ok(ActionResult {
            ok: false,
            message: format!(
                "Refusing to clear data for {package}: Clear Data is only allowed for non-system apps."
            ),
            partial: false,
        });
    }

    let mut result = run(state, serial, &format!("pm clear --user 0 {package}")).await?;
    if result.ok && result.message.trim().eq_ignore_ascii_case("failed") {
        result.ok = false;
        result.message = format!("pm clear failed for {package}.");
    }
    Ok(result)
}

#[derive(Debug, Clone, Serialize)]
pub struct TrimMemoryResult {
    pub ok: bool,
    pub trimmed_count: u32,
    pub trimmed_processes: Vec<String>,
    pub before_available_mb: Option<f64>,
    pub after_available_mb: Option<f64>,
    pub delta_mb: Option<f64>,
    pub message: String,
}

const TRIM_MEMORY_READS: [&str; 4] = [
    "cat /proc/meminfo",
    "dumpsys meminfo",
    super::LIST_THIRD_PARTY_PACKAGES,
    "dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity|ResumedActivity' | head -n 5",
];

/// `trim_memory` — ask non-foreground, non-system background app processes to
/// release memory (`am send-trim-memory <proc> COMPLETE`) and report `MemAvailable` delta.
#[tauri::command]
pub async fn trim_memory(
    state: State<'_, AppState>,
    serial: String,
) -> Result<TrimMemoryResult, String> {
    trim_memory_impl(state.inner(), &serial).await
}

pub async fn trim_memory_impl(state: &AppState, serial: &str) -> Result<TrimMemoryResult, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    timeout(Duration::from_secs(35), trim_memory_inner(state, serial))
        .await
        .map_err(|_| "The TV didn't finish trimming RAM within 35 seconds.".to_string())?
}

async fn trim_memory_inner(state: &AppState, serial: &str) -> Result<TrimMemoryResult, String> {
    let adb = state.adb_snapshot().await;
    let first = shell_checked_batch(&*adb, serial, &TRIM_MEMORY_READS)
        .await
        .map_err(|e| format!("Couldn't read RAM usage ({e})"))?;
    let sections = parse_checked_batch_raw(&first.stdout, TRIM_MEMORY_READS.len())?;

    if sections[1].0 != 0 {
        return Err("Couldn't read background processes. Try again.".to_string());
    }
    if sections[2].0 != 0 {
        return Err("Couldn't verify which apps can be trimmed.".to_string());
    }

    let before_kb = (sections[0].0 == 0)
        .then(|| parse_mem_available_kb(&sections[0].1))
        .flatten();
    let third_party: HashSet<String> = parse_installed_packages_output(&sections[2].1)
        .into_iter()
        .collect();
    let foreground = parse_foreground_packages(&sections[3].1);
    let targets = select_trimmable_processes(&sections[1].1, &third_party, &foreground);

    if targets.is_empty() {
        let before_mb = before_kb.map(kb_to_mb_1dp);
        return Ok(TrimMemoryResult {
            ok: true,
            trimmed_count: 0,
            trimmed_processes: Vec::new(),
            before_available_mb: before_mb,
            after_available_mb: before_mb,
            delta_mb: Some(0.0),
            message: "No background apps to trim.".to_string(),
        });
    }

    let mut cmds: Vec<String> = targets
        .iter()
        .map(|proc_name| format!("am send-trim-memory {proc_name} COMPLETE 2>&1"))
        .collect();
    cmds.push("sleep 1".to_string());
    cmds.push("cat /proc/meminfo".to_string());
    let refs: Vec<&str> = cmds.iter().map(String::as_str).collect();

    let second = shell_checked_batch(&*adb, serial, &refs)
        .await
        .map_err(|e| format!("Couldn't ask background apps to release RAM ({e})"))?;
    let trim_sections = parse_checked_batch_raw(&second.stdout, refs.len())?;

    let mut trimmed_processes = Vec::new();
    for (idx, proc_name) in targets.iter().enumerate() {
        let (status, body) = &trim_sections[idx];
        if *status == 0
            && !body.contains("Error")
            && !body.contains("Exception")
            && !body.contains("Failure")
        {
            trimmed_processes.push(proc_name.clone());
        }
    }

    let after_kb = trim_sections
        .last()
        .filter(|(status, _)| *status == 0)
        .and_then(|(_, body)| parse_mem_available_kb(body));
    let (before_available_mb, after_available_mb, delta_mb) = mb_delta(before_kb, after_kb);
    let trimmed_count = trimmed_processes.len() as u32;
    let ok = trimmed_count > 0;
    let delta_note = match delta_mb {
        Some(d) if d > 0.0 => format!("{d:.1} MB more RAM is available."),
        Some(_) => "No extra RAM was available right away.".to_string(),
        None => "Couldn't measure the change.".to_string(),
    };
    let message = if ok {
        let noun = if trimmed_count == 1 {
            "background process"
        } else {
            "background processes"
        };
        format!("Asked {trimmed_count} {noun} to free up RAM. {delta_note}")
    } else {
        "Couldn't trim background RAM. Try again.".to_string()
    };

    Ok(TrimMemoryResult {
        ok,
        trimmed_count,
        trimmed_processes,
        before_available_mb,
        after_available_mb,
        delta_mb,
        message,
    })
}

const LIST_SYSTEM_PACKAGES_PATHS: &str = "pm list packages -f -s --user 0";

#[derive(Debug, Clone, Serialize)]
pub struct DisabledSystemUpdate {
    pub package: String,
    pub name: Option<String>,
    pub apk_path: String,
    pub app_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReclaimPackageOutcome {
    pub package: String,
    pub ok: bool,
    pub data_app_removed: bool,
    pub remained_disabled: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReclaimUpdatesResult {
    pub ok: bool,
    pub reclaimed_count: u32,
    pub failed_count: u32,
    pub before_available_mb: Option<f64>,
    pub after_available_mb: Option<f64>,
    pub reclaimed_mb: Option<f64>,
    pub packages: Vec<ReclaimPackageOutcome>,
    pub message: String,
}

fn friendly_package_name(state: &AppState, pkg: &str) -> Option<String> {
    if let Some(known) = state.known_names.get(pkg) {
        return Some(known.name.clone());
    }
    state
        .app_lists
        .common
        .iter()
        .chain(state.app_lists.shield.iter())
        .chain(state.app_lists.googletv.iter())
        .find(|entry| entry.package == pkg)
        .map(|entry| entry.name.clone())
}

/// `list_disabled_system_updates` — identify disabled preinstalled apps that
/// still carry downloaded updates under `/data/app/`.
#[tauri::command]
pub async fn list_disabled_system_updates(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<DisabledSystemUpdate>, String> {
    list_disabled_system_updates_impl(state.inner(), &serial).await
}

pub async fn list_disabled_system_updates_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<DisabledSystemUpdate>, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    let adb = state.adb_snapshot().await;
    let cmd = [
        LIST_SYSTEM_PACKAGES_PATHS,
        super::LIST_DISABLED_PACKAGES,
        "dumpsys diskstats",
    ];
    let out = timeout(
        Duration::from_secs(20),
        shell_checked_batch(&*adb, serial, &cmd),
    )
    .await
    .map_err(|_| "The update scan took too long. Try again.".to_string())?
    .map_err(|e| format!("Couldn't scan disabled apps for updates ({e})"))?;

    let sections = parse_checked_batch(&out.stdout, 3, &[0, 1])?;
    let system_paths = parse_system_packages_with_paths(&sections[0]);
    let disabled: HashSet<String> = parse_disabled_packages_output(&sections[1])
        .into_iter()
        .collect();
    let reclaimable = find_reclaimable_system_updates(&system_paths, &disabled);
    let diskstats = parse_diskstats_package_sizes(&sections[2]);

    Ok(reclaimable
        .into_iter()
        .map(|(package, apk_path)| {
            let app_bytes = diskstats
                .as_ref()
                .and_then(|map| map.get(&package))
                .and_then(|s| s.app_bytes);
            let name = friendly_package_name(state, &package);
            DisabledSystemUpdate {
                package,
                name,
                apk_path,
                app_bytes,
            }
        })
        .collect())
}

/// `reclaim_disabled_system_updates` — uninstall `/data/app/` updates for
/// disabled non-protected system apps and immediately re-disable each package
/// (`uninstall-system-updates` silently re-enables on Android), verifying both
/// `/data/app/` removal and disabled state per package.
#[tauri::command]
pub async fn reclaim_disabled_system_updates(
    state: State<'_, AppState>,
    serial: String,
    packages: Option<Vec<String>>,
) -> Result<ReclaimUpdatesResult, String> {
    reclaim_disabled_system_updates_impl(state.inner(), &serial, packages).await
}

pub async fn reclaim_disabled_system_updates_impl(
    state: &AppState,
    serial: &str,
    packages: Option<Vec<String>>,
) -> Result<ReclaimUpdatesResult, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    timeout(
        Duration::from_secs(60),
        reclaim_disabled_system_updates_inner(state, serial, packages),
    )
    .await
    .map_err(|_| {
        "Couldn't confirm all changes within 60 seconds. Check the apps before trying again."
            .to_string()
    })?
}

/// What `pm` printed, as a parenthetical for a message that couldn't confirm
/// its effect. Empty when it printed nothing or only claimed success.
fn tv_reason(output: &str) -> String {
    let output = output.trim();
    if output.is_empty() || output == "Success" {
        return String::new();
    }
    format!(" ({output})")
}

async fn reclaim_disabled_system_updates_inner(
    state: &AppState,
    serial: &str,
    packages: Option<Vec<String>>,
) -> Result<ReclaimUpdatesResult, String> {
    use std::time::Duration;
    use tokio::time::timeout;

    let adb = state.adb_snapshot().await;
    let reads = [
        "df -k /data",
        LIST_SYSTEM_PACKAGES_PATHS,
        super::LIST_DISABLED_PACKAGES,
        "getprop ro.build.version.sdk",
        "pm help 2>&1 | grep uninstall-system-updates",
    ];
    let out = shell_checked_batch(&*adb, serial, &reads)
        .await
        .map_err(|e| format!("Couldn't check which updates can be removed ({e})"))?;
    let sections = parse_checked_batch_raw(&out.stdout, 5)?;
    let before_kb = (sections[0].0 == 0)
        .then(|| parse_df_data_available_kb(&sections[0].1))
        .flatten();
    if sections[1].0 != 0 || sections[2].0 != 0 {
        return Err("Couldn't read the TV's system and disabled apps.".to_string());
    }
    let sdk_raw = if sections[3].0 == 0 {
        sections[3].1.as_str()
    } else {
        ""
    };
    if let Err(reason) = check_scoped_system_update_uninstall_support(sdk_raw, &sections[4].1) {
        let before_mb = before_kb.map(kb_to_mb_1dp);
        return Ok(ReclaimUpdatesResult {
            ok: false,
            reclaimed_count: 0,
            failed_count: 0,
            before_available_mb: before_mb,
            after_available_mb: before_mb,
            reclaimed_mb: Some(0.0),
            packages: Vec::new(),
            message: reason,
        });
    }
    let system_paths = parse_system_packages_with_paths(&sections[1].1);
    let disabled: HashSet<String> = parse_disabled_packages_output(&sections[2].1)
        .into_iter()
        .collect();
    let eligible: BTreeMap<String, String> =
        find_reclaimable_system_updates(&system_paths, &disabled)
            .into_iter()
            .collect();
    let roles = fresh_active_roles(state, serial).await;

    let mut outcomes: Vec<ReclaimPackageOutcome> = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    let mut seen_req = HashSet::new();

    match packages {
        Some(req) => {
            for pkg in req {
                if !seen_req.insert(pkg.clone()) {
                    continue;
                }
                if !is_valid_package_name(&pkg) {
                    outcomes.push(ReclaimPackageOutcome {
                        package: pkg.clone(),
                        ok: false,
                        data_app_removed: false,
                        remained_disabled: false,
                        message: "Skipped. Invalid app ID.".to_string(),
                    });
                    continue;
                }
                if let Safety::NeverDisable { reason, .. } = classify_safety(&pkg) {
                    outcomes.push(ReclaimPackageOutcome {
                        package: pkg.clone(),
                        ok: false,
                        data_app_removed: false,
                        remained_disabled: false,
                        message: format!("Skipped. This app is Protected. {reason}"),
                    });
                    continue;
                }
                if let Some(reason) = active_role_reason(&pkg, &roles) {
                    outcomes.push(ReclaimPackageOutcome {
                        package: pkg.clone(),
                        ok: false,
                        data_app_removed: false,
                        remained_disabled: false,
                        message: format!("Skipped. {reason}"),
                    });
                    continue;
                }
                if !eligible.contains_key(&pkg) {
                    outcomes.push(ReclaimPackageOutcome {
                        package: pkg.clone(),
                        ok: false,
                        data_app_removed: false,
                        remained_disabled: false,
                        message: "Skipped. This app no longer qualifies for update removal."
                            .to_string(),
                    });
                    continue;
                }
                targets.push(pkg);
            }
        }
        None => {
            for pkg in eligible.keys() {
                if let Some(reason) = active_role_reason(pkg, &roles) {
                    outcomes.push(ReclaimPackageOutcome {
                        package: pkg.clone(),
                        ok: false,
                        data_app_removed: false,
                        remained_disabled: false,
                        message: format!("Skipped. {reason}"),
                    });
                    continue;
                }
                targets.push(pkg.clone());
            }
        }
    }

    if targets.is_empty() && outcomes.is_empty() {
        let before_mb = before_kb.map(kb_to_mb_1dp);
        return Ok(ReclaimUpdatesResult {
            ok: true,
            reclaimed_count: 0,
            failed_count: 0,
            before_available_mb: before_mb,
            after_available_mb: before_mb,
            reclaimed_mb: Some(0.0),
            packages: outcomes,
            message: "No updates found for disabled preinstalled apps.".to_string(),
        });
    }

    for pkg in targets {
        // Atomic batch: immediately re-disable after uninstall-system-updates
        // because Android silently re-enables the base system package.
        let cmds = [
            format!("pm uninstall-system-updates {pkg} 2>&1"),
            format!("pm disable-user --user 0 {pkg} 2>&1"),
            format!("pm path {pkg} 2>&1"),
            format!("pm list packages -d --user 0 {pkg} 2>&1"),
        ];
        let refs: Vec<&str> = cmds.iter().map(String::as_str).collect();
        match shell_checked_batch(&*adb, serial, &refs).await {
            Ok(res) => {
                match parse_checked_batch_raw(&res.stdout, 4) {
                    Ok(sec) => {
                        let data_app_removed = has_data_app_path(&sec[2].1) == Some(false);
                        let remained_disabled = parse_disabled_packages_output(&sec[3].1)
                            .iter()
                            .any(|p| p == &pkg);
                        let ok = data_app_removed && remained_disabled;
                        let message = match (data_app_removed, remained_disabled) {
                            (true, true) => "Update removed. App is disabled.".to_string(),
                            (true, false) => {
                                let reason = tv_reason(&sec[1].1);
                                format!("Update removed. Couldn't confirm the app is disabled{reason}. Check it in Apps.")
                            }
                            (false, true) => {
                                let reason = tv_reason(&sec[0].1);
                                format!("Couldn't confirm the update was removed{reason}. App is disabled.")
                            }
                            (false, false) => {
                                let reason = tv_reason(&sec[0].1);
                                format!("Couldn't verify the update or app status{reason}. Check it in Apps.")
                            }
                        };
                        outcomes.push(ReclaimPackageOutcome {
                            package: pkg,
                            ok,
                            data_app_removed,
                            remained_disabled,
                            message,
                        });
                    }
                    Err(e) => {
                        outcomes.push(ReclaimPackageOutcome {
                            package: pkg,
                            ok: false,
                            data_app_removed: false,
                            remained_disabled: false,
                            message: format!(
                                "Couldn't confirm the result ({e}). Check this app in Apps."
                            ),
                        });
                    }
                }
            }
            Err(e) => {
                outcomes.push(ReclaimPackageOutcome {
                    package: pkg,
                    ok: false,
                    data_app_removed: false,
                    remained_disabled: false,
                    message: format!("Couldn't confirm the result ({e}). Check this app in Apps."),
                });
            }
        }
    }

    let after_kb = match timeout(Duration::from_secs(10), adb.shell(serial, "df -k /data")).await {
        Ok(Ok(out)) if out.success() => parse_df_data_available_kb(&out.stdout),
        _ => None,
    };
    let (before_available_mb, after_available_mb, reclaimed_mb) = mb_delta(before_kb, after_kb);
    let reclaimed_count = outcomes.iter().filter(|p| p.ok).count() as u32;
    let failed_count = outcomes.iter().filter(|p| !p.ok).count() as u32;
    let total = outcomes.len();
    let ok = failed_count == 0;
    let space_note = match reclaimed_mb {
        Some(d) if d > 0.0 => format!(" {d:.1} MB freed."),
        Some(_) => " No extra space was available right away.".to_string(),
        None => " Couldn't measure the space freed.".to_string(),
    };
    let message = if failed_count == 0 {
        if reclaimed_count == 1 {
            format!("Removed updates from 1 app. It is disabled.{space_note}")
        } else {
            format!("Removed updates from {reclaimed_count} apps. All are disabled.{space_note}")
        }
    } else if reclaimed_count > 0 {
        format!("Finished {reclaimed_count} of {total} apps.{space_note} Check the results below.")
    } else {
        "Couldn't finish any of the selected apps. Check the results below.".to_string()
    };

    Ok(ReclaimUpdatesResult {
        ok,
        reclaimed_count,
        failed_count,
        before_available_mb,
        after_available_mb,
        reclaimed_mb,
        packages: outcomes,
        message,
    })
}

/// Permission names share the package-name character set; reuse the setting-key
/// allowlist so neither value can carry shell metacharacters into the command.
fn is_valid_permission(permission: &str) -> bool {
    crate::commands::is_valid_setting_key(permission)
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PermissionState {
    Granted,
    Revoked,
    /// Package not installed, or it doesn't declare the permission.
    Missing,
}

/// `app_permission_state` — is `permission` granted to `package` right now?
/// Reads `dumpsys package <pkg>`. Used by the Tweaks "disable the Assistant
/// button" toggle (revoking RECORD_AUDIO from Google's search app).
#[tauri::command]
pub async fn app_permission_state(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    permission: String,
) -> Result<PermissionState, String> {
    app_permission_state_impl(state.inner(), &serial, &package, &permission).await
}

pub async fn app_permission_state_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    permission: &str,
) -> Result<PermissionState, String> {
    if !is_valid_package_name(package) || !is_valid_permission(permission) {
        return Ok(PermissionState::Missing);
    }
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(serial, &format!("dumpsys package {package}"))
        .await
        .map_err(|e| format!("dumpsys package {package}: {e}"))?;
    Ok(match parse_permission_granted(&out.stdout, permission) {
        Some(true) => PermissionState::Granted,
        Some(false) => PermissionState::Revoked,
        None => PermissionState::Missing,
    })
}

/// `set_app_permission` — `pm grant`/`pm revoke <pkg> <permission>`. Reversible.
/// Powers the Assistant-button toggle; the safety gate that matters for disable
/// doesn't apply (revoking one runtime permission can't brick the device), but
/// inputs are still validated so nothing reaches the shell unchecked.
#[tauri::command]
pub async fn set_app_permission(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    permission: String,
    grant: bool,
) -> Result<ActionResult, String> {
    set_app_permission_impl(state.inner(), &serial, &package, &permission, grant).await
}

pub async fn set_app_permission_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    permission: &str,
    grant: bool,
) -> Result<ActionResult, String> {
    if !is_valid_package_name(package) || !is_valid_permission(permission) {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing: invalid package/permission ({package:?}, {permission:?})"),
            partial: false,
        });
    }
    state.require_pro(Feature::AppPermissionWrite)?;
    let verb = if grant { "grant" } else { "revoke" };
    run(state, serial, &format!("pm {verb} {package} {permission}")).await
}

/// `set_app_op` — `appops set <pkg> <op> allow|deny`. Unlike `pm revoke`,
/// `appops deny` blocks the operation silently without triggering Android's
/// re-grant dialog. Powers the Assistant-button toggle.
#[tauri::command]
pub async fn set_app_op(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    op: String,
    allow: bool,
) -> Result<ActionResult, String> {
    set_app_op_impl(state.inner(), &serial, &package, &op, allow).await
}

pub async fn set_app_op_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    op: &str,
    allow: bool,
) -> Result<ActionResult, String> {
    if !is_valid_package_name(package) {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing: invalid package ({package:?})"),
            partial: false,
        });
    }
    if !op.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || op.is_empty() {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing: invalid op ({op:?})"),
            partial: false,
        });
    }
    state.require_pro(Feature::AppPermissionWrite)?;
    let mode = if allow { "allow" } else { "deny" };
    run(
        state,
        serial,
        &format!("cmd appops set {package} {op} {mode}"),
    )
    .await
}

/// `get_app_op` — reads the current appops mode for `<pkg> <op>`.
/// Returns `"allow"`, `"deny"`, `"ignore"`, `"default"`, or `"missing"`.
#[tauri::command]
pub async fn get_app_op(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    op: String,
) -> Result<String, String> {
    get_app_op_impl(state.inner(), &serial, &package, &op).await
}

pub async fn get_app_op_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    op: &str,
) -> Result<String, String> {
    if !is_valid_package_name(package)
        || !op.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || op.is_empty()
    {
        return Ok("missing".to_string());
    }
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(serial, &format!("cmd appops get {package} {op}"))
        .await
        .map_err(|e| format!("cmd appops get: {e}"))?;
    let stdout = out.stdout.trim().to_lowercase();
    if stdout.contains("allow") {
        Ok("allow".to_string())
    } else if stdout.contains("deny") {
        Ok("deny".to_string())
    } else if stdout.contains("ignore") {
        Ok("ignore".to_string())
    } else if stdout.contains("default") {
        Ok("default".to_string())
    } else {
        Ok("missing".to_string())
    }
}

fn is_adb_transport_nonzero(stderr: &str) -> bool {
    let trimmed = stderr.trim();
    trimmed.starts_with("error:")
        || trimmed.starts_with("adb: error:")
        || trimmed.contains("protocol fault")
        || trimmed.contains("device offline")
        || trimmed.contains("device still authorizing")
        || trimmed.contains("unauthorized")
}

async fn run_device_shell(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    cmd: &str,
    timeout_secs: u64,
) -> Result<crate::adb::AdbOutput, String> {
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs),
        adb.shell(serial, cmd),
    )
    .await
    .map_err(|_| format!("{cmd}: adb command timed out after {timeout_secs}s"))?;

    match res {
        Ok(out) => Ok(out),
        Err(crate::adb::AdbError::NonZeroExit { code, stderr })
            if !is_adb_transport_nonzero(&stderr) =>
        {
            Ok(crate::adb::AdbOutput {
                stdout: String::new(),
                stderr,
                exit_code: code,
            })
        }
        Err(e) => Err(format!("{cmd}: {e}")),
    }
}

fn is_global_appop_abort(stdout: &str, stderr: &str) -> bool {
    let lower = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    lower.contains("unknown package")
        || lower.contains("securityexception")
        || lower.contains("permission denial")
        || lower.contains("can't find service: appops")
        || lower.contains("cmd: can't find service")
        || lower.contains("unknown command")
        || lower.contains("no shell command implementation")
}

async fn read_background_state(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
) -> Result<BackgroundRestrictionState, String> {
    let mut ops = Vec::with_capacity(STRICT_BACKGROUND_OPS.len());
    for (idx, op) in STRICT_BACKGROUND_OPS.iter().enumerate() {
        let out = run_device_shell(
            adb,
            serial,
            &format!("cmd appops get --user 0 {package} {op}"),
            10,
        )
        .await?;
        let mode = parse_appop_mode(op, &out.stdout, &out.stderr, out.exit_code);
        let global_abort = idx == 0 && is_global_appop_abort(&out.stdout, &out.stderr);
        ops.push(BackgroundOpStatus {
            op: (*op).to_string(),
            mode,
        });
        if global_abort {
            for rem in &STRICT_BACKGROUND_OPS[idx + 1..] {
                ops.push(BackgroundOpStatus {
                    op: (*rem).to_string(),
                    mode,
                });
            }
            break;
        }
    }
    Ok(classify_restriction_state(package, ops))
}

/// `app_background_state` — read the background-restriction appops state
/// (`RUN_ANY_IN_BACKGROUND`, `RUN_IN_BACKGROUND`, `WAKE_LOCK`, `START_FOREGROUND`)
/// for `package` via `cmd appops get`.
#[tauri::command]
pub async fn app_background_state(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<BackgroundRestrictionState, String> {
    app_background_state_impl(state.inner(), &serial, &package).await
}

pub(crate) async fn app_background_state_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<BackgroundRestrictionState, String> {
    if !is_valid_appop_package(package) {
        return Err(format!(
            "Refusing to query invalid package name: {package:?}"
        ));
    }
    let adb = state.adb_snapshot().await;
    read_background_state(&*adb, serial, package).await
}

/// `set_app_background_restriction` — apply `keep_asleep`, `strict`, or `reset`
/// via `cmd appops set` (plus `am kill` on `strict`), gated by `engine::safety`
/// for restrictions and mandatory `cmd appops get` readback verification.
#[tauri::command]
pub async fn set_app_background_restriction(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    mode: BackgroundRestrictionMode,
) -> Result<BackgroundRestrictionResult, String> {
    set_app_background_restriction_impl(state.inner(), &serial, &package, mode).await
}

enum AppopWriteOutcome {
    Unsupported,
    Ok,
    Failed { global_abort: bool },
}

async fn apply_single_appop_set(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    op: &str,
    op_value: &str,
    write_unsupported: &mut Vec<String>,
    write_errors: &mut Vec<(String, String)>,
) -> Result<AppopWriteOutcome, String> {
    let out = run_device_shell(
        adb,
        serial,
        &format!("cmd appops set --user 0 {package} {op} {op_value}"),
        10,
    )
    .await?;

    if is_appop_unsupported_output(&out.stdout, &out.stderr) {
        write_unsupported.push(op.to_string());
        return Ok(AppopWriteOutcome::Unsupported);
    }

    let combined = out.combined();
    let trimmed = combined.trim();
    if out.exit_code.is_some_and(|c| c != 0) || out.shell_reported_failure() {
        let msg = if trimmed.is_empty() {
            "non-zero exit".to_string()
        } else {
            trimmed.to_string()
        };
        write_errors.push((op.to_string(), msg));
        return Ok(AppopWriteOutcome::Failed {
            global_abort: is_global_appop_abort(&out.stdout, &out.stderr),
        });
    }

    Ok(AppopWriteOutcome::Ok)
}

pub(crate) async fn set_app_background_restriction_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    mode: BackgroundRestrictionMode,
) -> Result<BackgroundRestrictionResult, String> {
    if !is_valid_appop_package(package) {
        return Ok(BackgroundRestrictionResult {
            ok: false,
            partial: false,
            message: format!("Refusing to act on invalid package name: {package:?}"),
            state: None,
            unsupported_ops: vec![],
        });
    }

    if mode != BackgroundRestrictionMode::Reset {
        if let Some(reason) = restriction_refusal_reason(package, &ActiveRoles::default()) {
            return Ok(BackgroundRestrictionResult {
                ok: false,
                partial: false,
                message: format!("Refusing to restrict {package}: {reason}"),
                state: None,
                unsupported_ops: vec![],
            });
        }
    }

    state.require_pro(Feature::AppPermissionWrite)?;

    if mode != BackgroundRestrictionMode::Reset {
        let roles = fresh_active_roles(state, serial).await;
        if let Some(reason) = restriction_refusal_reason(package, &roles) {
            return Ok(BackgroundRestrictionResult {
                ok: false,
                partial: false,
                message: format!("Refusing to restrict {package}: {reason}"),
                state: None,
                unsupported_ops: vec![],
            });
        }
    }

    let adb = state.adb_snapshot().await;
    let (target_ops, op_value) = target_ops_for_mode(mode);
    let mut write_unsupported: Vec<String> = Vec::new();
    let mut write_errors: Vec<(String, String)> = Vec::new();
    let mut any_set_attempted = false;

    for (idx, op) in target_ops.iter().enumerate() {
        match apply_single_appop_set(
            &*adb,
            serial,
            package,
            op,
            op_value,
            &mut write_unsupported,
            &mut write_errors,
        )
        .await?
        {
            AppopWriteOutcome::Unsupported => {
                // Do not mutate secondary ops when Android lacks RUN_ANY_IN_BACKGROUND (API < 28).
                if mode != BackgroundRestrictionMode::Reset && *op == "RUN_ANY_IN_BACKGROUND" {
                    break;
                }
            }
            AppopWriteOutcome::Failed { global_abort } => {
                any_set_attempted = true;
                if idx == 0 && global_abort {
                    break;
                }
            }
            AppopWriteOutcome::Ok => {
                any_set_attempted = true;
            }
        }
    }

    if any_set_attempted {
        // Persist in-memory appops settings across reboots; unsupported on some older ROMs.
        let _ = run_device_shell(&*adb, serial, "cmd appops write-settings", 5).await;
    }

    let mut after_state = read_background_state(&*adb, serial, package).await?;
    if mode == BackgroundRestrictionMode::KeepAsleep {
        let run_any_ignored = after_state
            .ops
            .iter()
            .any(|o| o.op == "RUN_ANY_IN_BACKGROUND" && o.mode == AppOpMode::Ignore);
        let secondary_restricted: Vec<String> = if run_any_ignored {
            after_state
                .ops
                .iter()
                .filter(|o| {
                    o.op != "RUN_ANY_IN_BACKGROUND"
                        && matches!(o.mode, AppOpMode::Ignore | AppOpMode::Deny)
                })
                .map(|o| o.op.clone())
                .collect()
        } else {
            Vec::new()
        };
        if !secondary_restricted.is_empty() {
            for op in &secondary_restricted {
                let _ = apply_single_appop_set(
                    &*adb,
                    serial,
                    package,
                    op,
                    "default",
                    &mut write_unsupported,
                    &mut write_errors,
                )
                .await?;
            }
            let _ = run_device_shell(&*adb, serial, "cmd appops write-settings", 5).await;
            after_state = read_background_state(&*adb, serial, package).await?;
        }
    }

    let (mut ok, mut partial, unsupported_ops, mut message) =
        verify_restriction_readback(mode, &after_state, &write_unsupported, &write_errors);

    if mode == BackgroundRestrictionMode::Strict && (ok || partial) {
        let kill_out =
            run_device_shell(&*adb, serial, &format!("am kill --user 0 {package}"), 10).await?;
        if kill_out.exit_code.is_some_and(|c| c != 0) || kill_out.shell_reported_failure() {
            ok = false;
            partial = true;
            let detail = super::verification::failure_text(&kill_out);
            message.push_str(&format!(
                " Background restrictions applied, but am kill failed: {detail}."
            ));
        } else if ok && unsupported_ops.is_empty() {
            message = format!(
                "Applied strict background block for {package} and stopped background processes."
            );
        }
    }

    Ok(BackgroundRestrictionResult {
        ok,
        partial,
        message,
        state: Some(after_state),
        unsupported_ops,
    })
}

/// `boot_packages` — read packages declaring `BOOT_COMPLETED` receivers via
/// `cmd package query-receivers --user 0 --components -a android.intent.action.BOOT_COMPLETED`.
#[tauri::command]
pub async fn boot_packages(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<String>, String> {
    boot_packages_impl(state.inner(), &serial).await
}

pub(crate) async fn boot_packages_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<String>, String> {
    let adb = state.adb_snapshot().await;
    let out = run_device_shell(
        &*adb,
        serial,
        "cmd package query-receivers --user 0 --components -a android.intent.action.BOOT_COMPLETED",
        15,
    )
    .await?;
    check_boot_receivers_error(&out.stdout, &out.stderr, out.exit_code)?;
    Ok(parse_boot_receivers(&out.stdout))
}

/// `recent_background_packages` — summarize packages with recent background
/// process activity from `dumpsys procstats --hours 3`.
#[tauri::command]
pub async fn recent_background_packages(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<RecentBackgroundApp>, String> {
    recent_background_packages_impl(state.inner(), &serial).await
}

pub(crate) async fn recent_background_packages_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<RecentBackgroundApp>, String> {
    let adb = state.adb_snapshot().await;
    let out = run_device_shell(&*adb, serial, "dumpsys procstats --hours 3", 15).await?;
    check_procstats_error(&out.stdout, &out.stderr, out.exit_code)?;
    Ok(parse_procstats_recent(&out.stdout))
}

/// Decode a `pm uninstall` failure into a user-readable hint. Mirrors v1's
/// `Get-UninstallErrorReason` (§16.6). Returns `None` when nothing matches
/// so the caller can fall back to the raw output.
pub fn decode_uninstall_error(stdout: &str) -> Option<&'static str> {
    if let Some(hint) = decode_pm_refusal(stdout) {
        return Some(hint);
    }
    if stdout.contains("Broken pipe") {
        return Some("Protected system app — cannot be removed. Try Disable instead.");
    }
    if stdout.contains("DELETE_FAILED_INTERNAL_ERROR") {
        return Some("Internal error — the app may be running. Reboot the device and retry.");
    }
    if stdout.contains("DELETE_FAILED_DEVICE_POLICY_MANAGER") {
        return Some("Blocked by device policy manager (work profile / admin).");
    }
    if stdout.contains("DELETE_FAILED_OWNER_BLOCKED") {
        return Some("Blocked — app is owned by another user or profile.");
    }
    None
}

/// Refusals a TV's own firmware or package manager gives to `pm uninstall`,
/// `pm disable-user` and `pm enable`, in plain words. `None` for anything else.
pub fn decode_pm_refusal(output: &str) -> Option<&'static str> {
    // Some vendor builds (TCL, Xiaomi) protect their own apps this way.
    if output.contains("is a core application") {
        return Some("This TV's firmware marks this app as a core app and refuses to remove it.");
    }
    if output.contains("This command is illegal") {
        return Some("This TV's firmware refuses this change for this app.");
    }
    // Fire OS marks system apps (such as Amazon's launcher or OTA updater)
    // as protected packages and refuses `pm disable-user` / `pm enable`.
    let lower = output.to_ascii_lowercase();
    if lower.contains("cannot disable a protected package")
        || lower.contains("cannot enable a protected package")
    {
        return Some(
            "This TV's firmware marks this app as a protected package and refuses to change it.",
        );
    }
    // Android lets ADB re-enable only what a user disabled. A package the
    // system or the TV maker disabled stays off.
    if output.contains("Shell cannot change component state") {
        return Some(
            "Android doesn't let ADB re-enable this app: it was turned off by the TV's system, not by a user.",
        );
    }
    None
}

/// A failed result with [`decode_pm_refusal`]'s explanation appended.
fn with_refusal_hint(mut result: ActionResult) -> ActionResult {
    if !result.ok {
        if let Some(hint) = decode_pm_refusal(&result.message) {
            result.message = format!("{}\n→ {hint}", result.message.trim());
        }
    }
    result
}

/// `cmd` couldn't reach the package manager service; a moment later it can.
const PACKAGE_SERVICE_FAILED: &str = "Failure calling service package";

/// `uninstall_package` — `pm uninstall --user 0 <pkg>`. Semi-reversible via
/// `cmd package install-existing` (if the APK is still on /system) or the
/// Play Store.
///
/// Same NEVER_DISABLE refusal as `disable_package` — uninstalling these has
/// the same brick risk as disabling them, and is less reversible.
#[tauri::command]
pub async fn uninstall_package(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    uninstall_package_impl(state.inner(), &serial, &package).await
}

pub(crate) async fn uninstall_package_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(package) {
        return Ok(rejection);
    }
    if let Safety::NeverDisable { reason, .. } = classify_safety(package) {
        return Ok(ActionResult {
            ok: false,
            message: format!("Refusing to uninstall {package}: {reason}"),
            partial: false,
        });
    }
    // Uninstalling the only enabled launcher strands the TV without a Home
    // screen exactly as disabling it does.
    state.require_pro(Feature::CuratedDebloat)?;
    if let Err(refusal) = guard_active_roles(state, serial, package, "uninstall").await {
        return Ok(refusal);
    }
    if let Err(refusal) = guard_last_home_handler(state, serial, package, "uninstall").await {
        return Ok(refusal);
    }
    let mut result = run(state, serial, &format!("pm uninstall --user 0 {package}")).await?;
    // Already gone for user 0: what was asked for is true, so the app list
    // marks it removed instead of showing an error.
    if !result.ok && result.message.contains("not installed for") {
        return Ok(ActionResult {
            ok: true,
            message: format!("{package} was already removed for this user."),
            partial: false,
        });
    }
    if !result.ok {
        if let Some(hint) = decode_uninstall_error(&result.message) {
            result.message = format!("{}\n→ {hint}", result.message.trim());
        }
    }
    Ok(result)
}

/// Bring an existing APK back for the same user App List reads and removes.
#[tauri::command]
pub async fn reinstall_existing(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    reinstall_existing_impl(state.inner(), &serial, &package).await
}

async fn reinstall_existing_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(package) {
        return Ok(rejection);
    }
    // Android otherwise uses the foreground profile, which can differ from user 0.
    run(
        state,
        serial,
        &format!("cmd package install-existing --user 0 {package}"),
    )
    .await
}

/// `open_play_store` — launch the Play Store detail page for `package` on the
/// device. Use when an app was fully uninstalled and isn't available via
/// `install-existing` (third-party apps, or system apps wiped from /data).
///
/// The package is interpolated into a URL passed to `am start`, so only a
/// well-formed package name is accepted.
#[tauri::command]
pub async fn open_play_store(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    if let Some(rejection) = reject_invalid_package(&package) {
        return Ok(rejection);
    }
    run(
        &state,
        &serial,
        &format!("am start -a android.intent.action.VIEW -d market://details?id={package}"),
    )
    .await
}

/// A nonzero exit whose text is the TV's own answer (`pm` / `cmd` print
/// `Failure [...]`, an Exception or a vendor `Warning!`), rather than adb
/// failing to reach it ("error: closed", a lost connection).
fn device_reply(text: &str) -> bool {
    let text = text.trim();
    !text.starts_with("error:")
        && (text.contains("Failure")
            || text.contains("Exception")
            || text.contains("Security exception")
            || text.contains("Warning!")
            || text.starts_with("Error")
            || decode_pm_refusal(text).is_some())
}

/// The TV's system, not one app, is in trouble: `system_server` died
/// (DeadObject/DeadSystem) or the package service still can't be reached.
fn system_unhealthy(text: &str) -> bool {
    text.contains("DeadObjectException")
        || text.contains("DeadSystemException")
        || text.contains(PACKAGE_SERVICE_FAILED)
        || text.contains("Can't find service: package")
}

fn unhealthy_hint(cmd: &str, detail: &str) -> &'static str {
    if !detail.contains(PACKAGE_SERVICE_FAILED) {
        return "The TV's system stopped responding. Check the TV before changing more apps.";
    }
    // v1 read this Broken pipe as a protected app; it can be either.
    if cmd.starts_with("pm uninstall") {
        "The package manager stopped responding. If this keeps happening, the TV's firmware may \
         protect this app: try Disable instead."
    } else {
        "The package manager stopped responding. If this keeps happening, the TV's firmware may \
         protect this app."
    }
}

async fn run(state: &AppState, serial: &str, cmd: &str) -> Result<ActionResult, String> {
    let adb = state.adb_snapshot().await;
    let mut reply = adb.shell(serial, cmd).await;
    let transient = |reply: &crate::adb::AdbResult<crate::adb::AdbOutput>| match reply {
        Ok(out) => out.combined().contains(PACKAGE_SERVICE_FAILED),
        Err(crate::adb::AdbError::NonZeroExit { stderr, .. }) => {
            stderr.contains(PACKAGE_SERVICE_FAILED)
        }
        Err(_) => false,
    };
    // The package service call failed before doing anything; one retry
    // usually reaches it. `pm` writes are idempotent, so this is safe.
    if transient(&reply) {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        reply = adb.shell(serial, cmd).await;
    }
    // With the shell protocol a `pm` failure is a nonzero exit; it is still
    // the TV's answer, and reads like the same failure printed with exit 0.
    // Optimize stops further removals only when a call fails outright, so a
    // TV whose system is in trouble must stay an error, never a result.
    let unhealthy = match &reply {
        Ok(out) => system_unhealthy(&out.combined()),
        Err(crate::adb::AdbError::NonZeroExit { stderr, .. }) => system_unhealthy(stderr),
        Err(_) => false,
    };
    if unhealthy {
        let detail = match &reply {
            Ok(out) => super::verification::failure_text(out),
            Err(e) => e.to_string(),
        };
        return Err(format!(
            "{cmd}: {detail}\n→ {}",
            unhealthy_hint(cmd, &detail)
        ));
    }
    let out = match reply {
        Ok(out) => out,
        Err(crate::adb::AdbError::NonZeroExit { code, stderr }) if device_reply(&stderr) => {
            crate::adb::AdbOutput {
                stdout: String::new(),
                stderr,
                exit_code: code,
            }
        }
        Err(e) => return Err(format!("{cmd}: {e}")),
    };
    let ok = super::verification::succeeded(&out);
    let output = out.combined();
    let message = if ok {
        if output.trim().is_empty() {
            "(no output)".to_string()
        } else {
            output.trim().to_string()
        }
    } else {
        format!(
            "Command failed: {}",
            super::verification::failure_text(&out)
        )
    };
    Ok(ActionResult {
        ok,
        message,
        partial: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::checked_batch_command;

    #[tokio::test]
    async fn reinstall_targets_the_profile_shown_in_app_list() {
        use crate::adb::batch::{BATCH_SEPARATOR, BATCH_STATUS};
        use crate::commands::test_support::{state_with, MockAdb};

        let package = "com.google.android.videos";
        let inventory =
            checked_batch_command(&["pm list packages --user 0", "pm list packages -d --user 0"]);
        let reinstall = format!("cmd package install-existing --user 0 {package}");
        let mock = MockAdb::default()
            .on_shell(
                &inventory,
                &format!("package:com.android.settings\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n{BATCH_STATUS}0\n"),
            )
            .on_shell(&reinstall, &format!("Package {package} installed for user: 0"));
        let calls = mock.shell_log();
        let state = state_with(mock);

        let states = package_states_impl(&state, "serial", vec![package.to_string()])
            .await
            .unwrap();
        assert_eq!(states[package], PackageState::Missing);
        let restored = reinstall_existing_impl(&state, "serial", package)
            .await
            .unwrap();
        assert!(restored.ok, "{}", restored.message);
        assert_eq!(calls.lock().unwrap().as_slice(), [inventory, reinstall]);
    }

    #[tokio::test]
    async fn user_installed_packages_reads_third_party_for_user_zero_or_fails() {
        use crate::adb::batch::BATCH_STATUS;
        use crate::commands::test_support::{state_with, MockAdb};
        let mock = MockAdb::default().on_shell(
            "pm list packages -3",
            &format!("package:com.netflix.ninja\npackage:com.example.sideload\n{BATCH_STATUS}0\n"),
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        assert_eq!(
            user_installed_packages_impl(&state, "serial")
                .await
                .unwrap(),
            ["com.netflix.ninja", "com.example.sideload"]
        );
        assert!(log.lock().unwrap()[0].contains("(pm list packages -3 --user 0)"));
        // A failed or cut-off read is an error, never "nothing user-installed".
        for output in [format!("{BATCH_STATUS}1\n"), "package:com.a\n".to_string()] {
            let state = state_with(MockAdb::default().on_shell("pm list packages -3", &output));
            assert!(user_installed_packages_impl(&state, "serial")
                .await
                .is_err());
        }
    }

    /// The catalog lookup is wiring, not engine: an engine-level test passes
    /// even if `safety_info` ignores the app lists, so this one goes through
    /// the real command path with the real shipped catalog in state.
    #[test]
    fn safety_info_consults_the_shipped_catalog() {
        let state = AppState::new(
            std::sync::Arc::new(crate::commands::test_support::MockAdb::default()),
            crate::commands::loader::load_embedded_app_lists().expect("lists parse"),
            std::env::temp_dir(),
        );

        match safety_for(&state, "com.android.gallery3d") {
            Safety::Safe { source, .. } => {
                assert_eq!(source, crate::engine::SafetySource::ReviewedCatalog)
            }
            other => panic!("a curated app reported {other:?}"),
        }
        assert!(
            matches!(
                safety_for(&state, "com.google.android.tvlauncher"),
                Safety::HighRisk { .. }
            ),
            "the stock launcher must read as HighRisk, not Unknown"
        );
        assert!(matches!(
            safety_for(&state, "com.android.systemui"),
            Safety::NeverDisable { .. }
        ));
        assert!(matches!(
            safety_for(&state, "com.random.sideloaded.apk"),
            Safety::Unknown { .. }
        ));
    }

    #[test]
    fn a_process_with_a_name_suffix_is_classified_as_its_package() {
        assert!(matches!(
            process_safety_info("com.android.systemui:screenshot".into()),
            Safety::NeverDisable { .. }
        ));
        assert!(matches!(
            process_safety_info("com.android.systemui".into()),
            Safety::NeverDisable { .. }
        ));
    }

    #[tokio::test]
    async fn a_never_disable_package_is_refused_before_any_device_write() {
        const PROTECTED: &str = "com.android.systemui";
        let mock = crate::commands::test_support::MockAdb::default();
        let log = mock.shell_log();
        let state = crate::commands::test_support::state_with(mock);
        let disabled = disable_package_impl(&state, "serial", PROTECTED)
            .await
            .unwrap();
        assert!(!disabled.ok, "{}", disabled.message);
        let removed = uninstall_package_impl(&state, "serial", PROTECTED)
            .await
            .unwrap();
        assert!(!removed.ok, "{}", removed.message);
        let calls = log.lock().unwrap();
        assert!(
            !calls
                .iter()
                .any(|c| c.contains("pm disable") || c.contains("pm uninstall")),
            "{calls:?}"
        );
    }

    /// Unknown has to keep meaning something. It is the signal that a package
    /// is unrecognised, and it stops signalling anything if it is the answer
    /// for everything.
    #[test]
    fn unknown_is_not_the_answer_for_curated_apps() {
        let bundle = crate::commands::loader::load_embedded_app_lists().expect("lists parse");
        let packages: Vec<String> = bundle
            .common
            .iter()
            .chain(bundle.shield.iter())
            .chain(bundle.googletv.iter())
            .map(|e| e.package.clone())
            .collect();
        let total = packages.len();
        let state = AppState::new(
            std::sync::Arc::new(crate::commands::test_support::MockAdb::default()),
            bundle,
            std::env::temp_dir(),
        );
        let unknown: Vec<&String> = packages
            .iter()
            .filter(|p| matches!(safety_for(&state, p), Safety::Unknown { .. }))
            .collect();
        assert!(
            unknown.is_empty(),
            "{} of {total} curated apps still report Unknown: {unknown:?}",
            unknown.len()
        );
    }

    /// A memory row is a process name, not a verified package. It must never
    /// inherit a curated "safe to remove" verdict just because the string
    /// happens to match a catalogued app — that is the identity claim the
    /// memory table explicitly refuses to make.
    #[test]
    fn a_process_name_never_inherits_a_catalog_verdict() {
        for process in [
            "com.netflix.ninja",
            "com.google.android.youtube.tv",
            "com.google.android.tvlauncher",
            "com.nvidia.tegrazone3",
        ] {
            let verdict = process_safety_info(process.to_string());
            assert!(
                !matches!(verdict, Safety::Safe { .. }),
                "{process} inherited a catalog verdict as a process name: {verdict:?}"
            );
        }
    }

    /// The rule tables still apply to process names — they only ever make a
    /// verdict more conservative, which is what a diagnostics table wants.
    #[test]
    fn a_process_that_looks_protected_is_still_flagged() {
        assert!(matches!(
            process_safety_info("com.android.systemui".to_string()),
            Safety::NeverDisable { .. }
        ));
    }

    /// Shaped after a real Shield: Projectivy is HOME and the stock launcher
    /// has been disabled, so the only other handler is the settings fallback.
    fn home_handlers(pkgs: &[&str]) -> String {
        pkgs.iter()
            .map(|p| format!("  packageName={p}\n"))
            .collect()
    }

    #[tokio::test]
    async fn disabling_the_only_launcher_is_refused_from_the_app_list() {
        use crate::commands::test_support::{state_with, MockAdb};
        let mock = MockAdb::default().on_shell(
            "category.HOME",
            &home_handlers(&["com.spocky.projengmenu", "com.android.tv.settings"]),
        );
        let log = mock.shell_log();
        let state = state_with(mock);

        let result = disable_package_impl(&state, "serial", "com.spocky.projengmenu")
            .await
            .unwrap();

        assert!(!result.ok, "{}", result.message);
        assert!(result.message.contains("only enabled launcher"));
        let issued = log.lock().unwrap().clone();
        assert!(
            !issued.iter().any(|c| c.contains("pm disable-user")),
            "the disable must not reach the device: {issued:?}"
        );
    }

    #[tokio::test]
    async fn uninstalling_the_only_launcher_is_refused_too() {
        use crate::commands::test_support::{state_with, MockAdb};
        let mock = MockAdb::default().on_shell(
            "category.HOME",
            &home_handlers(&["com.spocky.projengmenu", "com.android.tv.settings"]),
        );
        let log = mock.shell_log();
        let state = state_with(mock);

        let result = uninstall_package_impl(&state, "serial", "com.spocky.projengmenu")
            .await
            .unwrap();

        assert!(!result.ok, "{}", result.message);
        assert!(result.message.contains("Refusing to uninstall"));
        let issued = log.lock().unwrap().clone();
        assert!(
            !issued.iter().any(|c| c.contains("pm uninstall")),
            "the uninstall must not reach the device: {issued:?}"
        );
    }

    #[tokio::test]
    async fn uninstalling_a_launcher_is_allowed_while_another_remains() {
        use crate::commands::test_support::{state_with, MockAdb};
        let state = state_with(MockAdb::default().on_shell(
            "category.HOME",
            &home_handlers(&[
                "com.spocky.projengmenu",
                "com.google.android.tvlauncher",
                "com.android.tv.settings",
            ]),
        ));

        let result = uninstall_package_impl(&state, "serial", "com.spocky.projengmenu")
            .await
            .unwrap();

        assert!(result.ok, "{}", result.message);
    }

    #[test]
    fn every_custom_launcher_is_named_as_a_launcher_not_unknown() {
        let state = crate::commands::test_support::state_with(
            crate::commands::test_support::MockAdb::default(),
        );
        for entry in &crate::commands::loader::launchers().custom {
            match safety_for(&state, &entry.package) {
                Safety::Caution { source, reason } => {
                    assert_eq!(
                        source,
                        crate::engine::SafetySource::LauncherList,
                        "{}",
                        entry.package
                    );
                    assert!(reason.contains("Home screen"), "{reason}");
                }
                other => panic!("{} should be a launcher, got {other:?}", entry.package),
            }
        }
    }

    #[tokio::test]
    async fn disabling_a_launcher_is_allowed_while_another_remains() {
        use crate::commands::test_support::{state_with, MockAdb};
        let state = state_with(MockAdb::default().on_shell(
            "category.HOME",
            &home_handlers(&[
                "com.spocky.projengmenu",
                "com.google.android.tvlauncher",
                "com.android.tv.settings",
            ]),
        ));

        let result = disable_package_impl(&state, "serial", "com.spocky.projengmenu")
            .await
            .unwrap();

        assert!(result.ok, "{}", result.message);
    }

    fn roles_reply(keyboard: &str, webview: &str) -> String {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        format!("{keyboard}\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n{webview}\n{BATCH_STATUS}0\n")
    }

    const WEBVIEW_DUMP: &str =
        "Current WebView Update Service state\n  Current WebView package (name, version): (com.android.chrome, 120.0)\n";

    #[tokio::test]
    async fn the_selected_keyboard_and_webview_are_refused_at_mutation_time() {
        use crate::commands::test_support::{state_with, MockAdb};
        for (package, needle) in [
            ("com.example.keyboard", "keyboard in use"),
            ("com.android.chrome", "WebView in use"),
        ] {
            let mock = MockAdb::default().on_shell(
                "default_input_method",
                &roles_reply("com.example.keyboard/.KeyboardService", WEBVIEW_DUMP),
            );
            let log = mock.shell_log();
            let state = state_with(mock);
            let disabled = disable_package_impl(&state, "serial", package)
                .await
                .unwrap();
            let removed = uninstall_package_impl(&state, "serial", package)
                .await
                .unwrap();
            assert!(
                !disabled.ok && disabled.message.contains(needle),
                "{}",
                disabled.message
            );
            assert!(disabled.message.starts_with("Refusing to disable"));
            assert!(
                !removed.ok && removed.message.contains(needle),
                "{}",
                removed.message
            );
            assert!(removed.message.starts_with("Refusing to uninstall"));
            let issued = log.lock().unwrap().clone();
            assert!(
                !issued
                    .iter()
                    .any(|c| c.contains("pm disable") || c.contains("pm uninstall")),
                "{package} must not reach the device: {issued:?}"
            );
        }
    }

    #[tokio::test]
    async fn active_roles_leave_other_packages_alone() {
        use crate::commands::test_support::{state_with, MockAdb};
        let mock = MockAdb::default().on_shell(
            "default_input_method",
            &roles_reply("com.example.keyboard/.KeyboardService", WEBVIEW_DUMP),
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let result = disable_package_impl(&state, "serial", "com.example.app")
            .await
            .unwrap();
        assert!(result.ok, "{}", result.message);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.example.app"));
    }

    #[tokio::test]
    async fn an_unreadable_role_read_does_not_block_an_unlisted_package() {
        use crate::commands::test_support::{state_with, MockAdb};
        // A failed read is unknown, like the Home guard's unreadable list for
        // an unrelated app: the static lists still hold the stock keyboards
        // and WebView packages.
        let state = state_with(MockAdb::default().on_shell_err("default_input_method", "offline"));
        let result = disable_package_impl(&state, "serial", "com.example.keyboard")
            .await
            .unwrap();
        assert!(result.ok, "{}", result.message);
        let state = state_with(MockAdb::default().on_shell_err("default_input_method", "offline"));
        let result = disable_package_impl(&state, "serial", "com.google.android.webview")
            .await
            .unwrap();
        assert!(
            !result.ok,
            "the static list still protects the stock WebView"
        );
    }

    #[tokio::test]
    async fn every_standalone_action_reads_the_roles_fresh() {
        use crate::commands::test_support::{state_with, MockAdb};
        // The user switches to another keyboard on the TV between two
        // actions: the second must see the new one, however soon it runs.
        let before = roles_reply("com.example.keyboard_a/.Ime", WEBVIEW_DUMP);
        let after = roles_reply("com.example.keyboard_b/.Ime", WEBVIEW_DUMP);
        let mock = MockAdb::default().on_shell_seq("default_input_method", &[&before, &after]);
        let log = mock.shell_log();
        let state = state_with(mock);
        let first = disable_package_impl(&state, "serial", "com.example.keyboard_b")
            .await
            .unwrap();
        assert!(first.ok, "{}", first.message);
        let second = uninstall_package_impl(&state, "serial", "com.example.keyboard_b")
            .await
            .unwrap();
        assert!(!second.ok, "the new keyboard is refused");
        assert!(
            second.message.contains("keyboard in use"),
            "{}",
            second.message
        );
        let calls = log.lock().unwrap().clone();
        assert_eq!(
            calls
                .iter()
                .filter(|c| c.contains("default_input_method"))
                .count(),
            2,
            "one read per action: {calls:?}"
        );
        assert!(!calls.iter().any(|c| c.contains("uninstall")), "{calls:?}");
    }

    #[tokio::test]
    async fn a_partial_role_read_keeps_the_role_that_answered() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        use crate::commands::test_support::{state_with, MockAdb};
        // The keyboard subcommand failed; WebView answered.
        let partial =
            format!("\n{BATCH_STATUS}1\n{BATCH_SEPARATOR}\n{WEBVIEW_DUMP}\n{BATCH_STATUS}0\n");
        let roles = read_active_roles(
            &MockAdb::default().on_shell("default_input_method", &partial),
            "serial",
        )
        .await;
        assert_eq!(roles.keyboard, None, "the failed role is unknown");
        assert_eq!(roles.webview.as_deref(), Some("com.android.chrome"));

        let mock = MockAdb::default().on_shell("default_input_method", &partial);
        let state = state_with(mock);
        let refused = disable_package_impl(&state, "serial", "com.android.chrome")
            .await
            .unwrap();
        assert!(!refused.ok);
        assert!(
            refused.message.contains("WebView in use"),
            "{}",
            refused.message
        );
    }

    #[tokio::test]
    async fn read_active_roles_parses_one_batched_read() {
        use crate::commands::test_support::MockAdb;
        let mock = MockAdb::default().on_shell(
            "default_input_method",
            &roles_reply("com.example.keyboard/.KeyboardService", WEBVIEW_DUMP),
        );
        let log = mock.shell_log();
        let roles = read_active_roles(&mock, "serial").await;
        assert_eq!(roles.keyboard.as_deref(), Some("com.example.keyboard"));
        assert_eq!(roles.webview.as_deref(), Some("com.android.chrome"));
        assert_eq!(log.lock().unwrap().len(), 1, "one round trip");
    }

    #[tokio::test]
    async fn an_unreadable_handler_list_does_not_block_disabling() {
        use crate::commands::test_support::{state_with, MockAdb};
        let state = state_with(MockAdb::default().on_shell_err("category.HOME", "device offline"));

        let result = disable_package_impl(&state, "serial", "com.example.app")
            .await
            .unwrap();

        assert!(result.ok, "{}", result.message);
    }

    #[tokio::test]
    async fn an_unreadable_home_list_refuses_home_apps_but_not_unrelated_ones() {
        use crate::commands::test_support::{state_with, MockAdb};
        // Android 8 has no query-activities (#87). A catalog launcher, or the
        // app Home resolves to now, can't be proven safe to disable; anything
        // else carries no Home risk.
        let android_8 = || {
            MockAdb::default()
                .on_shell("resolve-activity", "com.example.homeapp/.Main")
                .on_shell("query-activities", "Unknown command: package")
        };
        for package in ["com.spocky.projengmenu", "com.example.homeapp"] {
            let mock = android_8();
            let log = mock.shell_log();
            let state = state_with(mock);
            for result in [
                disable_package_impl(&state, "serial", package)
                    .await
                    .unwrap(),
                uninstall_package_impl(&state, "serial", package)
                    .await
                    .unwrap(),
            ] {
                assert!(!result.ok, "{package}: {}", result.message);
                assert!(
                    result.message.contains("couldn't be read"),
                    "{}",
                    result.message
                );
            }
            let issued = log.lock().unwrap().clone();
            assert!(
                !issued
                    .iter()
                    .any(|c| c.contains("pm disable-user") || c.contains("pm uninstall")),
                "{package} reached the device: {issued:?}"
            );
        }
        let state = state_with(android_8());
        let result = disable_package_impl(&state, "serial", "com.example.app")
            .await
            .unwrap();
        assert!(result.ok, "{}", result.message);
    }

    #[tokio::test]
    async fn other_packages_exclude_only_this_devices_catalog() {
        use crate::commands::test_support::MockAdb;
        use crate::engine::{ActionMethod, AppCategory, AppEntry, AppListBundle, RiskTier};
        use std::sync::Arc;

        fn entry(package: &str) -> AppEntry {
            AppEntry {
                package: package.to_string(),
                name: format!("{package} name"),
                method: ActionMethod::Disable,
                risk: RiskTier::Safe,
                category: AppCategory::default(),
                optimize_description: String::new(),
                restore_description: String::new(),
                default_optimize: false,
                default_restore: false,
                uninstall_recommended: false,
                play_store: false,
                defunct: false,
                review: false,
                reviewed_at: None,
                sources: Vec::new(),
                device_scope: Vec::new(),
            }
        }
        // Every TV that isn't a Shield is detected as Google TV, so a Mi Box
        // with the Shield-only Android TV launcher must list it under Other:
        // Recognised (`app_list_for_device`) doesn't.
        const COMMON: &str = "com.example.common";
        const SHIELD_ONLY: &str = "com.google.android.tvlauncher";
        const GTV_ONLY: &str = "com.google.android.apps.tv.launcherx";
        const SIDELOAD: &str = "com.example.sideload";
        let bundle = AppListBundle {
            common: vec![entry(COMMON)],
            shield: vec![entry(SHIELD_ONLY)],
            googletv: vec![entry(GTV_ONLY)],
        };
        let installed = [COMMON, SHIELD_ONLY, GTV_ONLY, SIDELOAD];
        let listing = installed
            .iter()
            .map(|p| format!("package:{p}"))
            .collect::<Vec<_>>()
            .join("\n");
        let output = batched(&[&listing, "", ""]);
        let state_for =
            |mock: MockAdb| AppState::new(Arc::new(mock), bundle.clone(), std::env::temp_dir());

        for (device_type, expected) in [
            (DeviceType::GoogleTv, vec![SIDELOAD, SHIELD_ONLY]),
            (DeviceType::Shield, vec![SIDELOAD, GTV_ONLY]),
            (DeviceType::Unknown, vec![SIDELOAD, GTV_ONLY, SHIELD_ONLY]),
        ] {
            let state = state_for(MockAdb::default().on_shell(BATCH_SEPARATOR, &output));
            let others = list_other_packages_impl(&state, "serial", Some(device_type))
                .await
                .unwrap();
            let others: Vec<&str> = others.iter().map(|o| o.package.as_str()).collect();
            assert_eq!(others, expected, "{device_type:?}");
            // Each installed package is in exactly one of the two sections.
            let recognised = bundle.for_device(device_type);
            for package in installed {
                let in_recognised = recognised.iter().any(|e| e.package == package);
                assert!(
                    in_recognised != others.contains(&package),
                    "{package} on {device_type:?}"
                );
            }
        }

        // The catalog name still labels a row listed under Other.
        let state = state_for(MockAdb::default().on_shell(BATCH_SEPARATOR, &output));
        let others = list_other_packages_impl(&state, "serial", Some(DeviceType::GoogleTv))
            .await
            .unwrap();
        let launcher = others.iter().find(|o| o.package == SHIELD_ONLY).unwrap();
        assert_eq!(
            launcher.name.as_deref(),
            Some("com.google.android.tvlauncher name")
        );

        // Without a type from the caller, the device is profiled: an Nvidia
        // brand is a Shield. A profile that can't be read is Unknown, which
        // can list a curated app twice but never drops one.
        let shield_profile = format!("null\n{BATCH_SEPARATOR}\nNVIDIA");
        for (profile, expected) in [
            (shield_profile.as_str(), vec![SIDELOAD, GTV_ONLY]),
            ("", vec![SIDELOAD, GTV_ONLY, SHIELD_ONLY]),
        ] {
            let state = state_for(
                MockAdb::default()
                    .on_shell("getprop ro.product.brand", profile)
                    .on_shell(BATCH_SEPARATOR, &output),
            );
            let others = list_other_packages_impl(&state, "serial", None)
                .await
                .unwrap();
            let others: Vec<&str> = others.iter().map(|o| o.package.as_str()).collect();
            assert_eq!(others, expected);
        }
    }

    #[tokio::test]
    async fn disabled_read_failure_never_becomes_enabled_state() {
        use crate::commands::test_support::{state_with, MockAdb};
        let status = crate::adb::batch::BATCH_STATUS;
        let two = format!("package:com.example\n{status}0\n{BATCH_SEPARATOR}\n{status}1\n");
        let state = state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &two));
        assert!(
            package_states_impl(&state, "serial", vec!["com.example".into()])
                .await
                .is_err()
        );
        let three = format!("package:com.example\n{status}0\n{BATCH_SEPARATOR}\n{status}0\n{BATCH_SEPARATOR}\n{status}1\n");
        let state = state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &three));
        assert!(
            list_other_packages_impl(&state, "serial", Some(DeviceType::Shield))
                .await
                .is_err()
        );
        assert!(list_installed_packages_impl(&state, "serial")
            .await
            .is_err());
    }
    use crate::adb::BATCH_SEPARATOR;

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
    async fn user_zero_inventory_excludes_packages_only_installed_for_another_user() {
        use crate::commands::test_support::{state_with, MockAdb};

        let enabled = "package:com.example.owner";
        let disabled = "package:com.example.disabled";
        let owner = format!("{enabled}\n{disabled}");
        let all_users = format!("{owner}\npackage:com.google.android.videos");
        let scoped_states =
            checked_batch_command(&["pm list packages --user 0", "pm list packages -d --user 0"]);
        let scoped_inventory = checked_batch_command(&[
            "pm list packages --user 0",
            "pm list packages -3 --user 0",
            "pm list packages -d --user 0",
        ]);
        let mock = MockAdb::default()
            .on_shell(&scoped_states, &batched(&[&owner, disabled]))
            .on_shell(&scoped_inventory, &batched(&[&owner, enabled, disabled]))
            .on_shell(BATCH_SEPARATOR, &batched(&[&all_users, ""]));
        let log = mock.shell_log();
        let state = state_with(mock);
        let states = package_states_impl(
            &state,
            "serial",
            vec![
                "com.google.android.videos".into(),
                "com.example.owner".into(),
                "com.example.disabled".into(),
            ],
        )
        .await
        .unwrap();
        assert_eq!(states["com.google.android.videos"], PackageState::Missing);
        assert_eq!(states["com.example.owner"], PackageState::Enabled);
        assert_eq!(states["com.example.disabled"], PackageState::Disabled);

        let installed = list_installed_packages_impl(&state, "serial")
            .await
            .unwrap();
        assert_eq!(installed.len(), 2);
        assert_eq!(installed[0].package, "com.example.owner");
        assert!(installed[0].enabled && !installed[0].system);
        assert_eq!(installed[1].package, "com.example.disabled");
        assert!(!installed[1].enabled && installed[1].system);
        let others = list_other_packages_impl(&state, "serial", Some(DeviceType::Shield))
            .await
            .unwrap();
        assert_eq!(others.len(), 2);
        assert_eq!(others[0].package, "com.example.owner");
        assert_eq!(
            *log.lock().unwrap(),
            vec![scoped_states, scoped_inventory.clone(), scoped_inventory],
            "every inventory path uses only the owner-scoped batch"
        );
    }

    #[test]
    fn known_names_never_change_a_verdict() {
        let lists = crate::commands::loader::load_embedded_app_lists().expect("lists parse");
        let known = crate::commands::loader::load_known_names();
        let bare = AppState::new(
            std::sync::Arc::new(crate::commands::test_support::MockAdb::default()),
            lists.clone(),
            std::env::temp_dir(),
        );
        let named = AppState::new(
            std::sync::Arc::new(crate::commands::test_support::MockAdb::default()),
            lists,
            std::env::temp_dir(),
        )
        .with_known_names(known.clone());
        for pkg in known.keys() {
            assert_eq!(
                safety_for(&named, pkg),
                safety_for(&bare, pkg),
                "{pkg}: a name or description must not move the verdict"
            );
        }
    }

    #[tokio::test]
    async fn play_installed_vendor_packages_read_as_third_party() {
        use crate::commands::test_support::{state_with, MockAdb};
        // Amazon Music from the Play Store sits in `-3`; its prefix doesn't
        // override that. A preinstalled Google app outside `-3` stays system.
        let all = "package:com.amazon.music.tv\npackage:com.google.android.youtube.tv";
        let third = "package:com.amazon.music.tv";
        let mut state =
            state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&[all, third, ""])));
        state.app_lists = crate::commands::loader::load_embedded_app_lists().unwrap();
        let others = list_installed_packages_impl(&state, "serial")
            .await
            .unwrap();
        let music = others
            .iter()
            .find(|o| o.package == "com.amazon.music.tv")
            .expect("amazon music listed");
        assert!(!music.system, "a Play-installed Amazon app is third-party");
        let uncatalogued = list_other_packages_impl(&state, "serial", Some(DeviceType::Shield))
            .await
            .unwrap();
        assert!(uncatalogued
            .iter()
            .all(|o| o.package != "com.amazon.music.tv"));
        let youtube = others
            .iter()
            .find(|o| o.package == "com.google.android.youtube.tv")
            .expect("youtube listed");
        assert!(youtube.system, "not in `-3` means system");
    }

    #[test]
    fn decodes_protected_system_app() {
        let out = "Failure [DELETE_FAILED_INTERNAL_ERROR] Broken pipe";
        let hint = decode_uninstall_error(out).expect("should decode");
        assert!(hint.contains("Protected system app"));
    }

    #[test]
    fn unrecognized_returns_none() {
        assert!(decode_uninstall_error("Something totally weird").is_none());
    }

    const SIDELOAD: &str = "com.example.sideload";

    #[tokio::test]
    async fn uninstalling_an_app_already_removed_for_the_user_succeeds() {
        use crate::commands::test_support::{state_with, MockAdb};
        // With the shell protocol `pm` exits 1 (an error from the driver);
        // without it, exit 0 and the failure is in the text. Both mean the
        // app is already gone for user 0.
        for mock in [
            MockAdb::default().on_shell_err("pm uninstall", "Failure [not installed for 0]"),
            MockAdb::default().on_shell("pm uninstall", "Failure [not installed for 0]"),
        ] {
            let state = state_with(mock);
            let result = uninstall_package_impl(&state, "serial", SIDELOAD)
                .await
                .unwrap();
            assert!(result.ok, "{}", result.message);
            assert!(
                result.message.contains("already removed"),
                "{}",
                result.message
            );
        }
    }

    #[tokio::test]
    async fn firmware_refusals_are_failed_results_with_a_reason() {
        use crate::commands::test_support::{state_with, MockAdb};
        let core = format!(
            "Warning! {SIDELOAD} is a core application in the system, it can not be uninstalled!"
        );
        let state = state_with(MockAdb::default().on_shell_err("pm uninstall", &core));
        let result = uninstall_package_impl(&state, "serial", SIDELOAD)
            .await
            .unwrap();
        assert!(!result.ok);
        assert!(
            result.message.contains("core application"),
            "{}",
            result.message
        );
        assert!(result.message.contains("firmware"), "{}", result.message);

        let state = state_with(
            MockAdb::default().on_shell_err("pm disable-user", "Warning! This command is illegal!"),
        );
        let result = disable_package_impl(&state, "serial", SIDELOAD)
            .await
            .unwrap();
        assert!(!result.ok);
        assert!(
            result.message.contains("firmware refuses"),
            "{}",
            result.message
        );

        let state = state_with(MockAdb::default().on_shell_err(
            "pm enable",
            "java.lang.SecurityException: Shell cannot change component state for null to 1",
        ));
        let result = enable_package_impl(&state, "serial", SIDELOAD)
            .await
            .unwrap();
        assert!(!result.ok);
        assert!(
            result.message.contains("turned off by the TV's system"),
            "{}",
            result.message
        );

        // Fire OS protected-package refusal on BOTH nonzero exit and legacy zero exit.
        for exit_zero in [false, true] {
            let refusal = "Security exception: Cannot disable a protected package: com.amazon.device.software.ota";
            let mock = if exit_zero {
                MockAdb::default().on_shell("pm disable-user", refusal)
            } else {
                MockAdb::default().on_shell_err("pm disable-user", refusal)
            };
            let result = disable_package_impl(
                &state_with(mock),
                "serial",
                "com.amazon.device.software.ota",
            )
            .await
            .unwrap();
            assert!(!result.ok, "exit_zero={exit_zero}: {}", result.message);
            assert!(
                result.message.contains("protected package"),
                "exit_zero={exit_zero}: {}",
                result.message
            );

            let enable_refusal =
                "Security exception: Cannot enable a protected package: com.amazon.device.software.ota";
            let mock = if exit_zero {
                MockAdb::default().on_shell("pm enable", enable_refusal)
            } else {
                MockAdb::default().on_shell_err("pm enable", enable_refusal)
            };
            let result = enable_package_impl(
                &state_with(mock),
                "serial",
                "com.amazon.device.software.ota",
            )
            .await
            .unwrap();
            assert!(!result.ok, "exit_zero={exit_zero}: {}", result.message);
            assert!(
                result.message.contains("protected package"),
                "exit_zero={exit_zero}: {}",
                result.message
            );
        }
    }

    #[tokio::test]
    async fn a_lost_connection_is_still_an_error_not_a_device_answer() {
        use crate::commands::test_support::{state_with, MockAdb};
        let state = state_with(MockAdb::default().on_shell_err("pm uninstall", "error: closed"));
        let err = uninstall_package_impl(&state, "serial", SIDELOAD)
            .await
            .err()
            .expect("an error");
        assert!(err.contains("error: closed"), "{err}");
    }

    #[tokio::test]
    async fn an_unreachable_package_service_is_retried_once() {
        use crate::commands::test_support::{state_with, MockAdb};
        let mock = MockAdb::default().on_shell_seq(
            "pm uninstall",
            &[
                "cmd: Failure calling service package: Broken pipe (32)",
                "Success",
            ],
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let result = uninstall_package_impl(&state, "serial", SIDELOAD)
            .await
            .unwrap();
        assert!(result.ok, "{}", result.message);
        let uninstalls = |log: &std::sync::Arc<std::sync::Mutex<Vec<String>>>| {
            let issued = log.lock().unwrap();
            issued.iter().filter(|c| c.contains("pm uninstall")).count()
        };
        assert_eq!(uninstalls(&log), 2);

        // Still failing after the retry: an error, so Optimize stops removing
        // more apps, that names both possible causes.
        let mock = MockAdb::default().on_shell_err(
            "pm uninstall",
            "cmd: Failure calling service package: Broken pipe (32)",
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let err = uninstall_package_impl(&state, "serial", SIDELOAD)
            .await
            .err()
            .expect("an error");
        assert!(err.contains("Broken pipe"), "{err}");
        assert!(err.contains("stopped responding"), "{err}");
        assert!(err.contains("try Disable instead"), "{err}");
        assert_eq!(uninstalls(&log), 2);
    }

    #[tokio::test]
    async fn a_dying_system_stays_an_error_so_optimize_stops() {
        use crate::commands::test_support::{state_with, MockAdb};
        for (verb, needle) in [
            ("disable", "pm disable-user"),
            ("uninstall", "pm uninstall"),
        ] {
            for text in [
                "Exception occurred while executing 'disable-user':\nandroid.os.DeadObjectException",
                "java.lang.RuntimeException: android.os.DeadSystemException",
                "cmd: Failure calling service package: Broken pipe (32)",
            ] {
                // As a nonzero exit (shell protocol) and as exit 0 text.
                for mock in [
                    MockAdb::default().on_shell_err(needle, text),
                    MockAdb::default().on_shell(needle, text),
                ] {
                    let state = state_with(mock);
                    let outcome = if verb == "disable" {
                        disable_package_impl(&state, "serial", SIDELOAD).await
                    } else {
                        uninstall_package_impl(&state, "serial", SIDELOAD).await
                    };
                    let err = outcome.err().expect("an error, not a result");
                    assert!(err.contains("stopped responding"), "{verb}: {err}");
                }
            }
        }
    }

    #[tokio::test]
    async fn list_other_packages_attaches_known_friendly_names() {
        use crate::commands::test_support::{state_with, MockAdb};
        use std::collections::HashMap;

        // Two sideloads not in the (empty) catalog: one known, one not.
        // All three `pm list` variants ride one batched shell, so the mock
        // answers the sentinel with the concatenated sections (all / -3 / -d);
        // a per-command needle would match the whole compound command.
        let listing = "package:com.limelight.noir\npackage:com.unknown.app";
        let mock = MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&[listing, listing, ""]));
        let log = mock.shell_log();
        let mut names = HashMap::new();
        names.insert(
            "com.limelight.noir".to_string(),
            "Artemis (Moonlight)".to_string(),
        );
        let state = state_with(mock).with_known_names(names);

        let others = list_other_packages_impl(&state, "serial", Some(DeviceType::Shield))
            .await
            .unwrap();
        let artemis = others
            .iter()
            .find(|o| o.package == "com.limelight.noir")
            .expect("artemis listed");
        assert_eq!(artemis.name.as_deref(), Some("Artemis (Moonlight)"));
        let unknown = others
            .iter()
            .find(|o| o.package == "com.unknown.app")
            .expect("unknown listed");
        assert_eq!(
            unknown.name, None,
            "unrecognized package has no friendly name"
        );
        assert!(!unknown.system, "a sideload in `-3` stays third-party");
        assert!(
            unknown.enabled,
            "an empty `-d` section means nothing disabled"
        );

        let calls = log.lock().unwrap();
        assert_eq!(
            calls.len(),
            1,
            "all / -3 / -d must cost one round-trip: {calls:?}"
        );
    }

    #[tokio::test]
    async fn installed_view_includes_catalog_and_other_packages_without_changing_other_view() {
        use crate::commands::test_support::MockAdb;
        use crate::engine::{ActionMethod, AppCategory, AppEntry, AppListBundle, RiskTier};
        use std::sync::Arc;

        fn entry(package: &str, name: &str) -> AppEntry {
            AppEntry {
                package: package.to_string(),
                name: name.to_string(),
                method: ActionMethod::Disable,
                risk: RiskTier::Safe,
                category: AppCategory::default(),
                optimize_description: String::new(),
                restore_description: String::new(),
                default_optimize: false,
                default_restore: false,
                uninstall_recommended: false,
                play_store: false,
                defunct: false,
                review: false,
                reviewed_at: None,
                sources: Vec::new(),
                device_scope: Vec::new(),
            }
        }

        let listing =
            "package:com.catalog.video\npackage:com.example.sideload\npackage:com.android.settings";
        let third_party = "package:com.catalog.video\npackage:com.example.sideload";
        let disabled = "package:com.android.settings";
        let output = batched(&[listing, third_party, disabled]);
        let bundle = AppListBundle {
            common: vec![entry("com.catalog.video", "Catalog Video")],
            shield: vec![],
            googletv: vec![],
        };
        let make_state = || {
            AppState::new(
                Arc::new(MockAdb::default().on_shell(BATCH_SEPARATOR, &output)),
                bundle.clone(),
                std::env::temp_dir(),
            )
            .with_known_names(HashMap::from([(
                "com.example.sideload".to_string(),
                "Sideload Player".to_string(),
            )]))
        };

        let installed = list_installed_packages_impl(&make_state(), "serial")
            .await
            .expect("all installed packages");
        assert_eq!(installed.len(), 3);
        let catalog = installed
            .iter()
            .find(|row| row.package == "com.catalog.video")
            .expect("curated package included");
        assert_eq!(catalog.name.as_deref(), Some("Catalog Video"));
        assert!(!catalog.system);
        assert!(catalog.enabled);
        let sideload = installed
            .iter()
            .find(|row| row.package == "com.example.sideload")
            .expect("noncatalog package included");
        assert_eq!(sideload.name.as_deref(), Some("Sideload Player"));
        assert!(!sideload.system);
        assert!(sideload.enabled);
        let protected = installed
            .iter()
            .find(|row| row.package == "com.android.settings")
            .expect("protected system package remains visible to read-only backup picker");
        assert!(matches!(
            classify_safety(&protected.package),
            Safety::NeverDisable { .. }
        ));
        assert!(protected.system);
        assert!(!protected.enabled);

        let others = list_other_packages_impl(&make_state(), "serial", Some(DeviceType::Shield))
            .await
            .expect("other-only packages");
        assert_eq!(others.len(), 2);
        assert!(
            others.iter().all(|row| row.package != "com.catalog.video"),
            "the existing command must continue excluding curated packages"
        );
    }

    #[tokio::test]
    async fn list_other_packages_errors_when_the_primary_listing_is_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        // The batch exits with the last sub-command's status, so a failed
        // `pm list packages` reads as success with an empty section — that must
        // surface, not render an empty "Everything else" list.
        let state =
            state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&["", "", ""])));
        let err = match list_other_packages_impl(&state, "serial", Some(DeviceType::Shield)).await {
            Ok(rows) => panic!(
                "empty package listing must be an error, got {} rows",
                rows.len()
            ),
            Err(e) => e,
        };
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn list_installed_packages_errors_when_the_primary_listing_is_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state =
            state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&["", "", ""])));
        let err = match list_installed_packages_impl(&state, "serial").await {
            Ok(rows) => panic!(
                "empty package listing must be an error, got {} rows",
                rows.len()
            ),
            Err(err) => err,
        };
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn package_states_categorizes_from_one_batched_call() {
        use crate::commands::test_support::{state_with, MockAdb};

        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&[
                "package:com.example.on\npackage:com.example.off",
                "package:com.example.off",
            ]),
        );
        let log = mock.shell_log();
        let state = state_with(mock);

        let states = package_states_impl(
            &state,
            "serial",
            vec![
                "com.example.on".to_string(),
                "com.example.off".to_string(),
                "com.example.absent".to_string(),
            ],
        )
        .await
        .unwrap();

        assert_eq!(states["com.example.on"], PackageState::Enabled);
        assert_eq!(states["com.example.off"], PackageState::Disabled);
        assert_eq!(states["com.example.absent"], PackageState::Missing);
        assert_eq!(
            log.lock().unwrap().len(),
            1,
            "installed + disabled must cost one round-trip"
        );
    }

    #[tokio::test]
    async fn package_states_errors_when_the_installed_section_is_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        // Otherwise every package would silently read as Missing.
        let state = state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&["", ""])));
        let err = package_states_impl(&state, "serial", vec!["com.example.on".to_string()])
            .await
            .expect_err("empty package listing must be an error");
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn app_memory_map_parses_running_processes() {
        use crate::commands::test_support::{state_with, MockAdb};

        let meminfo = "Total PSS by process:\n\
             243,712K: com.netflix.ninja (pid 2201)\n\
             184,200K: com.teamsmart.videomanager.tv (pid 1899)\n";
        let state = state_with(MockAdb::default().on_shell("dumpsys meminfo", meminfo));
        let map = app_memory_map_impl(&state, "serial").await.unwrap();
        assert!(
            (map.get("com.netflix.ninja").copied().unwrap_or(0.0) - 238.0).abs() < 1.0,
            "netflix ~238 MB, got {:?}",
            map.get("com.netflix.ninja")
        );
        assert!(map.contains_key("com.teamsmart.videomanager.tv"));
        assert!(!map.contains_key("com.not.running"));
    }

    #[tokio::test]
    async fn app_memory_map_without_a_pss_table_is_an_error_not_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(MockAdb::default().on_shell("dumpsys meminfo", ""));
        let err = app_memory_map_impl(&state, "serial")
            .await
            .expect_err("an empty read must not say no app is running");
        assert!(err.contains("meminfo"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn app_usage_map_without_rows_is_an_error_not_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(
            MockAdb::default().on_shell("dumpsys usagestats", "Can't find service: usagestats\n"),
        );
        let err = app_usage_map_impl(&state, "serial")
            .await
            .expect_err("an unreadable report must not say nothing was used");
        assert!(err.contains("usagestats"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn usage_rows_are_filtered_on_the_tv_and_fall_back_to_the_full_report() {
        use crate::commands::test_support::{state_with, MockAdb};

        let row =
            "package=com.netflix.ninja lastTimeUsed=\"2026-06-01 09:00:00\" appLaunchCount=5\n";
        let mock = MockAdb::default().on_shell("grep appLaunchCount=", row);
        let log = mock.shell_log();
        let map = app_usage_map_impl(&state_with(mock), "serial")
            .await
            .unwrap();
        assert_eq!(map["com.netflix.ninja"].launch_count, 5);
        assert_eq!(log.lock().unwrap().len(), 1);

        // No grep on this build: the full report is read instead.
        for narrowed in [
            MockAdb::default().on_shell_exit("grep appLaunchCount=", "sh: grep: not found\n", 127),
            MockAdb::default().on_shell_err("grep appLaunchCount=", "output too large"),
        ] {
            let mock = narrowed.on_shell("dumpsys usagestats", row);
            let map = app_usage_map_impl(&state_with(mock), "serial")
                .await
                .unwrap();
            assert_eq!(map["com.netflix.ninja"].launch_count, 5);
        }
    }

    #[tokio::test]
    async fn app_storage_map_reads_diskstats() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(MockAdb::default().on_shell(
            "dumpsys diskstats",
            include_str!("../adb/fixtures/diskstats-shield-android11.txt"),
        ));
        let map = app_storage_map_impl(&state, "serial").await.unwrap();
        assert_eq!(map["com.android.vending"].app_bytes, Some(99_647_488));
    }

    #[tokio::test]
    async fn app_storage_map_without_a_table_is_an_error_not_empty() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(MockAdb::default().on_shell(
            "dumpsys diskstats",
            include_str!("../adb/fixtures/diskstats-no-package-cache.txt"),
        ));
        let err = app_storage_map_impl(&state, "serial")
            .await
            .expect_err("no table must not read as every app taking no space");
        assert!(err.contains("diskstats"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn app_apk_size_sums_the_split_apks() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(
            MockAdb::default()
                .on_shell(
                    "pm path com.google.android.youtube.tv",
                    include_str!("../adb/fixtures/pm-path-youtube-tv-split.txt"),
                )
                .on_shell(
                    "stat -c %s",
                    include_str!("../adb/fixtures/stat-youtube-tv-split.txt"),
                ),
        );
        let size = app_apk_size_impl(&state, "serial", "com.google.android.youtube.tv")
            .await
            .unwrap();
        assert_eq!(size.app_bytes, Some(57_071_676));
        assert_eq!(size.data_bytes, None, "APK size says nothing about data");
        assert_eq!(size.cache_bytes, None);
    }

    #[tokio::test]
    async fn app_apk_size_refuses_an_invalid_package() {
        use crate::commands::test_support::{state_with, MockAdb};

        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock);
        assert!(app_apk_size_impl(&state, "serial", "a; reboot")
            .await
            .is_err());
        assert!(log.lock().unwrap().is_empty(), "nothing reaches the device");
    }

    #[tokio::test]
    async fn app_apk_size_maps_empty_pm_path_to_package_not_found_without_masking_errors() {
        use crate::adb::{AdbDriver, AdbError, AdbOutput, AdbResult};
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::commands::AppState;
        use crate::engine::AppListBundle;
        use async_trait::async_trait;
        use std::sync::Arc;

        // 1. Exit 1 with direct-adb's empty-output marker -> package not found.
        let exit_one_empty = state_with(MockAdb::default().on_shell_err(
            "pm path com.example.gone",
            "Remote shell returned no output (exit status Some(1)).",
        ));
        let err = app_apk_size_impl(&exit_one_empty, "serial", "com.example.gone")
            .await
            .unwrap_err();
        assert!(
            err.contains("package com.example.gone not found"),
            "unexpected error: {err}"
        );

        // 2. Exit 0 with empty stdout -> package not found.
        let ok_empty = state_with(MockAdb::default().on_shell("pm path com.example.gone", ""));
        let err = app_apk_size_impl(&ok_empty, "serial", "com.example.gone")
            .await
            .unwrap_err();
        assert!(
            err.contains("package com.example.gone not found"),
            "unexpected error: {err}"
        );

        // 3. Explicit non-empty NonZeroExit (e.g., Permission Denial) stays prefixed cleanly.
        let perm = state_with(
            MockAdb::default().on_shell_err("pm path com.example.denied", "Permission Denial"),
        );
        let err = app_apk_size_impl(&perm, "serial", "com.example.denied")
            .await
            .unwrap_err();
        assert!(err.starts_with("pm path:"), "unexpected error: {err}");
        assert!(!err.contains("not found"), "masked error: {err}");

        // 4. Timeout preserves "pm path: ..." and is never misclassified as not found.
        struct TimeoutAdb;
        #[async_trait]
        impl AdbDriver for TimeoutAdb {
            async fn raw(&self, _: &[&str]) -> AdbResult<AdbOutput> {
                Err(AdbError::Timeout { seconds: 5 })
            }
            async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
                Err(AdbError::Timeout { seconds: 5 })
            }
        }
        let timeout_state = AppState::new(
            Arc::new(TimeoutAdb),
            AppListBundle::default(),
            std::env::temp_dir(),
        );
        let err = app_apk_size_impl(&timeout_state, "serial", "com.example.slow")
            .await
            .unwrap_err();
        assert!(
            err.starts_with("pm path: adb command timed out"),
            "unexpected timeout error: {err}"
        );
        assert!(!err.contains("not found"), "timeout masked: {err}");
    }

    #[tokio::test]
    async fn app_usage_map_reports_last_used() {
        use crate::commands::test_support::{state_with, MockAdb};

        let usage = "package=com.netflix.ninja lastTimeUsed=\"2026-06-01 09:00:00\" appLaunchCount=5\n\
                     package=com.unused.app lastTimeUsed=\"1969-12-31 18:00:00\" appLaunchCount=0\n";
        let state = state_with(MockAdb::default().on_shell("dumpsys usagestats", usage));
        let map = app_usage_map_impl(&state, "serial").await.unwrap();
        assert_eq!(
            map.get("com.netflix.ninja")
                .and_then(|u| u.last_used.as_deref()),
            Some("2026-06-01 09:00:00")
        );
        assert_eq!(
            map.get("com.unused.app").and_then(|u| u.last_used.clone()),
            None
        );
    }

    #[tokio::test]
    async fn app_permission_state_reads_grant() {
        use crate::commands::test_support::{state_with, MockAdb};

        let dump = "android.permission.RECORD_AUDIO: granted=true, flags=[ GRANTED_BY_DEFAULT ]";
        let state = state_with(MockAdb::default().on_shell("dumpsys package", dump));
        let got = app_permission_state_impl(
            &state,
            "serial",
            "com.google.android.katniss",
            "android.permission.RECORD_AUDIO",
        )
        .await
        .unwrap();
        assert_eq!(got, PermissionState::Granted);
    }

    #[tokio::test]
    async fn app_permission_state_missing_when_not_listed() {
        use crate::commands::test_support::{state_with, MockAdb};

        // Empty dumpsys (package absent / no such permission) → Missing.
        let state = state_with(MockAdb::default());
        let got = app_permission_state_impl(
            &state,
            "serial",
            "com.google.android.katniss",
            "android.permission.RECORD_AUDIO",
        )
        .await
        .unwrap();
        assert_eq!(got, PermissionState::Missing);
    }

    #[tokio::test]
    async fn set_app_permission_revoke_succeeds_silently() {
        use crate::commands::test_support::{state_with, MockAdb};

        // pm revoke is silent on success; run() reports ok with "(no output)".
        let state = state_with(MockAdb::default());
        let r = set_app_permission_impl(
            &state,
            "serial",
            "com.google.android.katniss",
            "android.permission.RECORD_AUDIO",
            false,
        )
        .await
        .unwrap();
        assert!(
            r.ok,
            "silent pm revoke should read as success: {}",
            r.message
        );
    }

    #[tokio::test]
    async fn set_app_permission_rejects_injection() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(MockAdb::default());
        let r = set_app_permission_impl(
            &state,
            "serial",
            "com.google.android.katniss",
            "RECORD_AUDIO; reboot",
            false,
        )
        .await
        .unwrap();
        assert!(
            !r.ok,
            "a permission with shell metacharacters must be refused"
        );
    }

    #[tokio::test]
    async fn free_user_can_reenable_a_package_after_downgrade() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::license::Entitlement;

        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock).with_entitlement(Entitlement::Pro);
        state.set_entitlement(Entitlement::Free);
        let result = enable_package_impl(&state, "TV", "com.example.app")
            .await
            .unwrap();
        assert!(result.ok);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .any(|x| x == "pm enable com.example.app"));
    }

    #[tokio::test]
    async fn free_entitlement_blocks_permission_writes_before_adb() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::license::Entitlement;

        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let err = match set_app_permission_impl(
            &state,
            "SERIAL",
            "com.example.app",
            "android.permission.RECORD_AUDIO",
            false,
        )
        .await
        {
            Ok(result) => panic!(
                "free entitlement unexpectedly allowed write: {}",
                result.message
            ),
            Err(err) => err,
        };
        assert_eq!(err, "LOCKED:app_permission_write");
        assert!(log.lock().unwrap().is_empty(), "ADB must not be called");
    }

    #[tokio::test]
    async fn free_entitlement_blocks_appops_before_adb() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::license::Entitlement;

        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let err = match set_app_op_impl(&state, "SERIAL", "com.example.app", "RECORD_AUDIO", false)
            .await
        {
            Ok(result) => panic!(
                "free entitlement unexpectedly allowed appops: {}",
                result.message
            ),
            Err(err) => err,
        };
        assert_eq!(err, "LOCKED:app_permission_write");
        assert!(log.lock().unwrap().is_empty(), "ADB must not be called");
    }
    #[tokio::test]
    async fn package_writes_reject_mobile_nonzero_and_mixed_stream_failure() {
        for output in [
            crate::adb::AdbOutput {
                stdout: "".into(),
                stderr: "".into(),
                exit_code: Some(1),
            },
            crate::adb::AdbOutput {
                stdout: "enabled".into(),
                stderr: "Exception: denied".into(),
                exit_code: Some(0),
            },
        ] {
            let mock =
                super::super::test_support::MockAdb::default().on_shell_output("pm enable", output);
            let state = super::super::test_support::state_with(mock);
            let result = enable_package_impl(&state, "TV", "com.example.app")
                .await
                .unwrap();
            assert!(!result.ok);
        }
    }

    fn trial_catalog() -> crate::engine::AppListBundle {
        use crate::engine::{ActionMethod, AppCategory, AppEntry, AppListBundle, RiskTier};
        let entry = |pkg: &str, risk: RiskTier| AppEntry {
            package: pkg.into(),
            name: pkg.into(),
            method: ActionMethod::Disable,
            risk,
            category: AppCategory::Other,
            optimize_description: "Reviewed test app.".into(),
            restore_description: "Restore test app.".into(),
            default_optimize: risk == RiskTier::Safe,
            default_restore: false,
            uninstall_recommended: false,
            play_store: false,
            defunct: false,
            review: false,
            reviewed_at: None,
            sources: Vec::new(),
            device_scope: Vec::new(),
        };
        AppListBundle {
            common: vec![
                entry("com.example.safe1", RiskTier::Safe),
                entry("com.example.safe2", RiskTier::Safe),
                entry("com.example.caution", RiskTier::Medium),
                entry("com.example.high", RiskTier::High),
            ],
            shield: vec![],
            googletv: vec![],
        }
    }

    #[tokio::test]
    async fn free_disable_defaults_to_disabled_and_fails_closed() {
        use crate::commands::test_support::MockAdb;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = AppState::new(Arc::new(mock), trial_catalog(), dir.path().to_path_buf());
        assert_eq!(state.free_disable_status().remaining, 0);
        assert_eq!(state.free_disable_status().limit, 0);

        let err = disable_package_impl(&state, "TV", "com.example.safe1")
            .await
            .err()
            .expect("free disable without opt-in must fail closed");
        assert_eq!(err, "LOCKED:curated_debloat");
        assert!(log.lock().unwrap().is_empty(), "ADB must not be touched");
    }

    #[tokio::test]
    async fn free_user_gets_one_safe_disable_only_counted_on_success_and_persisted() {
        use crate::commands::test_support::MockAdb;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        let mock = MockAdb::default()
            // Non-launcher apps: two other launchers stay enabled.
            .on_shell(
                "query-activities",
                "  packageName=com.google.android.tvlauncher\n  packageName=com.spocky.projengmenu\n",
            )
            // First attempt on safe1 fails on the TV; second succeeds.
            .on_shell_results(
                "pm disable-user --user 0 com.example.safe1",
                &[
                    Ok("SecurityException: This command is illegal"),
                    Ok("Package com.example.safe1 new state: disabled-user"),
                ],
            );
        let log = mock.shell_log();
        let state = AppState::new(Arc::new(mock), trial_catalog(), dir.path().to_path_buf())
            .with_free_disable_limit(1);
        assert_eq!(state.free_disable_status().remaining, 1);

        // Caution, HighRisk, Unknown, and Uninstall are never eligible for the free disable.
        for pkg in [
            "com.example.caution",
            "com.example.high",
            "com.example.unknown",
        ] {
            let err = disable_package_impl(&state, "TV", pkg)
                .await
                .err()
                .expect("non-safe must stay Pro");
            assert_eq!(err, "LOCKED:curated_debloat");
        }
        let uninstall_err = uninstall_package_impl(&state, "TV", "com.example.safe1")
            .await
            .err()
            .expect("uninstall must stay Pro even for Safe apps");
        assert_eq!(uninstall_err, "LOCKED:curated_debloat");
        assert_eq!(state.free_disable_status().remaining, 1);

        // A TV refusal on a Safe app must NOT consume the free disable.
        let refused = disable_package_impl(&state, "TV", "com.example.safe1")
            .await
            .expect("TV refusal is an ActionResult, not LOCKED");
        assert!(!refused.ok);
        assert_eq!(state.free_disable_status().remaining, 1);

        // Confirmed TV success consumes the 1 free disable and persists it.
        let ok = disable_package_impl(&state, "TV", "com.example.safe1")
            .await
            .expect("first safe disable succeeds");
        assert!(ok.ok);
        assert_eq!(state.free_disable_status().remaining, 0);

        // A second Safe app now hits LOCKED without sending another pm disable-user.
        let before = log.lock().unwrap().len();
        let err = disable_package_impl(&state, "TV", "com.example.safe2")
            .await
            .err()
            .expect("second disable must require Pro");
        assert_eq!(err, "LOCKED:curated_debloat");
        assert_eq!(log.lock().unwrap().len(), before);

        // Reloading from disk keeps the allowance spent across restarts.
        let reloaded = AppState::new(
            Arc::new(MockAdb::default()),
            trial_catalog(),
            dir.path().to_path_buf(),
        )
        .with_free_disable_limit(1);
        assert_eq!(reloaded.free_disable_status().remaining, 0);
        assert_eq!(
            disable_package_impl(&reloaded, "TV", "com.example.safe2")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
    }

    #[tokio::test]
    async fn free_disable_corrupt_marker_fails_closed() {
        use crate::commands::test_support::MockAdb;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("free_disable.json"), "{not-valid-json").unwrap();
        let state = AppState::new(
            Arc::new(MockAdb::default()),
            trial_catalog(),
            dir.path().to_path_buf(),
        )
        .with_free_disable_limit(1);
        assert_eq!(state.free_disable_status().remaining, 0);
        assert_eq!(
            disable_package_impl(&state, "TV", "com.example.safe1")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
    }

    #[tokio::test]
    async fn free_disable_refuses_launchers_and_active_home_handlers() {
        use crate::commands::test_support::MockAdb;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        // Pretend the TV reports com.example.safe1 itself as a HOME handler
        // alongside another launcher. Even though it is Safe in the catalog,
        // an active Home handler must never use the Free disable.
        let mock = MockAdb::default().on_shell(
            "query-activities",
            "  packageName=com.example.safe1\n  packageName=com.spocky.projengmenu\n",
        );
        let log = mock.shell_log();
        let state = AppState::new(Arc::new(mock), trial_catalog(), dir.path().to_path_buf())
            .with_free_disable_limit(1);

        // Catalog launchers are rejected before ADB.
        assert_eq!(
            disable_package_impl(&state, "TV", "com.google.android.tvlauncher")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
        assert_eq!(
            disable_package_impl(&state, "TV", "com.spocky.projengmenu")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
        // Active unlisted Home handler is rejected before pm disable-user and
        // does not spend the free disable.
        assert_eq!(
            disable_package_impl(&state, "TV", "com.example.safe1")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
        // disable_launcher always requires Pro too.
        assert_eq!(
            crate::commands::launcher::disable_launcher_impl(&state, "TV", "com.example.safe1")
                .await
                .err()
                .as_deref(),
            Some("LOCKED:curated_debloat")
        );
        assert_eq!(state.free_disable_status().remaining, 1);
        assert!(
            !log.lock()
                .unwrap()
                .iter()
                .any(|cmd| cmd.contains("pm disable-user")),
            "no pm disable-user may run for a launcher or Home handler"
        );
    }

    #[tokio::test]
    async fn pro_disable_does_not_spend_free_disable_allowance() {
        use crate::commands::test_support::MockAdb;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        let mock = MockAdb::default().on_shell(
            "query-activities",
            "  packageName=com.google.android.tvlauncher\n",
        );
        let state = AppState::new(Arc::new(mock), trial_catalog(), dir.path().to_path_buf())
            .with_entitlement(Entitlement::Pro)
            .with_free_disable_limit(1);

        let res = disable_package_impl(&state, "TV", "com.example.safe1")
            .await
            .unwrap();
        assert!(res.ok);
        assert_eq!(state.free_disable_status().remaining, 1);
    }

    #[tokio::test]
    async fn trim_caches_runs_fstrim_and_reports_freed_mb() {
        use crate::commands::test_support::{state_with, MockAdb};

        let df_before = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 7000000 3000000 70% /data\n";
        let df_after = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 6897600 3102400 69% /data\n";
        let mock = MockAdb::default()
            .on_checked_reads(
                &["df -k /data", "pm trim-caches 999999999999 2>&1"],
                &[(df_before, 0), ("", 0)],
            )
            .on_shell("sm fstrim", "Trimming...")
            .on_shell("df -k /data", df_after);
        let state = state_with(mock);
        let res = trim_caches_impl(&state, "serial").await.unwrap();
        assert!(res.ok);
        assert!(res.fstrim_ok);
        assert_eq!(res.freed_mb, Some(100.0));
        assert_eq!(res.message, "Caches cleared. 100.0 MB freed.");
    }

    #[tokio::test]
    async fn trim_caches_succeeds_even_when_fstrim_is_unsupported() {
        use crate::commands::test_support::{state_with, MockAdb};

        let df = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 7000000 3000000 70% /data\n";
        let mock = MockAdb::default()
            .on_checked_reads(
                &["df -k /data", "pm trim-caches 999999999999 2>&1"],
                &[(df, 0), ("", 0)],
            )
            .on_shell_err("sm fstrim", "Unknown command: fstrim")
            .on_shell("df -k /data", df);
        let state = state_with(mock);
        let res = trim_caches_impl(&state, "serial").await.unwrap();
        assert!(res.ok);
        assert!(!res.fstrim_ok);
    }

    #[tokio::test]
    async fn a_failed_cache_trim_keeps_the_tvs_own_reason() {
        use crate::commands::test_support::{state_with, MockAdb};

        let mock = MockAdb::default().on_checked_reads(
            &["df -k /data", "pm trim-caches 999999999999 2>&1"],
            &[("", 0), ("java.lang.SecurityException: not allowed", 255)],
        );
        let state = state_with(mock);
        let res = trim_caches_impl(&state, "serial").await.unwrap();
        assert!(!res.ok);
        assert_eq!(
            res.message,
            "Couldn't clear app caches (java.lang.SecurityException: not allowed)"
        );
    }

    #[tokio::test]
    async fn clear_app_data_refuses_protected_system_and_unverified_apps() {
        use crate::commands::test_support::{state_with, MockAdb};

        let state = state_with(MockAdb::default());
        let prot = clear_app_data_impl(&state, "serial", "com.android.systemui")
            .await
            .unwrap();
        assert!(!prot.ok);
        assert!(prot.message.contains("Refusing"));

        let mock = MockAdb::default().on_checked_reads(
            &[crate::commands::LIST_THIRD_PARTY_PACKAGES],
            &[("package:com.example.userapp\n", 0)],
        );
        let state = state_with(mock);
        let sys = clear_app_data_impl(&state, "serial", "com.google.android.youtube.tv")
            .await
            .unwrap();
        assert!(!sys.ok);
        assert!(sys.message.contains("non-system"));

        let mock_ok = MockAdb::default()
            .on_checked_reads(
                &[crate::commands::LIST_THIRD_PARTY_PACKAGES],
                &[("package:com.example.userapp\n", 0)],
            )
            .on_shell("pm clear --user 0 com.example.userapp", "Success\n");
        let log = mock_ok.shell_log();
        let state = state_with(mock_ok);
        let ok = clear_app_data_impl(&state, "serial", "com.example.userapp")
            .await
            .unwrap();
        assert!(ok.ok, "{}", ok.message);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "pm clear --user 0 com.example.userapp"));
    }

    #[tokio::test]
    async fn trim_memory_trims_only_non_foreground_third_party_processes() {
        use crate::commands::test_support::{state_with, MockAdb};

        let meminfo = "\
Total PSS by OOM adjustment:\n\
    100,000K: Foreground\n\
        100,000K: com.example.fg (pid 101 state 12 oom 0 / activities)\n\
    200,000K: Cached\n\
        120,000K: com.example.bg (pid 102 state 19 oom 950)\n\
         80,000K: com.android.vending (pid 103 state 19 oom 960)\n";
        let mock = MockAdb::default()
            .on_checked_reads(
                &TRIM_MEMORY_READS,
                &[
                    ("MemAvailable:    1024000 kB\n", 0),
                    (meminfo, 0),
                    ("package:com.example.fg\npackage:com.example.bg\n", 0),
                    (
                        "mResumedActivity: ActivityRecord{1 u0 com.example.fg/.Main t1}\n",
                        0,
                    ),
                ],
            )
            .on_checked_reads(
                &[
                    "am send-trim-memory com.example.bg COMPLETE 2>&1",
                    "sleep 1",
                    "cat /proc/meminfo",
                ],
                &[("", 0), ("", 0), ("MemAvailable:    1126400 kB\n", 0)],
            );
        let log = mock.shell_log();
        let state = state_with(mock);
        let res = trim_memory_impl(&state, "serial").await.unwrap();
        assert!(res.ok);
        assert_eq!(res.trimmed_count, 1);
        assert_eq!(res.trimmed_processes, vec!["com.example.bg"]);
        assert_eq!(res.delta_mb, Some(100.0));
        assert_eq!(
            res.message,
            "Asked 1 background process to free up RAM. 100.0 MB more RAM is available."
        );
        let calls = log.lock().unwrap();
        assert!(calls.iter().all(|c| !c.contains("com.example.fg COMPLETE")));
        assert!(calls
            .iter()
            .all(|c| !c.contains("com.android.vending COMPLETE")));
    }

    #[tokio::test]
    async fn trim_memory_hides_negative_delta_and_pluralizes_processes() {
        use crate::commands::test_support::{state_with, MockAdb};

        let meminfo = "\
Total PSS by OOM adjustment:\n\
    200,000K: Cached\n\
        120,000K: com.example.one (pid 102 state 19 oom 950)\n\
         80,000K: com.example.two (pid 103 state 19 oom 960)\n";
        let mock = MockAdb::default()
            .on_checked_reads(
                &TRIM_MEMORY_READS,
                &[
                    ("MemAvailable:    1024000 kB\n", 0),
                    (meminfo, 0),
                    ("package:com.example.one\npackage:com.example.two\n", 0),
                    ("", 0),
                ],
            )
            .on_checked_reads(
                &[
                    "am send-trim-memory com.example.one COMPLETE 2>&1",
                    "am send-trim-memory com.example.two COMPLETE 2>&1",
                    "sleep 1",
                    "cat /proc/meminfo",
                ],
                &[
                    ("", 0),
                    ("", 0),
                    ("", 0),
                    ("MemAvailable:    1022259 kB\n", 0),
                ],
            );
        let state = state_with(mock);
        let res = trim_memory_impl(&state, "serial").await.unwrap();
        assert!(res.ok);
        assert_eq!(res.trimmed_count, 2);
        assert!(res.delta_mb.is_some_and(|d| d < 0.0));
        assert_eq!(
            res.message,
            "Asked 2 background processes to free up RAM. No extra RAM was available right away."
        );
        assert!(!res.message.contains("MemAvailable"));
        assert!(!res.message.contains('-'));
    }

    #[tokio::test]
    async fn list_and_reclaim_disabled_system_updates_verifies_redisable_and_data_app_removal() {
        use crate::commands::test_support::{state_with, MockAdb};

        let sys_paths = "\
package:/data/app/~~abc==/com.google.android.youtube.tv-1==/base.apk=com.google.android.youtube.tv\n\
package:/data/app/~~def==/com.google.android.gms-2==/base.apk=com.google.android.gms\n\
package:/system/app/Other/Other.apk=com.example.other\n";
        let disabled = "package:com.google.android.youtube.tv\npackage:com.google.android.gms\npackage:com.example.other\n";
        let mock_list = MockAdb::default().on_checked_reads(
            &[
                LIST_SYSTEM_PACKAGES_PATHS,
                crate::commands::LIST_DISABLED_PACKAGES,
                "dumpsys diskstats",
            ],
            &[(sys_paths, 0), (disabled, 0), ("", 1)],
        );
        let state = state_with(mock_list);
        let listed = list_disabled_system_updates_impl(&state, "serial")
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].package, "com.google.android.youtube.tv");

        let df_before = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 7000000 3000000 70% /data\n";
        let df_after = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 6836160 3163840 68% /data\n";
        let mock_reclaim = MockAdb::default()
            .on_checked_reads(
                &[
                    "df -k /data",
                    LIST_SYSTEM_PACKAGES_PATHS,
                    crate::commands::LIST_DISABLED_PACKAGES,
                    "getprop ro.build.version.sdk",
                    "pm help 2>&1 | grep uninstall-system-updates",
                ],
                &[
                    (df_before, 0),
                    (sys_paths, 0),
                    (disabled, 0),
                    ("30\n", 0),
                    ("  uninstall-system-updates [<PACKAGE_NAME>]\n", 0),
                ],
            )
            .on_checked_reads(
                &[
                    "settings --user 0 get secure default_input_method",
                    "dumpsys webviewupdate",
                ],
                &[("", 0), ("", 0)],
            )
            .on_checked_reads(
                &[
                    "pm uninstall-system-updates com.google.android.youtube.tv 2>&1",
                    "pm disable-user --user 0 com.google.android.youtube.tv 2>&1",
                    "pm path com.google.android.youtube.tv 2>&1",
                    "pm list packages -d --user 0 com.google.android.youtube.tv 2>&1",
                ],
                &[
                    ("Success\n", 0),
                    (
                        "Package com.google.android.youtube.tv new state: disabled-user\n",
                        0,
                    ),
                    ("package:/system/priv-app/YouTubeTV/YouTubeTV.apk\n", 0),
                    ("package:com.google.android.youtube.tv\n", 0),
                ],
            )
            .on_shell("df -k /data", df_after);
        let state = state_with(mock_reclaim);
        let res = reclaim_disabled_system_updates_impl(&state, "serial", None)
            .await
            .unwrap();
        assert!(res.ok, "{}", res.message);
        assert_eq!(res.reclaimed_count, 1);
        assert_eq!(res.failed_count, 0);
        assert_eq!(res.reclaimed_mb, Some(160.0));
        assert!(res.packages[0].data_app_removed);
        assert!(res.packages[0].remained_disabled);
    }

    #[tokio::test]
    async fn a_failed_update_removal_keeps_the_tvs_own_reason() {
        use crate::commands::test_support::{state_with, MockAdb};

        let sys_paths = "package:/data/app/YouTubeTV-1/base.apk=com.google.android.youtube.tv\n";
        let disabled = "package:com.google.android.youtube.tv\n";
        let mock = MockAdb::default()
            .on_checked_reads(
                &[
                    "df -k /data",
                    LIST_SYSTEM_PACKAGES_PATHS,
                    crate::commands::LIST_DISABLED_PACKAGES,
                    "getprop ro.build.version.sdk",
                    "pm help 2>&1 | grep uninstall-system-updates",
                ],
                &[
                    ("", 0),
                    (sys_paths, 0),
                    (disabled, 0),
                    ("30\n", 0),
                    ("  uninstall-system-updates [<PACKAGE_NAME>]\n", 0),
                ],
            )
            .on_checked_reads(
                &[
                    "settings --user 0 get secure default_input_method",
                    "dumpsys webviewupdate",
                ],
                &[("", 0), ("", 0)],
            )
            .on_checked_reads(
                &[
                    "pm uninstall-system-updates com.google.android.youtube.tv 2>&1",
                    "pm disable-user --user 0 com.google.android.youtube.tv 2>&1",
                    "pm path com.google.android.youtube.tv 2>&1",
                    "pm list packages -d --user 0 com.google.android.youtube.tv 2>&1",
                ],
                &[
                    ("Failure [DELETE_FAILED_INTERNAL_ERROR]\n", 1),
                    ("", 0),
                    ("package:/data/app/YouTubeTV-1/base.apk\n", 0),
                    (disabled, 0),
                ],
            )
            .on_shell("df -k /data", "");
        let res = reclaim_disabled_system_updates_impl(&state_with(mock), "serial", None)
            .await
            .unwrap();
        assert!(!res.ok);
        assert_eq!(
            res.packages[0].message,
            "Couldn't confirm the update was removed (Failure [DELETE_FAILED_INTERNAL_ERROR]). App is disabled."
        );
    }

    #[tokio::test]
    async fn reclaim_disabled_system_updates_refuses_android_9_and_unscoped_pm_help() {
        use crate::commands::test_support::{state_with, MockAdb};

        let sys_paths = "package:/data/app/YouTubeTV-1/base.apk=com.google.android.youtube.tv\n";
        let disabled = "package:com.google.android.youtube.tv\n";
        let df = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/dm-0 10000000 7000000 3000000 70% /data\n";

        // 1. Android 9 (SDK 28): must refuse before issuing `pm uninstall-system-updates`.
        let mock_pie = MockAdb::default().on_checked_reads(
            &[
                "df -k /data",
                LIST_SYSTEM_PACKAGES_PATHS,
                crate::commands::LIST_DISABLED_PACKAGES,
                "getprop ro.build.version.sdk",
                "pm help 2>&1 | grep uninstall-system-updates",
            ],
            &[
                (df, 0),
                (sys_paths, 0),
                (disabled, 0),
                ("28\n", 0),
                ("  uninstall-system-updates\n", 0),
            ],
        );
        let log_pie = mock_pie.shell_log();
        let state_pie = state_with(mock_pie);
        let res_pie = reclaim_disabled_system_updates_impl(&state_pie, "serial", None)
            .await
            .unwrap();
        assert!(!res_pie.ok, "{}", res_pie.message);
        assert!(res_pie.message.contains("API 28"), "{}", res_pie.message);
        assert!(log_pie
            .lock()
            .unwrap()
            .iter()
            .all(|c| !c.contains("pm uninstall-system-updates")));

        // 2. SDK 30 whose `pm help` omits a package parameter: must refuse too.
        let mock_unscoped = MockAdb::default().on_checked_reads(
            &[
                "df -k /data",
                LIST_SYSTEM_PACKAGES_PATHS,
                crate::commands::LIST_DISABLED_PACKAGES,
                "getprop ro.build.version.sdk",
                "pm help 2>&1 | grep uninstall-system-updates",
            ],
            &[
                (df, 0),
                (sys_paths, 0),
                (disabled, 0),
                ("30\n", 0),
                ("  uninstall-system-updates\n", 0),
            ],
        );
        let log_unscoped = mock_unscoped.shell_log();
        let state_unscoped = state_with(mock_unscoped);
        let res_unscoped = reclaim_disabled_system_updates_impl(&state_unscoped, "serial", None)
            .await
            .unwrap();
        assert!(!res_unscoped.ok, "{}", res_unscoped.message);
        assert!(log_unscoped
            .lock()
            .unwrap()
            .iter()
            .all(|c| !c.contains("pm uninstall-system-updates")));
    }

    #[tokio::test]
    async fn free_entitlement_blocks_background_restriction_before_adb() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::license::Entitlement;

        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let err = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::KeepAsleep,
        )
        .await
        .unwrap_err();
        assert_eq!(err, "LOCKED:app_permission_write");
        assert!(log.lock().unwrap().is_empty(), "ADB must not be called");
    }

    #[tokio::test]
    async fn protected_refusal_blocks_restrict_before_pro_and_allows_reset() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::license::Entitlement;

        for pkg in ["android", "system", "com.android.systemui"] {
            let mock = MockAdb::default();
            let log = mock.shell_log();
            let state = state_with(mock).with_entitlement(Entitlement::Free);
            let res = set_app_background_restriction_impl(
                &state,
                "TV",
                pkg,
                BackgroundRestrictionMode::Strict,
            )
            .await
            .unwrap();
            assert!(!res.ok, "{pkg} must be refused");
            assert!(res.message.starts_with("Refusing to restrict"));
            assert!(
                log.lock().unwrap().is_empty(),
                "ADB must not be called for {pkg}"
            );

            let mock_pro = MockAdb::default().on_shell("cmd appops get", "No operations.\n");
            let state_pro = state_with(mock_pro);
            let reset = set_app_background_restriction_impl(
                &state_pro,
                "TV",
                pkg,
                BackgroundRestrictionMode::Reset,
            )
            .await
            .unwrap();
            assert!(
                reset.ok,
                "Reset must be allowed on protected {pkg}: {}",
                reset.message
            );
        }
    }

    #[tokio::test]
    async fn active_keyboard_role_refuses_background_restriction() {
        use crate::adb::batch::{BATCH_SEPARATOR, BATCH_STATUS};
        use crate::commands::test_support::{state_with, MockAdb};

        let mock = MockAdb::default().on_shell(
            "default_input_method",
            &format!("com.example.ime/.ImeService\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\nCurrent WebView package (name, version): (com.google.android.webview, 1.0)\n{BATCH_STATUS}0\n"),
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let res = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.ime",
            BackgroundRestrictionMode::KeepAsleep,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res
            .message
            .starts_with("Refusing to restrict com.example.ime"));
        assert!(
            !log.lock().unwrap().iter().any(|c| c.contains("appops set")),
            "appops set must not run for active IME"
        );
    }

    #[tokio::test]
    async fn keep_asleep_strict_and_reset_execute_expected_ops_and_verify_readback() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::engine::BackgroundRestrictionLevel;

        // KeepAsleep: sets RUN_ANY_IN_BACKGROUND, no am kill, verifies readback.
        let mock = MockAdb::default()
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_ANY_IN_BACKGROUND",
                "RUN_ANY_IN_BACKGROUND: ignore\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_IN_BACKGROUND",
                "No operations.\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app WAKE_LOCK",
                "No operations.\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app START_FOREGROUND",
                "No operations.\n",
            );
        let log = mock.shell_log();
        let state = state_with(mock);
        let res = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::KeepAsleep,
        )
        .await
        .unwrap();
        assert!(res.ok, "KeepAsleep failed: {}", res.message);
        assert_eq!(
            res.state.unwrap().level,
            BackgroundRestrictionLevel::KeepAsleep
        );
        let ran = log.lock().unwrap().clone();
        assert!(ran.contains(
            &"cmd appops set --user 0 com.example.app RUN_ANY_IN_BACKGROUND ignore".to_string()
        ));
        assert!(ran.contains(
            &"cmd appops get --user 0 com.example.app RUN_ANY_IN_BACKGROUND".to_string()
        ));
        assert!(ran.contains(&"cmd appops write-settings".to_string()));
        assert!(!ran.iter().any(|c| c.starts_with("am kill")));
        assert!(!ran.iter().any(|c| c.contains("RUN_IN_BACKGROUND default")));

        // Strict: sets all 4 ops, calls am kill --user 0, handles one unsupported secondary op cleanly.
        let mock = MockAdb::default()
            .on_shell_err(
                "cmd appops set --user 0 com.example.app START_FOREGROUND ignore",
                "Error: Unknown operation string: START_FOREGROUND\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_ANY_IN_BACKGROUND",
                "RUN_ANY_IN_BACKGROUND: ignore\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_IN_BACKGROUND",
                "RUN_IN_BACKGROUND: ignore\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app WAKE_LOCK",
                "WAKE_LOCK: ignore\n",
            )
            .on_shell_err(
                "cmd appops get --user 0 com.example.app START_FOREGROUND",
                "Error: Unknown operation string: START_FOREGROUND\n",
            );
        let log = mock.shell_log();
        let state = state_with(mock);
        let res = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::Strict,
        )
        .await
        .unwrap();
        assert!(res.ok, "Strict block failed: {}", res.message);
        assert_eq!(res.unsupported_ops, vec!["START_FOREGROUND"]);
        assert_eq!(res.state.unwrap().level, BackgroundRestrictionLevel::Strict);
        let ran = log.lock().unwrap().clone();
        assert!(ran.contains(
            &"cmd appops set --user 0 com.example.app RUN_ANY_IN_BACKGROUND ignore".to_string()
        ));
        assert!(ran.contains(&"am kill --user 0 com.example.app".to_string()));
    }

    #[tokio::test]
    async fn silent_exit_zero_failure_caught_by_readback_and_android8_unsupported() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::engine::BackgroundRestrictionLevel;

        // `set` exits 0, `get` still says allow -> must report ok = false.
        let mock = MockAdb::default().on_shell("cmd appops get", "RUN_ANY_IN_BACKGROUND: allow\n");
        let state = state_with(mock);
        let res = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::KeepAsleep,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.message.contains("readback stayed allow"));

        // Android 8: RUN_ANY_IN_BACKGROUND unsupported on read & write.
        let mock8 = MockAdb::default()
            .on_shell_err(
                "RUN_ANY_IN_BACKGROUND",
                "Error: Unknown operation string: RUN_ANY_IN_BACKGROUND\n",
            )
            .on_shell_err(
                "START_FOREGROUND",
                "Error: Unknown operation string: START_FOREGROUND\n",
            )
            .on_shell("RUN_IN_BACKGROUND", "RUN_IN_BACKGROUND: allow\n")
            .on_shell("WAKE_LOCK", "WAKE_LOCK: allow\n");
        let log8 = mock8.shell_log();
        let state8 = state_with(mock8);
        let read8 = app_background_state_impl(&state8, "TV", "com.example.app")
            .await
            .unwrap();
        assert!(!read8.supported);
        assert_eq!(read8.level, BackgroundRestrictionLevel::Unsupported);

        let write8 = set_app_background_restriction_impl(
            &state8,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::Strict,
        )
        .await
        .unwrap();
        assert!(!write8.ok);
        assert!(!log8
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains("RUN_IN_BACKGROUND ignore")));
    }

    #[tokio::test]
    async fn boot_packages_and_recent_background_commands_parse_and_fail_honestly() {
        use crate::commands::test_support::{state_with, MockAdb};

        let mock = MockAdb::default()
            .on_shell(
                "query-receivers",
                "com.plexapp.android/.BootReceiver\ncom.netflix.ninja/.Boot\n",
            )
            .on_shell(
                "procstats",
                "AGGREGATED OVER LAST 3 HOURS:\n  * com.plexapp.android / u0a10 / v1:\n      Bg: 14.0%\n",
            );
        let state = state_with(mock);
        assert_eq!(
            boot_packages_impl(&state, "TV").await.unwrap(),
            vec!["com.netflix.ninja", "com.plexapp.android"]
        );
        let recent = recent_background_packages_impl(&state, "TV").await.unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].package, "com.plexapp.android");

        // `No receivers found` is empty Ok, whereas command errors fail explicitly.
        let mock_empty_boot = MockAdb::default()
            .on_shell("query-receivers", "No receivers found\n")
            .on_shell_err("procstats", "Can't find service: procstats\n");
        let state_empty = state_with(mock_empty_boot);
        assert!(boot_packages_impl(&state_empty, "TV")
            .await
            .unwrap()
            .is_empty());
        assert!(recent_background_packages_impl(&state_empty, "TV")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn strict_to_keep_asleep_clears_secondary_ops_on_simulated_tv() {
        use std::sync::Arc;

        use crate::adb::sim::{fixtures_dir, load_profile, SimulatedAdb, TransportState};
        use crate::engine::{AppListBundle, BackgroundRestrictionLevel};

        let sim = SimulatedAdb::empty();
        let serial = {
            let mut w = sim.world();
            let d = load_profile(&fixtures_dir().join("shield-tv-pro")).expect("profile loads");
            let s = d.serial.clone();
            w.add_device(d);
            w.attach("192.0.2.10:5555", &s, TransportState::Device);
            "192.0.2.10:5555".to_string()
        };
        let state = AppState::new(
            Arc::new(sim),
            AppListBundle::default(),
            tempfile::tempdir().unwrap().keep(),
        )
        .with_entitlement(crate::license::Entitlement::Pro);

        let strict = set_app_background_restriction_impl(
            &state,
            &serial,
            "com.netflix.ninja",
            BackgroundRestrictionMode::Strict,
        )
        .await
        .unwrap();
        assert!(strict.ok, "Strict block failed: {}", strict.message);
        assert_eq!(
            strict.state.unwrap().level,
            BackgroundRestrictionLevel::Strict
        );

        let kept = set_app_background_restriction_impl(
            &state,
            &serial,
            "com.netflix.ninja",
            BackgroundRestrictionMode::KeepAsleep,
        )
        .await
        .unwrap();
        assert!(kept.ok, "Strict -> KeepAsleep failed: {}", kept.message);
        let kept_state = kept.state.unwrap();
        assert_eq!(kept_state.level, BackgroundRestrictionLevel::KeepAsleep);
        for op in kept_state.ops {
            if op.op == "RUN_ANY_IN_BACKGROUND" {
                assert_eq!(op.mode, AppOpMode::Ignore);
            } else {
                assert_eq!(op.mode, AppOpMode::Default, "{} should reset", op.op);
            }
        }
    }

    #[tokio::test]
    async fn reset_reports_failure_when_uid_mode_keeps_restriction() {
        use crate::commands::test_support::{state_with, MockAdb};
        use crate::engine::BackgroundRestrictionLevel;

        let mock = MockAdb::default()
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_ANY_IN_BACKGROUND",
                "Uid mode: RUN_ANY_IN_BACKGROUND: ignore\nRUN_ANY_IN_BACKGROUND: allow\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app RUN_IN_BACKGROUND",
                "No operations.\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app WAKE_LOCK",
                "No operations.\n",
            )
            .on_shell(
                "cmd appops get --user 0 com.example.app START_FOREGROUND",
                "No operations.\n",
            );
        let state = state_with(mock);
        let res = set_app_background_restriction_impl(
            &state,
            "TV",
            "com.example.app",
            BackgroundRestrictionMode::Reset,
        )
        .await
        .unwrap();
        assert!(!res.ok, "Reset must fail when Uid mode remains ignore");
        assert!(res.partial);
        assert_eq!(
            res.state.unwrap().level,
            BackgroundRestrictionLevel::KeepAsleep
        );
    }
}
