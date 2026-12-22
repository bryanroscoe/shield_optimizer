use std::sync::Arc;

use super::*;
use crate::commands::{devices, launcher, AppState};
use crate::engine::AppListBundle;

fn profile(name: &str) -> Device {
    load_profile(&fixtures_dir().join(name)).expect("profile loads")
}

fn state(sim: &SimulatedAdb) -> AppState {
    AppState::new(
        Arc::new(sim.clone()),
        AppListBundle::default(),
        tempfile::tempdir().unwrap().keep(),
    )
    .with_entitlement(crate::license::Entitlement::Pro)
}

fn shield_world() -> SimulatedAdb {
    let sim = SimulatedAdb::empty();
    {
        let mut w = sim.world();
        let d = profile("shield-tv-pro");
        let serial = d.serial.clone();
        w.add_device(d);
        w.attach("192.0.2.1:5555", &serial, TransportState::Device);
    }
    sim
}

#[tokio::test]
async fn shield_profile_lists_as_a_shield() {
    let sim = shield_world();
    let st = state(&sim);
    let list = devices::list_devices_impl(&st).await.unwrap();
    assert_eq!(list.len(), 1);
    let d = &list[0];
    assert_eq!(d.serial, "192.0.2.1:5555");
    assert_eq!(
        d.properties.as_ref().unwrap().serial_number,
        "1324619053514"
    );
    assert_eq!(d.properties.as_ref().unwrap().leanback, Some(true));
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn the_simulated_shield_answers_a_role_read() {
    let sim = shield_world();
    let roles = crate::commands::apps::read_active_roles(&sim, "192.0.2.1:5555").await;
    assert_eq!(
        roles.keyboard.as_deref(),
        Some("com.google.android.inputmethod.latin")
    );
    // Synthetic coverage, not captured evidence: the profile has no
    // webviewupdate capture, so this checks only that the simulator's own
    // reply parses. It says nothing about which provider a real Shield uses.
    assert!(roles.webview.is_some());
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn a_supplied_webview_reply_decides_the_provider() {
    let sim = shield_world();
    {
        let mut w = sim.world();
        let serial = profile("shield-tv-pro").serial;
        let device = w.devices.get_mut(&serial).expect("the Shield");
        device.texts.insert(
            "dumpsys webviewupdate".into(),
            "Current WebView Update Service state\n  Current WebView package (name, version): \
             (com.android.chrome, 120.0)\n"
                .into(),
        );
    }
    let roles = crate::commands::apps::read_active_roles(&sim, "192.0.2.1:5555").await;
    assert_eq!(roles.webview.as_deref(), Some("com.android.chrome"));
}

#[tokio::test]
async fn a_phone_answering_no_to_leanback_still_profiles() {
    let sim = SimulatedAdb::empty();
    {
        let mut w = sim.world();
        let d = profile("pixel-10-pro");
        let serial = d.serial.clone();
        w.add_device(d);
        w.attach("192.0.2.1:41235", &serial, TransportState::Device);
    }
    let st = state(&sim);
    let list = devices::list_devices_impl(&st).await.unwrap();
    assert_eq!(list[0].properties.as_ref().unwrap().leanback, Some(false));
    // The bare read exits 1, as `pm has-feature` does on a device.
    let out = sim
        .shell(
            "192.0.2.1:41235",
            "pm has-feature android.software.leanback",
        )
        .await;
    assert!(out.is_err());
}

#[tokio::test]
async fn forget_drops_every_transport_of_one_device() {
    let sim = shield_world();
    {
        let mut w = sim.world();
        w.attach(
            "adb-1324619053514-abc._adb-tls-connect._tcp",
            "1324619053514",
            TransportState::Device,
        );
    }
    let st = state(&sim);
    assert_eq!(devices::list_devices_impl(&st).await.unwrap().len(), 1);
    let result = devices::forget_device_impl(&st, "192.0.2.1:5555")
        .await
        .unwrap();
    assert_eq!(result.disconnected.len(), 2);
    assert!(sim.world().transports.is_empty());
}

#[tokio::test]
async fn launcher_rows_are_home_handlers_and_switching_moves_home() {
    let sim = shield_world();
    let st = state(&sim);
    let rows = launcher::list_launchers_impl(&st, "192.0.2.1:5555")
        .await
        .unwrap();
    assert!(!rows.is_empty());
    let stock = super::stock_launchers();
    let home = sim
        .world()
        .devices
        .get_mut("1324619053514")
        .unwrap()
        .resolve_home(&stock);
    assert_eq!(
        home.as_deref(),
        Some("com.spocky.projengmenu/.ui.home.MainActivity")
    );
    // Disabling the only real launcher leaves Settings' fallback.
    sim.world()
        .setup_shell(
            "1324619053514",
            "pm disable-user --user 0 com.spocky.projengmenu",
        )
        .unwrap();
    let home = sim
        .world()
        .devices
        .get_mut("1324619053514")
        .unwrap()
        .resolve_home(&stock);
    assert_eq!(
        home.as_deref(),
        Some("com.android.tv.settings/.system.FallbackHome")
    );
}

#[tokio::test]
async fn launchable_apps_list_and_open_without_gaps() {
    use crate::commands::input;
    let sim = shield_world();
    let st = state(&sim);
    let apps = input::list_launchable_apps_impl(&st, "192.0.2.1:5555")
        .await
        .unwrap();
    let find = |pkg: &str| apps.iter().find(|a| a.package == pkg);
    assert!(find("com.plexapp.android").is_some_and(|a| a.tv));
    assert!(find("com.google.android.youtube.tv").is_some_and(|a| a.tv));
    assert!(
        find("com.spocky.projengmenu").is_none(),
        "Home apps aren't modelled as launchable"
    );
    assert!(
        find("com.nvidia.tegrazone3").is_none(),
        "a disabled app isn't listed"
    );

    let generation = st.begin_remote_generation("192.0.2.1:5555").await.unwrap();
    let opened = input::launch_app_impl(
        &st,
        "192.0.2.1:5555",
        "com.plexapp.android",
        Some(generation),
    )
    .await
    .unwrap();
    assert!(opened.ok, "{}", opened.message);
    sim.world()
        .setup_shell(
            "1324619053514",
            "pm disable-user --user 0 com.plexapp.android",
        )
        .unwrap();
    let refused = input::launch_app_impl(
        &st,
        "192.0.2.1:5555",
        "com.plexapp.android",
        Some(generation),
    )
    .await
    .unwrap();
    assert!(!refused.ok);
    assert!(
        refused.message.contains("no launch activity"),
        "a disabled app has no launch activity to open: {}",
        refused.message
    );
    let wrong_class = sim
        .shell(
            "192.0.2.1:5555",
            "am start -n com.google.android.youtube.tv/.Missing",
        )
        .await
        .unwrap();
    assert!(
        wrong_class.stdout.contains("does not exist"),
        "{}",
        wrong_class.stdout
    );
    let started = sim
        .world()
        .devices
        .get("1324619053514")
        .unwrap()
        .started
        .clone();
    let plex: Vec<_> = started
        .iter()
        .filter(|s| s.contains("com.plexapp.android/"))
        .collect();
    assert_eq!(
        plex.len(),
        1,
        "started once, and never once disabled: {started:?}"
    );
    assert!(
        plex[0].starts_with("-n com.plexapp.android/.MainActivity"),
        "an explicit component: {started:?}"
    );
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn faults_fire_on_one_batched_section() {
    let sim = shield_world();
    sim.world().faults.push(FaultRule {
        serial: None,
        scope: FaultScope::Shell,
        matches: "getprop ro.build.version.sdk".into(),
        effect: FaultEffect::Output {
            stdout: "99\n".into(),
            exit_code: 0,
        },
        times: Some(1),
        after: 0,
        fired: 0,
    });
    let st = state(&sim);
    let d = devices::list_devices_impl(&st).await.unwrap();
    assert_eq!(d[0].properties.as_ref().unwrap().sdk_level, "99");
    let d = devices::list_devices_impl(&st).await.unwrap();
    assert_eq!(d[0].properties.as_ref().unwrap().sdk_level, "30");
}

// Measured on a Shield TV Pro (Android 11) for #99: writing the global key
// left Android's cached-process limit at 32.
#[tokio::test]
async fn the_background_process_limit_key_does_not_move_the_real_limit() {
    use crate::commands::tuning::get_tweaks_for;
    let sim = shield_world();
    let before = get_tweaks_for(&sim, "192.0.2.1:5555").await.unwrap();
    assert_eq!(before.background_process_limit.as_deref(), Some("2"));
    assert_eq!(before.cached_process_limit, Some(32));
    sim.shell(
        "192.0.2.1:5555",
        "settings put global background_process_limit 1",
    )
    .await
    .unwrap();
    let after = get_tweaks_for(&sim, "192.0.2.1:5555").await.unwrap();
    assert_eq!(after.background_process_limit.as_deref(), Some("1"));
    assert_eq!(after.cached_process_limit, Some(32));
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn real_performance_tuning_controls_update_and_verify_against_simulated_shield() {
    use crate::commands::tuning::{get_tweaks_for, set_performance_tuning_impl};
    use crate::engine::tuning::{
        CachedProcessCap, PerformanceTuningAction, TuningToggleState, WakeupBackend,
    };

    let sim = shield_world();
    let serial = "192.0.2.1:5555";

    let initial = get_tweaks_for(&sim, serial).await.unwrap();
    assert!(initial.performance.device_config_supported);
    assert_eq!(
        initial.performance.alarm_backend,
        WakeupBackend::GlobalConstants
    );
    assert_eq!(
        initial.performance.jobscheduler_backend,
        WakeupBackend::GlobalConstants
    );
    assert_eq!(initial.cached_process_limit, Some(32));
    assert_eq!(initial.performance.use_compaction_live, Some(false));
    assert_eq!(
        initial.performance.slow_service_restarts,
        TuningToggleState::Off
    );
    assert_eq!(initial.performance.bg_cpu_limit, TuningToggleState::Off);
    assert_eq!(initial.performance.fewer_wakeups, TuningToggleState::Off);

    // 1. Real background process cap (8 -> 4 -> reset).
    let res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::BackgroundProcessCap {
            preset: CachedProcessCap::Moderate,
        },
        None,
    )
    .await
    .unwrap();
    assert!(res.ok, "{}", res.message);
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.cached_process_limit, Some(8));
    assert_eq!(
        t.performance.max_cached_processes_override.as_deref(),
        Some("8")
    );

    let res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::BackgroundProcessCap {
            preset: CachedProcessCap::Strict,
        },
        None,
    )
    .await
    .unwrap();
    assert!(res.ok, "{}", res.message);
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.cached_process_limit, Some(4));

    let res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::BackgroundProcessCap {
            preset: CachedProcessCap::Reset,
        },
        None,
    )
    .await
    .unwrap();
    assert!(res.ok, "{}", res.message);
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.cached_process_limit, Some(32));
    assert_eq!(t.performance.max_cached_processes_override, None);

    // 2. App compaction (true -> reset).
    let res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::AppCompaction { enabled: true },
        None,
    )
    .await
    .unwrap();
    assert!(res.ok, "{}", res.message);
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.use_compaction_live, Some(true));
    assert_eq!(
        t.performance.use_compaction_override.as_deref(),
        Some("true")
    );

    let res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::AppCompaction { enabled: false },
        None,
    )
    .await
    .unwrap();
    assert!(res.ok, "{}", res.message);
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.use_compaction_live, Some(false));
    assert_eq!(t.performance.use_compaction_override, None);

    // 3. Slow service restarts & BG CPU limit share activity_manager_constants cleanly.
    sim.shell(
        serial,
        "settings put global activity_manager_constants custom_user_key=99",
    )
    .await
    .unwrap();
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::SlowServiceRestarts { enabled: true },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::BgCpuLimit { enabled: true },
            None,
        )
        .await
        .unwrap()
        .ok
    );

    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.slow_service_restarts, TuningToggleState::On);
    assert_eq!(t.performance.bg_cpu_limit, TuningToggleState::On);
    assert!(t
        .performance
        .activity_manager_constants
        .as_deref()
        .unwrap()
        .contains("custom_user_key=99"));

    // Disabling SlowServiceRestarts keeps BgCpuLimit & custom_user_key.
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::SlowServiceRestarts { enabled: false },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.slow_service_restarts, TuningToggleState::Off);
    assert_eq!(t.performance.bg_cpu_limit, TuningToggleState::On);
    assert!(t
        .performance
        .activity_manager_constants
        .as_deref()
        .unwrap()
        .contains("custom_user_key=99"));

    // 4. Fewer wake-ups on Android 11 (SDK 30): uses global.job_scheduler_constants
    // (preserving unrelated keys), never writes device_config.jobscheduler, and verifies dumpsys.
    sim.shell(
        serial,
        "settings put global job_scheduler_constants heavy_use_factor=0.9",
    )
    .await
    .unwrap();
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.fewer_wakeups, TuningToggleState::On);
    assert_eq!(t.performance.alarm_wakeups, Some(TuningToggleState::On));
    assert_eq!(
        t.performance.jobscheduler_wakeups,
        Some(TuningToggleState::On)
    );
    let js_val = t.performance.job_scheduler_constants.as_deref().unwrap();
    assert!(js_val.contains("heavy_use_factor=0.9"), "{js_val}");
    assert!(js_val.contains("max_job_max_bg_on_normal=2"), "{js_val}");
    assert!(js_val.contains("max_job_max_bg_off_normal=2"), "{js_val}");
    assert!(
        js_val.contains("min_ready_non_active_jobs_count=10"),
        "{js_val}"
    );
    {
        let w = sim.world();
        let d = w.devices.get(SHIELD_SERIAL).unwrap();
        assert!(
            d.device_config
                .get("jobscheduler")
                .map_or(0, std::collections::BTreeMap::len)
                == 0,
            "SDK 30 must not write device_config jobscheduler: {:?}",
            d.device_config
        );
    }

    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::FewerWakeups { enabled: false },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.fewer_wakeups, TuningToggleState::Off);
    assert_eq!(t.performance.alarm_manager_constants, None);
    assert_eq!(
        t.performance.job_scheduler_constants.as_deref(),
        Some("heavy_use_factor=0.9")
    );

    // Without unrelated keys, Reset deletes global.job_scheduler_constants completely.
    sim.shell(serial, "settings delete global job_scheduler_constants")
        .await
        .unwrap();
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::FewerWakeups { enabled: true },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    assert!(
        set_performance_tuning_impl(
            &sim,
            serial,
            PerformanceTuningAction::FewerWakeups { enabled: false },
            None,
        )
        .await
        .unwrap()
        .ok
    );
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.job_scheduler_constants, None);
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn pre_android_10_device_reports_device_config_unsupported_honestly() {
    use crate::commands::tuning::{get_tweaks_for, set_performance_tuning_impl};
    use crate::engine::tuning::{
        CachedProcessCap, PerformanceTuningAction, TuningToggleState, WakeupBackend,
    };

    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.props.insert("ro.build.version.sdk".into(), "28".into());
    }
    let serial = "192.0.2.1:5555";
    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert!(!t.performance.device_config_supported);
    assert_eq!(t.performance.alarm_backend, WakeupBackend::GlobalConstants);
    assert_eq!(
        t.performance.jobscheduler_backend,
        WakeupBackend::Unsupported
    );
    assert_eq!(t.performance.jobscheduler_wakeups, None);

    let cap_res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::BackgroundProcessCap {
            preset: CachedProcessCap::Moderate,
        },
        None,
    )
    .await
    .unwrap();
    assert!(!cap_res.ok);
    assert!(cap_res.unsupported);

    let wakeup_res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::FewerWakeups { enabled: true },
        None,
    )
    .await
    .unwrap();
    assert!(wakeup_res.ok);
    assert!(wakeup_res.unsupported);

    let t = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(t.performance.alarm_wakeups, Some(TuningToggleState::On));
    assert_eq!(t.performance.fewer_wakeups, TuningToggleState::On);
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn android_12_and_14_devices_use_device_config_for_wakeups_and_verify_dumpsys() {
    use crate::commands::tuning::{get_tweaks_for, set_performance_tuning_impl};
    use crate::engine::tuning::{PerformanceTuningAction, TuningToggleState, WakeupBackend};

    let serial = "192.0.2.1:5555";

    // SDK 31 (Android 12)
    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.props.insert("ro.build.version.sdk".into(), "31".into());
    }
    let before = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(
        before.performance.alarm_backend,
        WakeupBackend::DeviceConfig
    );
    assert_eq!(
        before.performance.jobscheduler_backend,
        WakeupBackend::DeviceConfig
    );

    let on_res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::FewerWakeups { enabled: true },
        None,
    )
    .await
    .unwrap();
    assert!(on_res.ok && !on_res.unsupported, "{}", on_res.message);

    let after = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(after.performance.fewer_wakeups, TuningToggleState::On);
    assert_eq!(after.performance.alarm_wakeups, Some(TuningToggleState::On));
    assert_eq!(
        after.performance.jobscheduler_wakeups,
        Some(TuningToggleState::On)
    );
    {
        let w = sim.world();
        let d = w.devices.get(SHIELD_SERIAL).unwrap();
        assert_eq!(
            d.device_config
                .get("alarm_manager")
                .and_then(|m| m.get("min_interval"))
                .map(String::as_str),
            Some("900000")
        );
        let js = d.device_config.get("jobscheduler").unwrap();
        assert_eq!(
            js.get("concurrency_max_bg_screen_on_normal")
                .map(String::as_str),
            Some("2")
        );
        assert_eq!(
            js.get("concurrency_max_bg_screen_off_normal")
                .map(String::as_str),
            Some("2")
        );
        assert_eq!(
            js.get("min_ready_non_active_jobs_count")
                .map(String::as_str),
            Some("10")
        );
        let global = d.settings.get("global").unwrap();
        assert_eq!(
            global
                .get("alarm_manager_constants")
                .map(String::as_str)
                .unwrap_or(""),
            ""
        );
        assert_eq!(
            global
                .get("job_scheduler_constants")
                .map(String::as_str)
                .unwrap_or(""),
            ""
        );
    }

    let off_res = set_performance_tuning_impl(
        &sim,
        serial,
        PerformanceTuningAction::FewerWakeups { enabled: false },
        None,
    )
    .await
    .unwrap();
    assert!(off_res.ok, "{}", off_res.message);
    let reset = get_tweaks_for(&sim, serial).await.unwrap();
    assert_eq!(reset.performance.fewer_wakeups, TuningToggleState::Off);
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);

    // SDK 34 (Android 14+)
    let sim34 = shield_world();
    {
        let mut w = sim34.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.props.insert("ro.build.version.sdk".into(), "34".into());
    }
    let res34 = set_performance_tuning_impl(
        &sim34,
        serial,
        PerformanceTuningAction::FewerWakeups { enabled: true },
        None,
    )
    .await
    .unwrap();
    assert!(res34.ok && !res34.unsupported, "{}", res34.message);
    let after34 = get_tweaks_for(&sim34, serial).await.unwrap();
    assert_eq!(after34.performance.fewer_wakeups, TuningToggleState::On);
    assert_eq!(
        after34.performance.jobscheduler_wakeups,
        Some(TuningToggleState::On)
    );
    assert!(sim34.world().gaps.is_empty(), "{:?}", sim34.world().gaps);
}

#[tokio::test]
async fn unknown_commands_are_named() {
    let sim = shield_world();
    let err = sim
        .shell("192.0.2.1:5555", "frobnicate --all")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("frobnicate --all"), "{err}");
    assert_eq!(sim.world().gaps, vec!["frobnicate --all".to_string()]);
}

#[tokio::test]
async fn a_replayed_screenshot_is_a_png() {
    let sim = shield_world();
    let session = r#"{"v":1,"kind":"adb","args":["-s","192.0.2.1:5555","exec-out","screencap","-p"],"exit_code":0,"stdout":"<2048 bytes>","stderr":"","stream":"bytes"}"#;
    sim.world().replay = Some(replay::Replay::new(&replay::parse_session(session)));
    let png = sim
        .raw_bytes(&["-s", "192.0.2.1:5555", "exec-out", "screencap", "-p"])
        .await
        .unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert!(sim.world().replay.as_ref().unwrap().report().is_empty());
}

#[tokio::test]
async fn a_screen_view_frame_is_a_base64_png_and_an_unauthorized_tv_is_an_error() {
    use crate::commands::screenshot::capture_frame;
    use base64::Engine as _;
    let sim = shield_world();
    let frame = capture_frame(&sim, "192.0.2.1:5555").await.unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(frame.base64)
        .unwrap();
    assert_eq!(&png[..4], b"\x89PNG");

    let d = profile("shield-tv-pro");
    let serial = d.serial.clone();
    sim.world()
        .attach("192.0.2.9:5555", &serial, TransportState::Unauthorized);
    let err = capture_frame(&sim, "192.0.2.9:5555").await.err().unwrap();
    assert!(err.contains("unauthorized"), "{err}");
}

/// #122: stock disabled, Setup Wraith still enabled with a higher
/// HOME filter priority, and Monet set as default. Monet holds the HOME role
/// and the Home key opens it, but `resolve-activity` still names Setup
/// Wraith. The current launcher is the role holder.
#[tokio::test]
async fn setup_wraith_outranking_the_role_holder_is_not_the_current_launcher() {
    const WRAITH: &str = "com.google.android.tungsten.setupwraith";
    const MONET: &str = "com.klevico.monet";
    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut("1324619053514").unwrap();
        d.props.insert("ro.build.version.sdk".into(), "31".into());
        d.home.policy = HomePolicy::PriorityResolver;
        d.add_home_app(WRAITH, &format!("{WRAITH}.ui.MainActivity"), 3);
        d.add_home_app(MONET, &format!("{MONET}.MainActivity"), 0);
        assert!(!d.package("com.google.android.tvlauncher").unwrap().enabled);
    }
    let st = state(&sim);
    let serial = "192.0.2.1:5555";

    let res =
        launcher::set_default_launcher_impl(&st, serial, MONET, false, &launcher::Progress::Silent)
            .await
            .unwrap();
    assert!(res.ok, "{:?} {:?}", res.last_error, res.diagnostics);

    let stock = super::stock_launchers();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut("1324619053514").unwrap();
        assert_eq!(d.home.role_holder.as_deref(), Some(MONET));
        // The resolver alone still names Setup Wraith.
        assert!(d.resolve_home(&stock).unwrap().starts_with(WRAITH));
    }

    let adb = st.adb_snapshot().await;
    let reading = launcher::read_current_home(&*adb, serial).await.unwrap();
    assert_eq!(reading.package.as_deref(), Some(MONET));
    assert!(reading.note.unwrap().contains(WRAITH));

    // With Projectivy gone, Monet is the last real launcher: Setup Wraith
    // doesn't count as a Home.
    sim.world()
        .setup_shell(
            "1324619053514",
            "pm disable-user --user 0 com.spocky.projengmenu",
        )
        .unwrap();
    let refused = crate::commands::apps::disable_package_impl(&st, serial, MONET)
        .await
        .unwrap();
    assert!(!refused.ok, "{}", refused.message);
    assert!(
        sim.world()
            .devices
            .get("1324619053514")
            .unwrap()
            .package(MONET)
            .unwrap()
            .enabled
    );

    // The setup helper is never accepted as the default.
    let wraith =
        launcher::set_default_launcher_impl(&st, serial, WRAITH, true, &launcher::Progress::Silent)
            .await
            .unwrap();
    assert!(!wraith.ok);
}

const WRAITH_PKG: &str = "com.google.android.tungsten.setupwraith";
const GTV_HOME: &str = "com.google.android.apps.tv.launcherx";
const PROJECTIVY_PKG: &str = "com.spocky.projengmenu";
const SHIELD_SERIAL: &str = "1324619053514";

/// The reporter's onn 4K Pro (#122): stock Google TV Home enabled, Setup
/// Wraith enabled with the highest HOME priority, and Projectivy installed.
fn google_tv_world(with_wraith: bool) -> SimulatedAdb {
    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.props.insert("ro.build.version.sdk".into(), "31".into());
        d.home.policy = HomePolicy::StockThenPriority;
        d.add_home_app(GTV_HOME, &format!("{GTV_HOME}.home.HomeActivity"), 0);
        if with_wraith {
            d.add_home_app(WRAITH_PKG, &format!("{WRAITH_PKG}.ui.MainActivity"), 3);
        }
        d.add_home_app(
            PROJECTIVY_PKG,
            &format!("{PROJECTIVY_PKG}.ui.home.MainActivity"),
            0,
        );
    }
    sim
}

async fn pick_projectivy_and_disable_stock(sim: &SimulatedAdb) -> launcher::SetLauncherResult {
    let st = state(sim);
    let serial = "192.0.2.1:5555";
    launcher::set_home_any_impl(&st, serial, PROJECTIVY_PKG, None)
        .await
        .unwrap();
    launcher::disable_stock_launcher_impl(&st, serial, PROJECTIVY_PKG, &launcher::Progress::Silent)
        .await
        .unwrap()
}

fn enabled(sim: &SimulatedAdb, pkg: &str) -> bool {
    sim.world()
        .devices
        .get(SHIELD_SERIAL)
        .unwrap()
        .package(pkg)
        .unwrap()
        .enabled
}

/// #122: with stock disabled, Setup Wraith takes the Home key back unless the
/// takeover turns it off too.
#[tokio::test]
async fn google_tv_takeover_disables_setup_wraith_with_stock() {
    let sim = google_tv_world(true);
    let res = pick_projectivy_and_disable_stock(&sim).await;
    assert!(res.ok, "{:?} {:?}", res.last_error, res.diagnostics);
    assert!(!enabled(&sim, GTV_HOME));
    assert!(!enabled(&sim, WRAITH_PKG));
    let stock = super::stock_launchers();
    let mut w = sim.world();
    let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
    assert!(d.resolve_home(&stock).unwrap().starts_with(PROJECTIVY_PKG));
}

#[tokio::test]
async fn google_tv_takeover_reselects_home_when_the_role_query_is_unsupported() {
    let sim = google_tv_world(true);
    {
        let mut world = sim.world();
        let device = world.devices.get_mut(SHIELD_SERIAL).unwrap();
        device.home.preferred = None;
        device.home.role_holder = None;
        device.home.components.retain(|component| {
            [GTV_HOME, WRAITH_PKG, PROJECTIVY_PKG].contains(&component.package.as_str())
        });
        world.faults.push(FaultRule {
            serial: None,
            scope: FaultScope::Shell,
            matches: "get-role-holders".to_string(),
            effect: FaultEffect::Fail {
                stdout: "Unknown command: get-role-holders\n".to_string(),
                stderr: String::new(),
                exit_code: 1,
            },
            times: None,
            after: 0,
            fired: 0,
        });
    }

    let result = launcher::disable_stock_launcher_impl(
        &state(&sim),
        "192.0.2.1:5555",
        PROJECTIVY_PKG,
        &launcher::Progress::Silent,
    )
    .await
    .unwrap();

    assert!(
        result.ok,
        "{:?} {:?}",
        result.last_error, result.diagnostics
    );
    assert!(!enabled(&sim, GTV_HOME));
    assert!(!enabled(&sim, WRAITH_PKG));
    let stock = super::stock_launchers();
    let mut world = sim.world();
    let device = world.devices.get_mut(SHIELD_SERIAL).unwrap();
    assert_eq!(device.home.role_holder.as_deref(), Some(PROJECTIVY_PKG));
    assert!(device
        .resolve_home(&stock)
        .unwrap()
        .starts_with(PROJECTIVY_PKG));
}

/// The simulator models the reporter's failure: without the paired disable,
/// Setup Wraith wins the resolver once stock is gone.
#[tokio::test]
async fn google_tv_without_the_paired_disable_wraith_takes_home_back() {
    let sim = google_tv_world(true);
    sim.world()
        .setup_shell(
            SHIELD_SERIAL,
            &format!("pm disable-user --user 0 {GTV_HOME}"),
        )
        .unwrap();
    let stock = super::stock_launchers();
    let mut w = sim.world();
    let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
    assert!(d.resolve_home(&stock).unwrap().starts_with(WRAITH_PKG));
}

/// A failure while turning Setup Wraith off re-enables stock and Setup Wraith.
#[tokio::test]
async fn google_tv_takeover_failure_re_enables_stock_and_wraith() {
    let sim = google_tv_world(true);
    sim.world().faults.push(FaultRule {
        serial: None,
        scope: FaultScope::Shell,
        matches: format!("pm disable-user --user 0 {WRAITH_PKG}"),
        effect: FaultEffect::Fail {
            stdout: String::new(),
            stderr: "java.lang.SecurityException: Permission denial\n".into(),
            exit_code: 255,
        },
        times: None,
        after: 0,
        fired: 0,
    });
    let res = pick_projectivy_and_disable_stock(&sim).await;
    assert!(!res.ok);
    assert!(enabled(&sim, GTV_HOME), "stock re-enabled");
    assert!(enabled(&sim, WRAITH_PKG), "Setup Wraith re-enabled");
}

/// A device without Setup Wraith: no command ever names the setup helper.
#[tokio::test]
async fn takeover_without_setup_wraith_never_touches_it() {
    let sim = google_tv_world(false);
    let res = pick_projectivy_and_disable_stock(&sim).await;
    assert!(res.ok, "{:?} {:?}", res.last_error, res.diagnostics);
    assert!(!format!("{:?}", sim.world().log).contains("setupwraith"));
    assert!(!res.diagnostics.iter().any(|l| l.contains("setupwraith")));
}

/// Shield path: stock is `com.google.android.tvlauncher`, which pairs with
/// nothing, so the takeover never names the setup helper.
#[tokio::test]
async fn shield_takeover_is_unchanged() {
    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.home.policy = HomePolicy::StockOverrides;
    }
    sim.world()
        .setup_shell(SHIELD_SERIAL, "pm enable com.google.android.tvlauncher")
        .unwrap();
    let res = pick_projectivy_and_disable_stock(&sim).await;
    assert!(res.ok, "{:?} {:?}", res.last_error, res.diagnostics);
    assert!(!format!("{:?}", sim.world().log).contains("setupwraith"));
}

/// The one-click fix: refuses when no real launcher is left, otherwise
/// disables Setup Wraith and keeps Home on a launcher.
#[tokio::test]
async fn disable_setup_helper_is_guarded_and_verified() {
    let sim = google_tv_world(true);
    let st = state(&sim);
    let serial = "192.0.2.1:5555";
    sim.world()
        .setup_shell(
            SHIELD_SERIAL,
            &format!("pm disable-user --user 0 {GTV_HOME}"),
        )
        .unwrap();
    sim.world()
        .setup_shell(
            SHIELD_SERIAL,
            &format!("pm disable-user --user 0 {PROJECTIVY_PKG}"),
        )
        .unwrap();
    let refused = launcher::disable_setup_helper_impl(&st, serial, WRAITH_PKG)
        .await
        .unwrap();
    assert!(!refused.ok, "{}", refused.message);
    assert!(enabled(&sim, WRAITH_PKG));

    sim.world()
        .setup_shell(SHIELD_SERIAL, &format!("pm enable {PROJECTIVY_PKG}"))
        .unwrap();
    let ok = launcher::disable_setup_helper_impl(&st, serial, WRAITH_PKG)
        .await
        .unwrap();
    assert!(ok.ok, "{}", ok.message);
    assert!(!enabled(&sim, WRAITH_PKG));

    let not_helper = launcher::disable_setup_helper_impl(&st, serial, PROJECTIVY_PKG)
        .await
        .unwrap();
    assert!(!not_helper.ok);
    assert!(enabled(&sim, PROJECTIVY_PKG));
}

#[tokio::test]
async fn a_simulated_tv_has_no_usb_drive() {
    use crate::commands::files::list_storage_volumes_with;
    let sim = shield_world();
    let volumes = list_storage_volumes_with(&sim, "192.0.2.1:5555")
        .await
        .unwrap();
    assert!(volumes.is_empty(), "{volumes:?}");
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn the_simulated_shield_reports_the_mac_of_its_lan_interface() {
    let sim = SimulatedAdb::empty();
    {
        let mut w = sim.world();
        let mut d = profile("shield-tv-pro");
        d.network = Some(Network {
            ip: "192.0.2.1".into(),
            legacy_port: Some(5555),
            wireless: None,
            advertise_legacy: false,
        });
        let serial = d.serial.clone();
        w.add_device(d);
        w.attach("192.0.2.1:5555", &serial, TransportState::Device);
    }
    let st = state(&sim);
    let read = crate::commands::mac_address::device_mac_address_impl(
        &st,
        "192.0.2.1:5555",
        Some("192.0.2.1"),
    )
    .await;
    assert_eq!(read.hardware_id.as_deref(), Some("1324619053514"));
    let mac = read.mac.expect("wlan0 carries the TV's address");
    assert!(mac.starts_with("00:1a:11:"), "{mac}");
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn diagnostics_and_maintenance_commands_run_cleanly_on_simulator() {
    use crate::commands::apps::{
        clear_app_data_impl, list_disabled_system_updates_impl,
        reclaim_disabled_system_updates_impl, trim_caches_impl, trim_memory_impl,
    };
    use crate::commands::health::{crash_digest_for, network_check_for};
    use crate::engine::net_check::NetworkCulprit;

    let sim = shield_world();
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.uptime_base = 16.0 * 86_400.0;
        d.packages.push((
            "com.example.userplayer".into(),
            Package {
                system: false,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        ));
        let (_, tegra) = d
            .packages
            .iter_mut()
            .find(|(name, _)| name == "com.nvidia.tegrazone3")
            .unwrap();
        assert!(tegra.system);
        tegra.enabled = false;
        tegra.updated_on_data = true;
        d.texts.insert(
            "dumpsys dropbox".into(),
            "2026-12-01 08:00:00 event_log (text, 100 bytes)\n".into(),
        );
        d.texts.insert(
            "dumpsys dropbox --print data_app_crash".into(),
            "2026-12-10 10:00:00 data_app_crash (text, 500 bytes)\nPackage: com.example.userplayer v10\n2026-12-11 09:00:00 data_app_crash (text, 500 bytes)\nProcess: com.example.userplayer:bg\n".into(),
        );
        d.texts.insert(
            "dumpsys dropbox --print system_app_anr".into(),
            "2026-12-11 11:00:00 system_app_anr (text, 500 bytes)\nPackage: com.android.systemui v30\n".into(),
        );
    }

    let st = state(&sim);
    let serial = "192.0.2.1:5555";

    let net = network_check_for(&st, serial).await.unwrap();
    assert_eq!(net.verdict.culprit, NetworkCulprit::Healthy);
    assert_eq!(net.gateway_ip.as_deref(), Some("192.0.2.254"));
    assert!(net.dns.resolved);

    let crashes = crash_digest_for(&st, serial).await.unwrap();
    assert!(crashes.uptime_long);
    assert_eq!(crashes.uptime_days, Some(16));
    assert_eq!(crashes.oldest_dropbox_date.as_deref(), Some("2026-12-01"));
    assert_eq!(crashes.total_crashes, 2);
    assert_eq!(crashes.total_anrs, 1);
    assert!(
        crashes
            .apps
            .iter()
            .find(|a| a.package == "com.example.userplayer")
            .unwrap()
            .can_clear_data
    );
    assert!(
        !crashes
            .apps
            .iter()
            .find(|a| a.package == "com.android.systemui")
            .unwrap()
            .can_clear_data
    );

    let cleared_user = clear_app_data_impl(&st, serial, "com.example.userplayer")
        .await
        .unwrap();
    assert!(cleared_user.ok, "{}", cleared_user.message);
    let cleared_sys = clear_app_data_impl(&st, serial, "com.android.systemui")
        .await
        .unwrap();
    assert!(!cleared_sys.ok);

    let trim_ram = trim_memory_impl(&st, serial).await.unwrap();
    assert!(trim_ram.ok, "{}", trim_ram.message);
    assert!(trim_ram.trimmed_count >= 1);
    assert!(trim_ram.delta_mb.unwrap_or(0.0) > 0.0);

    let trim_cache = trim_caches_impl(&st, serial).await.unwrap();
    assert!(trim_cache.ok, "{}", trim_cache.message);
    assert!(trim_cache.fstrim_ok);
    assert!(trim_cache.freed_mb.unwrap_or(0.0) > 0.0);

    let updates = list_disabled_system_updates_impl(&st, serial)
        .await
        .unwrap();
    assert!(updates
        .iter()
        .any(|u| u.package == "com.nvidia.tegrazone3" && u.apk_path.starts_with("/data/app/")));

    let reclaimed = reclaim_disabled_system_updates_impl(&st, serial, None)
        .await
        .unwrap();
    assert!(reclaimed.ok, "{}", reclaimed.message);
    assert_eq!(reclaimed.reclaimed_count, 1);
    assert!(reclaimed.reclaimed_mb.unwrap_or(0.0) > 0.0);
    assert!(reclaimed.packages[0].data_app_removed);
    assert!(reclaimed.packages[0].remained_disabled);
    assert!(!enabled(&sim, "com.nvidia.tegrazone3"));

    // Android 9 (SDK 28) refuses update reclaim cleanly without mutating apps.
    {
        let mut w = sim.world();
        let d = w.devices.get_mut(SHIELD_SERIAL).unwrap();
        d.props.insert("ro.build.version.sdk".into(), "28".into());
        let (_, tegra) = d
            .packages
            .iter_mut()
            .find(|(name, _)| name == "com.nvidia.tegrazone3")
            .unwrap();
        tegra.enabled = false;
        tegra.updated_on_data = true;
    }
    let pie_refused = reclaim_disabled_system_updates_impl(&st, serial, None)
        .await
        .unwrap();
    assert!(!pie_refused.ok, "{}", pie_refused.message);
    assert!(
        pie_refused.message.contains("API 28"),
        "{}",
        pie_refused.message
    );
    assert_eq!(pie_refused.reclaimed_count, 0);
    assert!(
        sim.world()
            .devices
            .get(SHIELD_SERIAL)
            .unwrap()
            .package("com.nvidia.tegrazone3")
            .unwrap()
            .updated_on_data
    );

    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn simulator_supports_boot_procstats_and_background_restriction() {
    use crate::commands::apps;
    use crate::engine::{BackgroundRestrictionLevel, BackgroundRestrictionMode};

    let sim = shield_world();
    let st = state(&sim);
    let serial = "192.0.2.1:5555";

    let boot = apps::boot_packages_impl(&st, serial).await.unwrap();
    assert!(
        boot.contains(&"com.plexapp.android".to_string()),
        "{boot:?}"
    );

    let recent = apps::recent_background_packages_impl(&st, serial)
        .await
        .unwrap();
    assert!(
        recent.iter().any(|r| r.package == "com.plexapp.android"),
        "{recent:?}"
    );
    assert!(
        !recent
            .iter()
            .any(|r| r.package == "com.google.android.youtube.tv"),
        "foreground-only Top + Cached must not be marked recent background"
    );

    let initial = apps::app_background_state_impl(&st, serial, "com.plexapp.android")
        .await
        .unwrap();
    assert!(initial.supported);
    assert_eq!(initial.level, BackgroundRestrictionLevel::Default);

    let asleep = apps::set_app_background_restriction_impl(
        &st,
        serial,
        "com.plexapp.android",
        BackgroundRestrictionMode::KeepAsleep,
    )
    .await
    .unwrap();
    assert!(asleep.ok, "{}", asleep.message);
    assert_eq!(
        asleep.state.unwrap().level,
        BackgroundRestrictionLevel::KeepAsleep
    );

    let strict = apps::set_app_background_restriction_impl(
        &st,
        serial,
        "com.plexapp.android",
        BackgroundRestrictionMode::Strict,
    )
    .await
    .unwrap();
    assert!(strict.ok, "{}", strict.message);
    assert_eq!(
        strict.state.unwrap().level,
        BackgroundRestrictionLevel::Strict
    );

    let reset = apps::set_app_background_restriction_impl(
        &st,
        serial,
        "com.plexapp.android",
        BackgroundRestrictionMode::Reset,
    )
    .await
    .unwrap();
    assert!(reset.ok, "{}", reset.message);
    assert_eq!(
        reset.state.unwrap().level,
        BackgroundRestrictionLevel::Default
    );
    assert!(sim.world().gaps.is_empty(), "{:?}", sim.world().gaps);
}

#[tokio::test]
async fn simulator_android_8_reports_unsupported_background_restriction() {
    use crate::commands::apps;
    use crate::engine::{BackgroundRestrictionLevel, BackgroundRestrictionMode};

    let sim = SimulatedAdb::empty();
    {
        let mut w = sim.world();
        let mut d = Device::new("OREOTV01");
        d.props.insert("ro.build.version.sdk".into(), "26".into());
        d.add_package(
            "com.example.app",
            Package {
                system: false,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        w.add_device(d);
        w.attach("192.0.2.9:5555", "OREOTV01", TransportState::Device);
    }
    let st = state(&sim);
    let read = apps::app_background_state_impl(&st, "192.0.2.9:5555", "com.example.app")
        .await
        .unwrap();
    assert!(!read.supported);
    assert_eq!(read.level, BackgroundRestrictionLevel::Unsupported);

    let res = apps::set_app_background_restriction_impl(
        &st,
        "192.0.2.9:5555",
        "com.example.app",
        BackgroundRestrictionMode::KeepAsleep,
    )
    .await
    .unwrap();
    assert!(!res.ok);
    assert!(res.message.contains("RUN_ANY_IN_BACKGROUND"));
}
