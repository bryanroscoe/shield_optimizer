use std::sync::Arc;
use std::time::{Duration, Instant};

use atv_remote2::machine::{ControlMachine, FEATURES};
use atv_remote2::mock_tv::{MockOptions, MockTv, ServerPush};
use atv_remote2::proto::remote::{
    RemoteAppInfo, RemoteConfigure, RemoteError, RemoteImeKeyInject, RemoteImeShowRequest,
    RemoteMessage, RemotePingRequest, RemoteSetActive, RemoteSetVolumeLevel, RemoteStart,
    RemoteTextFieldStatus,
};
use atv_remote2::{
    CloseReason, DeviceInfo, Error, KeyDirection, Power, RemoteSession, Timeouts, Volume,
};

#[test]
fn pure_control_machine_handles_lifecycle_ping_ime_and_idle() {
    let t0 = Instant::now();
    let mut m = ControlMachine::new(t0, DeviceInfo::default());
    assert!(!m.state().ready);
    assert_eq!(m.build_key(23, KeyDirection::Short), Err(Error::NotReady));

    let cfg = m.on_message(
        RemoteMessage {
            remote_configure: Some(RemoteConfigure::default()),
            ..RemoteMessage::default()
        },
        t0,
    );
    assert_eq!(
        cfg.outgoing[0]
            .remote_configure
            .as_ref()
            .and_then(|c| c.code1),
        Some(FEATURES)
    );
    assert!(!m.state().ready);

    let act = m.on_message(
        RemoteMessage {
            remote_set_active: Some(RemoteSetActive { active: Some(615) }),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(10),
    );
    assert_eq!(
        act.outgoing[0]
            .remote_set_active
            .as_ref()
            .and_then(|a| a.active),
        Some(FEATURES)
    );
    assert!(m.state().ready);

    let ping = m.on_message(
        RemoteMessage {
            remote_ping_request: Some(RemotePingRequest {
                val1: Some(42),
                val2: Some(0),
            }),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(20),
    );
    assert_eq!(
        ping.outgoing[0]
            .remote_ping_response
            .as_ref()
            .and_then(|p| p.val1),
        Some(42)
    );

    assert_eq!(m.build_text("hi"), Err(Error::NoTextField));
    m.on_message(
        RemoteMessage {
            remote_ime_show_request: Some(RemoteImeShowRequest {
                remote_text_field_status: Some(RemoteTextFieldStatus {
                    counter_field: Some(3),
                    label: Some("Search".to_string()),
                    ..RemoteTextFieldStatus::default()
                }),
            }),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(30),
    );
    assert!(m.build_text("hello world").is_ok());

    m.on_message(
        RemoteMessage {
            remote_ime_show_request: Some(RemoteImeShowRequest {
                remote_text_field_status: None,
            }),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(40),
    );
    assert_eq!(m.build_text("still here"), Err(Error::NoTextField));

    m.on_message(
        RemoteMessage {
            remote_start: Some(RemoteStart {
                started: Some(true),
            }),
            remote_set_volume_level: Some(RemoteSetVolumeLevel {
                volume_level: Some(15),
                volume_max: Some(100),
                volume_muted: Some(true),
                ..RemoteSetVolumeLevel::default()
            }),
            remote_ime_key_inject: Some(RemoteImeKeyInject {
                app_info: Some(RemoteAppInfo {
                    app_package: Some("com.netflix.ninja".to_string()),
                }),
                text_field_status: None,
            }),
            remote_error: Some(Box::new(RemoteError {
                value: Some(true),
                message: None,
            })),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(50),
    );
    assert_eq!(m.state().power, Power::On);
    assert_eq!(
        m.state().volume,
        Some(Volume {
            level: 15,
            max: 100,
            muted: true
        })
    );
    assert_eq!(m.state().current_app.as_deref(), Some("com.netflix.ninja"));
    assert_eq!(m.state().closed, None);

    assert_eq!(
        m.check_idle(t0 + Duration::from_secs(14), Duration::from_secs(15)),
        None
    );
    assert_eq!(
        m.check_idle(t0 + Duration::from_secs(16), Duration::from_secs(15)),
        Some(CloseReason::PingTimeout)
    );
}

#[tokio::test]
async fn drives_long_press_text_app_link_and_server_events() {
    let mock = MockTv::start(MockOptions::default()).await;
    let id = Arc::new(atv_remote2::ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let session = RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        id,
        mock.fingerprint(),
        DeviceInfo::default(),
        Timeouts::default(),
    )
    .await
    .unwrap();

    let mut rx = session.state();
    rx.wait_for(|s| s.ready && s.text_field.is_some() && s.volume.is_some())
        .await
        .unwrap();

    session.key(19, KeyDirection::Down).await.unwrap();
    session.key(19, KeyDirection::Up).await.unwrap();
    session.text("matrix").await.unwrap();
    session
        .app_link("market://launch?id=com.netflix.ninja")
        .await
        .unwrap();

    mock.push(ServerPush::CurrentApp("com.netflix.ninja".to_string()));
    mock.push(ServerPush::Start(false));
    mock.push(ServerPush::ImeBlur);
    rx.wait_for(|s| {
        s.current_app.as_deref() == Some("com.netflix.ninja")
            && s.power == Power::Standby
            && s.text_field.is_none()
    })
    .await
    .unwrap();

    assert_eq!(session.text("late").await, Err(Error::NoTextField));

    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(
        mock.received_keys(),
        vec![(19, KeyDirection::Down), (19, KeyDirection::Up)]
    );
    assert_eq!(mock.received_texts(), vec!["matrix".to_string()]);
    assert_eq!(
        mock.received_links(),
        vec!["market://launch?id=com.netflix.ninja".to_string()]
    );

    session.close().await;
    mock.shutdown().await;
}

#[tokio::test]
async fn idle_timeout_closes_session_when_tv_stalls_pings() {
    let mock = MockTv::start(MockOptions {
        ping_interval: None,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(atv_remote2::ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let timeouts = Timeouts {
        idle: Duration::from_millis(120),
        ..Timeouts::default()
    };
    let session = RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        id,
        mock.fingerprint(),
        DeviceInfo::default(),
        timeouts,
    )
    .await
    .unwrap();

    let mut rx = session.state();
    rx.wait_for(|s| s.closed == Some(CloseReason::PingTimeout))
        .await
        .unwrap();
    session.close().await;
    mock.shutdown().await;
}

#[tokio::test]
async fn loopback_reconnect_p95_under_500ms() {
    let mock = MockTv::start(MockOptions::default()).await;
    let id = Arc::new(atv_remote2::ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let mut timings = Vec::with_capacity(20);
    for _ in 0..20 {
        let start = Instant::now();
        let s = RemoteSession::connect(
            "127.0.0.1",
            mock.control_port(),
            id.clone(),
            mock.fingerprint(),
            DeviceInfo::default(),
            Timeouts::default(),
        )
        .await
        .unwrap();
        timings.push(start.elapsed());
        s.close().await;
    }
    timings.sort();
    let p95 = timings[18];
    assert!(
        p95 < Duration::from_millis(500),
        "loopback reconnect p95 was {:?} (limit 500ms)",
        p95
    );
    mock.shutdown().await;
}

#[test]
fn capability_negotiation_intersects_tv_features() {
    let t0 = Instant::now();
    let mut m = ControlMachine::new(t0, DeviceInfo::default());
    // Older TV without APP_LINK (512) and with VOICE (8): 1 | 2 | 4 | 8 | 32 | 64 = 111.
    let cfg = m.on_message(
        RemoteMessage {
            remote_configure: Some(RemoteConfigure {
                code1: Some(1 | 2 | 4 | 8 | 32 | 64),
                device_info: None,
            }),
            ..RemoteMessage::default()
        },
        t0,
    );
    let expected = 1 | 2 | 4 | 32 | 64;
    assert_eq!(m.negotiated_features(), expected);
    assert_eq!(
        cfg.outgoing[0]
            .remote_configure
            .as_ref()
            .and_then(|c| c.code1),
        Some(expected)
    );
    let act = m.on_message(
        RemoteMessage {
            remote_set_active: Some(RemoteSetActive { active: Some(0) }),
            ..RemoteMessage::default()
        },
        t0 + Duration::from_millis(5),
    );
    assert_eq!(
        act.outgoing[0]
            .remote_set_active
            .as_ref()
            .and_then(|a| a.active),
        Some(expected)
    );
}

#[tokio::test]
async fn steady_pings_near_idle_boundary_keep_session_alive() {
    let mock = MockTv::start(MockOptions {
        ping_interval: Some(Duration::from_millis(40)),
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(atv_remote2::ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let timeouts = Timeouts {
        idle: Duration::from_millis(90),
        ..Timeouts::default()
    };
    let session = RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        id,
        mock.fingerprint(),
        DeviceInfo::default(),
        timeouts,
    )
    .await
    .unwrap();

    tokio::time::sleep(Duration::from_millis(320)).await;
    assert_eq!(session.state().borrow().closed, None);
    session.key(24, KeyDirection::Short).await.unwrap();
    session.close().await;
    mock.shutdown().await;
}
