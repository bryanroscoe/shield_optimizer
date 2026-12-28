# Current mobile command and UI entitlement matrix

This is current behavior, not a pricing/gate migration. Every registered/invoked command is listed; `BILLING-COMMAND-MATRIX.json` holds the same rows, and `tests/entitlement-preview.test.mjs` fails when a command is registered or removed without updating it. Keep this table in step with the JSON. Free means no Pro entitlement prerequisite; connection, permission, safety and path restrictions still apply. Signed-key activation remains validated, not an unrestricted unlock.

Callers name actual API call sites; `session.svelte.ts` mediates Onboarding/Devices connections and Dashboard/Diagnostics caches. Screens can show Pro badges without blocking navigation. An unused API wrapper is explicitly shown as having no direct caller.

| Command | Current backend gate | Command source (relative to mobile) | API callers |
|---|---|---|---|
| `wireless_discover` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts`, `src/screens/Onboarding.svelte` |
| `wireless_pair` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `wireless_connect` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `wireless_cancel_connect` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `wireless_disconnect` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `wireless_status` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `phone_network` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/phoneNetwork.svelte.ts` |
| `find_remote` | Free | `src-tauri/src/wireless_commands.rs` | `src/components/FindRemoteButton.svelte` |
| `activate_license` | Free in sideload builds; refused in Play builds (`ATVOPT_DISTRIBUTION=play`) | `src-tauri/src/lib.rs` | `src/lib/session.svelte.ts` |
| `get_entitlement` | Free | `src-tauri/src/lib.rs` | `src/lib/session.svelte.ts` |
| `free_disable_status` | Free | `src-tauri/src/lib.rs` | `src/lib/session.svelte.ts` |
| `billing_status` | Free | `src-tauri/src/billing_commands.rs` | `src/lib/billing.svelte.ts` |
| `billing_refresh` | Free | `src-tauri/src/billing_commands.rs` | `src/lib/billing.svelte.ts` |
| `billing_purchase` | Free | `src-tauri/src/billing_commands.rs` | `src/lib/billing.svelte.ts` |
| `billing_tip` | Pro, Play builds only (a tip unlocks nothing) | `src-tauri/src/billing_commands.rs` | `src/lib/billing.svelte.ts` |
| `license_info` | Free | `../crates/core/src/commands/license.rs` | `src/screens/More.svelte` |
| `read_debug_log` | Free | `src-tauri/src/lib.rs` | `src/components/SupportReports.svelte` |
| `collect_diagnostics` | Free | `src-tauri/src/lib.rs` | `src/components/BugReportSheet.svelte` |
| `prepare_bug_report` | Free | `src-tauri/src/bug_report_commands.rs` | `src/components/BugReportSheet.svelte` |
| `redact_bug_note` | Free | `src-tauri/src/bug_report_commands.rs` | `src/components/BugReportSheet.svelte` |
| `send_bug_report` | Free | `src-tauri/src/bug_report_commands.rs` | `src/components/BugReportSheet.svelte` |
| `prepare_app_review` | Free | `src-tauri/src/app_review_commands.rs` | `src/screens/More.svelte` |
| `send_app_review` | Free | `src-tauri/src/app_review_commands.rs` | `src/screens/More.svelte` |
| `read_device_logs` | Free | `../crates/core/src/commands/logcat.rs` | `src/screens/Logs.svelte` |
| `run_shell` | ShellRunner | `../crates/core/src/commands/shell.rs` | `src/screens/Shell.svelte` |
| `telemetry_settings` | Free | `../crates/core/src/commands/telemetry.rs` | `src/App.svelte`, `src/components/BugReportSheet.svelte`, `src/components/SupportReports.svelte`, `src/components/TelemetryNotice.svelte` |
| `set_telemetry_enabled` | Free | `../crates/core/src/commands/telemetry.rs` | `src/components/SupportReports.svelte`, `src/components/TelemetryNotice.svelte` |
| `dismiss_telemetry_notice` | Free | `../crates/core/src/commands/telemetry.rs` | `src/components/TelemetryNotice.svelte` |
| `telemetry_action` | Free | `../crates/core/src/commands/telemetry.rs` | `src/lib/api.ts` |
| `telemetry_error` | Free | `../crates/core/src/commands/telemetry.rs` | `src/lib/api.ts`, `src/main.ts` |
| `list_devices` | Free | `../crates/core/src/commands/devices.rs` | `src/lib/session.svelte.ts` |
| `device_profile` | Free | `../crates/core/src/commands/devices.rs` | No direct API caller |
| `rename_device` | Free | `../crates/core/src/commands/devices.rs` | `src/screens/Devices.svelte` |
| `device_mac_address` | Free | `../crates/core/src/commands/mac_address.rs` | `src/lib/session.svelte.ts`, `src/lib/tvApps.ts` |
| `wake_device` | Free | `../crates/core/src/commands/wake.rs` | `src/lib/session.svelte.ts` |
| `health_report` | Free | `../crates/core/src/commands/health.rs` | `src/lib/session.svelte.ts` |
| `media_report` | Free | `../crates/core/src/commands/health.rs` | `src/screens/Diagnostics.svelte` |
| `resource_sample` | Free | `../crates/core/src/commands/health.rs` | `src/screens/Diagnostics.svelte` |
| `network_check` | Free | `../crates/core/src/commands/health.rs` | `src/components/DiagnosticReports.svelte` |
| `crash_digest` | Free | `../crates/core/src/commands/health.rs` | `src/components/DiagnosticReports.svelte` |
| `app_list_for_device` | Free | `../crates/core/src/commands/health.rs` | `src/lib/session.svelte.ts`, `src/screens/Apps.svelte`, `src/screens/Diagnostics.svelte`, `src/screens/Tweaks.svelte` |
| `report_all` | Free | `../crates/core/src/commands/health.rs` | No direct API caller |
| `list_launchers` | Free | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte` |
| `current_launcher` | Free | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte` |
| `channel_provider_disabled` | Free | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `set_default_launcher` | LauncherTakeover | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `disable_launcher` | CuratedDebloat | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `set_home_any` | LauncherTakeover | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `disable_stock_launcher` | LauncherTakeover | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `disable_setup_helper` | LauncherTakeover | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `fire_os_launcher_status` | Free | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte` |
| `enable_fire_os_launcher` | LauncherTakeover | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `disable_fire_os_launcher` | Free | `../crates/core/src/commands/launcher.rs` | `src/screens/Launcher.svelte` |
| `open_app_details` | Free | `../crates/core/src/commands/fire_os.rs` | `src/components/AppSheetHost.svelte`, `src/components/FireOsToolsSection.svelte`, `src/screens/Apps.svelte` |
| `open_fire_os_setting` | Free | `../crates/core/src/commands/fire_os.rs` | `src/components/FireOsToolsSection.svelte` |
| `list_fire_os_uninstallable_apps` | Free | `../crates/core/src/commands/fire_os.rs` | `src/components/FireOsToolsSection.svelte` |
| `force_stop` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/components/DiagnosticReports.svelte`, `src/screens/Apps.svelte` |
| `clear_app_data` | Free | `../crates/core/src/commands/apps.rs` | `src/components/DiagnosticReports.svelte` |
| `take_screenshot` | Free | `../crates/core/src/commands/screenshot.rs` | `src/screens/Dashboard.svelte` |
| `capture_screen_frame` | Free | `../crates/core/src/commands/screenshot.rs` | `src/screens/Remote.svelte` |
| `package_states` | Free | `../crates/core/src/commands/apps.rs` | `src/lib/session.svelte.ts`, `src/screens/Apps.svelte`, `src/screens/Tweaks.svelte` |
| `list_other_packages` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Apps.svelte` |
| `user_installed_packages` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Apps.svelte` |
| `list_installed_packages` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Backups.svelte`, `src/screens/Diagnostics.svelte`, `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte` |
| `app_memory_map` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte` |
| `app_storage_map` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte` |
| `app_apk_size` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppDetailSheet.svelte` |
| `app_usage_map` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Diagnostics.svelte`, `src/screens/Optimize.svelte` |
| `safety_info` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Diagnostics.svelte`, `src/screens/Optimize.svelte`, `src/components/AppDetailSheet.svelte` |
| `process_safety_info` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Diagnostics.svelte` |
| `trim_caches` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Dashboard.svelte`, `src/screens/Diagnostics.svelte` |
| `trim_memory` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Dashboard.svelte`, `src/screens/Diagnostics.svelte` |
| `list_disabled_system_updates` | Free | `../crates/core/src/commands/apps.rs` | `src/components/DisabledUpdatesCard.svelte` |
| `reclaim_disabled_system_updates` | Free | `../crates/core/src/commands/apps.rs` | `src/components/DisabledUpdatesCard.svelte` |
| `disable_package` | conditional: 1 free disable for Safe non-launcher catalog apps when configured; otherwise CuratedDebloat | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Optimize.svelte`, `src/screens/Tweaks.svelte` |
| `enable_package` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte`, `src/screens/Tweaks.svelte` |
| `uninstall_package` | CuratedDebloat | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Optimize.svelte` |
| `reinstall_existing` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte` |
| `set_app_permission` | AppPermissionWrite | `../crates/core/src/commands/apps.rs` | `src/screens/Tweaks.svelte` |
| `app_permission_state` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Tweaks.svelte` |
| `set_app_op` | AppPermissionWrite | `../crates/core/src/commands/apps.rs` | No direct API caller |
| `get_app_op` | Free | `../crates/core/src/commands/apps.rs` | No direct API caller |
| `app_background_state` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppDetailSheet.svelte` |
| `set_app_background_restriction` | AppPermissionWrite | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte` |
| `boot_packages` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Apps.svelte` |
| `recent_background_packages` | Free | `../crates/core/src/commands/apps.rs` | `src/screens/Apps.svelte` |
| `open_play_store` | Free | `../crates/core/src/commands/apps.rs` | `src/components/AppSheetHost.svelte`, `src/screens/Apps.svelte`, `src/screens/Launcher.svelte` |
| `remote_open` | Free | `../crates/core/src/commands/input.rs` | No mobile API wrapper or direct caller |
| `remote_close` | Free | `../crates/core/src/commands/input.rs` | No mobile API wrapper or direct caller |
| `send_text` | Free | `../crates/core/src/commands/input.rs` | `src/screens/Remote.svelte` |
| `send_key` | Free | `../crates/core/src/commands/input.rs` | `src/screens/Remote.svelte` |
| `open_settings` | Free | `../crates/core/src/commands/input.rs` | `src/components/VolumeRouteNote.svelte`, `src/screens/Remote.svelte` |
| `volume_route` | Free | `../crates/core/src/commands/input.rs` | `src/components/VolumeRouteNote.svelte` |
| `open_volume_setup` | Free | `../crates/core/src/commands/input.rs` | `src/components/VolumeRouteNote.svelte` |
| `list_launchable_apps` | Free | `../crates/core/src/commands/input.rs` | `src/screens/Remote.svelte` |
| `get_app_icon` | Free | `../crates/core/src/commands/input.rs` | `src/lib/appIcons.svelte.ts` |
| `launch_app` | Free | `../crates/core/src/commands/input.rs` | `src/screens/Remote.svelte` |
| `remote_volume_keys` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/remote-volume.ts` |
| `remote_warm` | Free | `../crates/core/src/commands/input.rs` | `src/screens/Remote.svelte` |
| `panic_recovery` | Free | `../crates/core/src/commands/recovery.rs` | `src/screens/More.svelte` |
| `reboot_device` | conditional: normal Free; recovery/bootloader AdvancedReboot | `../crates/core/src/commands/reboot.rs` | `src/screens/Dashboard.svelte`, `src/screens/More.svelte` |
| `prepare_optimize` | Free | `../crates/core/src/commands/optimize.rs` | `src/screens/Optimize.svelte` |
| `apply_performance_settings` | TweaksWrite | `../crates/core/src/commands/optimize.rs` | `src/screens/Optimize.svelte` |
| `get_tweaks` | Free | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `write_setting` | TweaksWrite | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `get_display_scaling` | Free | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `set_display_scaling` | TweaksWrite | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `get_private_dns` | Free | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `set_private_dns` | TweaksWrite | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `set_performance_tuning` | TweaksWrite | `../crates/core/src/commands/tuning.rs` | `src/screens/Tweaks.svelte` |
| `delete_snapshot` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Snapshots.svelte` |
| `snapshot_dir_path` | Snapshot | `../crates/core/src/commands/snapshot.rs` | No direct API caller |
| `list_snapshots` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Snapshots.svelte` |
| `save_snapshot` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Launcher.svelte`, `src/screens/Optimize.svelte`, `src/screens/Snapshots.svelte` |
| `apply_snapshot` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Snapshots.svelte` |
| `preview_apply` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Snapshots.svelte` |
| `check_snapshot_drift` | Snapshot | `../crates/core/src/commands/snapshot.rs` | `src/screens/Snapshots.svelte` |
| `list_remote_dir` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Files.svelte` |
| `pull_file` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Files.svelte` |
| `backup_apk` | Free | `src-tauri/src/file_commands.rs` | `src/components/AppDetailSheet.svelte`, `src/screens/Backups.svelte` |
| `restore_apk_backup` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Backups.svelte` |
| `list_backups` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Backups.svelte` |
| `delete_backup` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Backups.svelte` |
| `find_files` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Files.svelte` |
| `delete_path` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Files.svelte` |
| `list_storage_volumes` | Free | `src-tauri/src/file_commands.rs` | `src/screens/Files.svelte` |
| `export_file` | Free | `src-tauri/src/export_commands.rs` | `src/components/ExportActions.svelte` |
| `import_pick` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Files.svelte`, `src/screens/Launcher.svelte`, `src/screens/Sideload.svelte` |
| `discard_import` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Files.svelte`, `src/screens/Launcher.svelte`, `src/screens/Sideload.svelte` |
| `upload_conflicts` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Files.svelte` |
| `upload_imported` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Files.svelte` |
| `inspect_imported_apks` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Sideload.svelte` |
| `install_imported_apks` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Sideload.svelte` |
| `install_verified_launcher_apk` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Launcher.svelte` |
| `remote2_discover` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/RemoteSetup.svelte` |
| `remote2_list_saved` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_pair_start` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/RemoteSetup.svelte` |
| `remote2_pair_finish` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/RemoteSetup.svelte` |
| `remote2_pair_cancel` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/RemoteSetup.svelte` |
| `remote2_connect` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_disconnect` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_status` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_send_key` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/Remote.svelte` |
| `remote2_send_text` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/Remote.svelte` |
| `remote2_launch_app` | Free | `src-tauri/src/remote2_commands.rs` | `src/screens/Remote.svelte` |
| `remote2_rename` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_forget` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_verify_adb_link` | Free | `src-tauri/src/remote2_commands.rs` | `src/lib/remote2.svelte.ts` |
| `remote2_take_launch_target` | Free | `src-tauri/src/remote2_commands.rs` | `src/App.svelte` |
| `tv_runtime_info` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/tvMode.svelte.ts` |
| `wireless_connect_self` | Free | `src-tauri/src/wireless_commands.rs` | `src/lib/session.svelte.ts` |
| `install_companion_apk` | Free | `src-tauri/src/import_commands.rs` | `src/screens/Sideload.svelte` |
| `companion_status` | Free | `../crates/core/src/commands/tv_companion.rs` | `src/screens/Sideload.svelte` |
| `launch_companion_on_tv` | Free | `../crates/core/src/commands/tv_companion.rs` | `src/screens/Sideload.svelte` |
| `plugin:opener|open_url` | Free | `src/lib/api.ts (scoped opener plugin)` | `src/components/AppReportSheet.svelte`, `src/components/BugReportSheet.svelte`, `src/components/SupportReports.svelte`, `src/screens/Catalog.svelte`, `src/screens/Launcher.svelte`, `src/screens/More.svelte`, `src/screens/Optimize.svelte`, `src/screens/Sideload.svelte` |

## UI and recovery findings

- Onboarding/Devices and compatibility reads are Free. Read errors/unknown evidence must stay honest.
- More marks Optimize, Launcher, Snapshots and Shell as Pro tools; navigation is still allowed, with per-action LOCKED handling. Tweaks current-value reads are Free; setters are Pro.
- Apps enable/reinstall, Optimize plan preview, Optimize restore (re-enabling apps without animation tweaks), and More emergency recovery are Free; emergency recovery re-enables disabled packages rather than undoing every change. Mobile also enables a persisted 1-free-disable trial in `disable_package` scoped strictly to reviewed `Safe` non-launcher catalog packages, counted only after the TV confirms success; uninstall, Caution/High risk/Unknown apps, launchers, and animation tweaks remain Pro.
- Snapshots list/delete/apply are Pro-gated. Snapshot apply can disable packages and change settings, so it cannot be made Free as arbitrary undo.
- Settings, permission and Home before-value restore remain gated or incomplete. A bounded journal/undo mechanism needs separate review. This slice creates no persistent journal and does not make arbitrary writes free.
- FileManager/BackupClone enum labels do not imply enforcement: mobile file/backup handlers currently have no Pro prerequisite. No gate changes are proposed here.
- Import (2026-11-09) is Free: `import_pick`, `discard_import`, Upload to TV (`upload_conflicts`, `upload_imported`) and Install APK (`inspect_imported_apks`, `install_imported_apks`). This follows the rule above (file transfer and APK restore are Free on mobile) and desktop, whose `install_apk` and file push have no Pro gate. Installing an APK is not a curated disable action, so the do-not-disable list doesn't apply; it is also not a safety claim, and the screen says the app doesn't vouch for the file. Upload stays `/sdcard`-confined like delete.
- Remote basic input, file paths, package names, safety checks and connection-generation fencing remain independent safety boundaries.
- The entitlement preview is isolated and unused by session/backend authorization. The real Play adapter (`tauri-plugin-atv-billing`) only reports what Play returned; `billing_commands.rs` verifies the signed purchase before Pro, and a purchase callback alone never grants it. There is no verification server.
- Play-sourced Pro and license-key Pro are separate sources feeding the same `require_pro` gate. A refund or revocation removes only the Play source; every Free row above stays Free (`refund_downgrades_pro_gates_but_recovery_stays_free`).

## Entitlement preview boundary

`entitlementPreview.ts` is a pure, ephemeral reducer. `EntitlementPreview.svelte` is an isolated
presentation component and is not imported into the running app. Only the test harness mounts
it; the simulated store lives under tests and cannot emit a verified verdict. Neither modifies
`session.entitlement`, AppState, license files, TV state or purchase history. Verified/revoked
reducer events are simulation inputs, not an implemented security boundary or provider verdict.
The production path is separate: on-device Play verification v1 (see
[`BILLING-IMPLEMENTATION-PLAN.md`](BILLING-IMPLEMENTATION-PLAN.md) "Implemented v1"). There is still no
verification server, account system, tip URL or before-value journal; bounded Free settings undo
remains unbuilt (tracked in GitHub issue [#459](https://github.com/bryanroscoe/shield_optimizer/issues/459)).

Shared-core tests named `free_user_can_` exercise the real recovery implementations against mock
ADB after an entitlement downgrade (not physical devices). The emergency recovery wrapper delegates
to a private helper so the Free-state path can be called in a unit test. The matrix coverage test
detects added/removed registered commands; it is not a substitute for reviewing future gate
changes or auditing every indirect call chain.
