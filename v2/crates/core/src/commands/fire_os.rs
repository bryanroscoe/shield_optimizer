//! Fire OS native tools — Settings quick-launch shortcuts, native App Info
//! opener, and Fire OS 8's read-only `SystemAppUninstall` inspector.
//!
//! All three commands are read-only or navigation-only (Free tier) and never
//! bypass Fire OS protected-package restrictions or mutate device settings
//! behind the user's back.

use tauri::State;

use crate::adb::{shell_batch, split_batch, AdbDriver};
use crate::engine::{
    classify_apk_path, open_app_details_command, parse_am_start_outcome, parse_du_kb,
    parse_uninstallable_provider_output, sort_uninstallable_apps, FireOsSetting,
    FireOsUninstallableApp, FireOsUninstallableReport, UninstallableProviderRead,
    SYSTEM_APP_UNINSTALL_URI,
};

use super::apps::ActionResult;
use super::{quote_shell_arg, AppState};

/// `open_app_details` — open the TV's native App Info screen for `package`
/// (`android.settings.APPLICATION_DETAILS_SETTINGS`). Useful on Fire OS (which
/// has no Google Play Store) so users can inspect or use Amazon's built-in
/// Uninstall button for uninstallable system apps.
#[tauri::command]
pub async fn open_app_details(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<ActionResult, String> {
    open_app_details_impl(state.inner(), &serial, &package).await
}

pub async fn open_app_details_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<ActionResult, String> {
    let cmd = match open_app_details_command(package) {
        Ok(c) => c,
        Err(msg) => {
            return Ok(ActionResult {
                ok: false,
                message: msg.to_string(),
                partial: false,
            });
        }
    };
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(serial, &cmd)
        .await
        .map_err(|e| format!("open app info: {e}"))?;
    match parse_am_start_outcome(&out.stdout, &out.stderr, out.exit_code) {
        Ok(()) => Ok(ActionResult {
            ok: true,
            message: format!("Opened App Info on the TV for {package}."),
            partial: false,
        }),
        Err(err) => Ok(ActionResult {
            ok: false,
            message: format!("Couldn't open App Info for {package}: {err}"),
            partial: false,
        }),
    }
}

/// `open_fire_os_setting` — open one allowlisted Fire TV Settings screen on the
/// TV. Amazon routes many standard `android.settings.*` actions to dummy
/// handlers, so Fire TV needs its own `com.amazon.device.settings.action.*`
/// intents.
#[tauri::command]
pub async fn open_fire_os_setting(
    state: State<'_, AppState>,
    serial: String,
    setting: FireOsSetting,
) -> Result<ActionResult, String> {
    open_fire_os_setting_impl(state.inner(), &serial, setting).await
}

pub async fn open_fire_os_setting_impl(
    state: &AppState,
    serial: &str,
    setting: FireOsSetting,
) -> Result<ActionResult, String> {
    let adb = state.adb_snapshot().await;
    let cmd = setting.am_start_command();
    let out = adb
        .shell(serial, &cmd)
        .await
        .map_err(|e| format!("open Fire OS setting: {e}"))?;
    match parse_am_start_outcome(&out.stdout, &out.stderr, out.exit_code) {
        Ok(()) => Ok(ActionResult {
            ok: true,
            message: format!("Opened {} on the TV.", setting.label()),
            partial: false,
        }),
        Err(err) => Ok(ActionResult {
            ok: false,
            message: format!("Couldn't open {} on this TV: {err}", setting.label()),
            partial: false,
        }),
    }
}

/// `list_fire_os_uninstallable_apps` — read Fire OS 8's `SystemAppUninstall`
/// provider to see which preinstalled Amazon apps can be uninstalled down to a
/// stub from Amazon's App Info screen, along with each downloaded copy's size.
#[tauri::command]
pub async fn list_fire_os_uninstallable_apps(
    state: State<'_, AppState>,
    serial: String,
) -> Result<FireOsUninstallableReport, String> {
    list_fire_os_uninstallable_apps_impl(state.inner(), &serial).await
}

pub async fn list_fire_os_uninstallable_apps_impl(
    state: &AppState,
    serial: &str,
) -> Result<FireOsUninstallableReport, String> {
    let adb = state.adb_snapshot().await;
    list_uninstallable_with_driver(state, adb.as_ref(), serial).await
}

async fn list_uninstallable_with_driver(
    state: &AppState,
    adb: &dyn AdbDriver,
    serial: &str,
) -> Result<FireOsUninstallableReport, String> {
    let query_cmd = format!("content query --uri {SYSTEM_APP_UNINSTALL_URI}");
    let query_out = adb
        .shell(serial, &query_cmd)
        .await
        .map_err(|e| format!("SystemAppUninstall query: {e}"))?;

    let packages = match parse_uninstallable_provider_output(
        &query_out.stdout,
        &query_out.stderr,
        query_out.exit_code,
    ) {
        UninstallableProviderRead::Unsupported => {
            return Ok(FireOsUninstallableReport {
                supported: false,
                apps: Vec::new(),
                note: Some(
                    "This TV doesn't expose Amazon's uninstallable system-apps list (available on Fire OS 8)."
                        .to_string(),
                ),
            });
        }
        UninstallableProviderRead::Unreadable(msg) => {
            return Err(format!(
                "Couldn't read Amazon's uninstallable apps list: {msg}"
            ));
        }
        UninstallableProviderRead::Supported(pkgs) if pkgs.is_empty() => {
            return Ok(FireOsUninstallableReport {
                supported: true,
                apps: Vec::new(),
                note: Some(
                    "Amazon didn't list any uninstallable system apps on this Fire TV.".to_string(),
                ),
            });
        }
        UninstallableProviderRead::Supported(pkgs) => pkgs,
    };

    // One batched round-trip for `pm path` across all listed packages.
    let path_cmds: Vec<String> = packages.iter().map(|p| format!("pm path {p}")).collect();
    let path_refs: Vec<&str> = path_cmds.iter().map(String::as_str).collect();
    let path_out = shell_batch(adb, serial, &path_refs)
        .await
        .map_err(|e| format!("pm path batch: {e}"))?;
    let path_sections = split_batch(&path_out.stdout, packages.len());

    let mut apps = Vec::with_capacity(packages.len());
    let mut size_targets: Vec<(usize, String)> = Vec::new();
    for (idx, pkg) in packages.into_iter().enumerate() {
        let section = path_sections.get(idx).map(String::as_str).unwrap_or("");
        let (copy_state, data_dir) = classify_apk_path(section);
        let name = state
            .app_lists
            .find(&pkg)
            .map(|e| e.name.clone())
            .or_else(|| state.known_names.get(&pkg).map(|k| k.name.clone()));
        if let Some(dir) = data_dir {
            size_targets.push((idx, dir));
        }
        apps.push(FireOsUninstallableApp {
            package: pkg,
            name,
            state: copy_state,
            size_kb: None,
        });
    }

    // Best-effort single batched `du -sk` for packages with a downloaded copy in `/data/`.
    if !size_targets.is_empty() {
        let du_cmds: Vec<String> = size_targets
            .iter()
            .map(|(_, dir)| format!("du -sk {}", quote_shell_arg(dir)))
            .collect();
        let du_refs: Vec<&str> = du_cmds.iter().map(String::as_str).collect();
        if let Ok(du_out) = shell_batch(adb, serial, &du_refs).await {
            let du_sections = split_batch(&du_out.stdout, size_targets.len());
            for (slot, (app_idx, _)) in size_targets.iter().enumerate() {
                if let Some(section) = du_sections.get(slot) {
                    apps[*app_idx].size_kb = parse_du_kb(section);
                }
            }
        }
    }

    sort_uninstallable_apps(&mut apps);
    Ok(FireOsUninstallableReport {
        supported: true,
        apps,
        note: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::BATCH_SEPARATOR;
    use crate::commands::test_support::{state_with, MockAdb};
    use crate::engine::FireOsAppCopyState;
    use crate::license::Entitlement;

    #[tokio::test]
    async fn open_app_details_rejects_bad_package_and_runs_valid_intent() {
        let bad = open_app_details_impl(&state_with(MockAdb::default()), "TV", "bad;rm")
            .await
            .unwrap();
        assert!(!bad.ok);

        let mock = MockAdb::default().on_shell(
            "APPLICATION_DETAILS_SETTINGS",
            "Starting: Intent { act=android.settings.APPLICATION_DETAILS_SETTINGS dat=package:com.amazon.cloud9 }\n",
        );
        let log = mock.shell_log();
        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let res = open_app_details_impl(&state, "TV", "com.amazon.cloud9")
            .await
            .unwrap();
        assert!(res.ok, "{}", res.message);
        assert!(log.lock().unwrap().iter().any(|c| {
            c == "am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:com.amazon.cloud9"
        }));
    }

    #[tokio::test]
    async fn open_fire_os_setting_launches_allowlisted_intent_and_surfaces_errors() {
        let mock = MockAdb::default().on_shell(
            "PRIVACY_SETTINGS",
            "Starting: Intent { act=com.amazon.device.settings.action.PRIVACY_SETTINGS }\n",
        );
        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let ok = open_fire_os_setting_impl(&state, "TV", FireOsSetting::Privacy)
            .await
            .unwrap();
        assert!(ok.ok, "{}", ok.message);

        let missing = MockAdb::default().on_shell(
            "DATA_MONITOR",
            "Starting: Intent { act=com.amazon.device.settings.action.DATA_MONITOR }\nError: Activity not started, unable to resolve Intent\n",
        );
        let fail =
            open_fire_os_setting_impl(&state_with(missing), "TV", FireOsSetting::DataMonitoring)
                .await
                .unwrap();
        assert!(!fail.ok);
        assert!(fail.message.contains("Data Monitoring"));
    }

    #[tokio::test]
    async fn list_uninstallable_apps_parses_full_with_size_and_stubs() {
        let query_reply = "\
Row: 0 uninstallSupportedAppsKey=com.amazon.bueller.music
Row: 1 uninstallSupportedAppsKey=com.amazon.cloud9
Row: 2 uninstallSupportedAppsKey=com.amazon.minitv.android.app
";
        let paths_reply = format!(
            "package:/system/priv-app/MusicStub/MusicStub.apk\n{BATCH_SEPARATOR}\npackage:/data/app/~~abc==/com.amazon.cloud9-1/base.apk\n{BATCH_SEPARATOR}\n\n"
        );
        let du_reply = "179200\t/data/app/~~abc==/com.amazon.cloud9-1\n";
        let mock = MockAdb::default()
            .on_shell("SystemAppUninstall", query_reply)
            .on_shell("pm path com.amazon.bueller.music", &paths_reply)
            .on_shell("du -sk", du_reply);

        let state = state_with(mock).with_entitlement(Entitlement::Free);
        let report = list_fire_os_uninstallable_apps_impl(&state, "TV")
            .await
            .unwrap();
        assert!(report.supported);
        assert!(report.note.is_none());
        assert_eq!(report.apps.len(), 3);
        assert_eq!(report.apps[0].package, "com.amazon.cloud9");
        assert_eq!(report.apps[0].state, FireOsAppCopyState::Full);
        assert_eq!(report.apps[0].size_kb, Some(179_200));
        assert_eq!(report.apps[1].package, "com.amazon.bueller.music");
        assert_eq!(report.apps[1].state, FireOsAppCopyState::Stub);
        assert_eq!(report.apps[1].size_kb, None);
        assert_eq!(report.apps[2].package, "com.amazon.minitv.android.app");
        assert_eq!(report.apps[2].state, FireOsAppCopyState::Missing);
    }

    #[tokio::test]
    async fn list_uninstallable_apps_handles_unsupported_provider_cleanly() {
        let mock = MockAdb::default().on_shell_exit(
            "SystemAppUninstall",
            "Error while accessing provider:com.amazon.provider.SystemAppUninstall\nCould not find provider",
            1,
        );
        let report = list_fire_os_uninstallable_apps_impl(&state_with(mock), "TV")
            .await
            .unwrap();
        assert!(!report.supported);
        assert!(report.apps.is_empty());
        assert!(report.note.as_deref().unwrap_or("").contains("Fire OS 8"));
    }
}
