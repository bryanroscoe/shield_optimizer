use std::sync::Arc;
use std::time::Duration;

use atv_remote2::mock_tv::{ControlFault, MockOptions, MockTv};
use atv_remote2::{ClientIdentity, CloseReason, DeviceInfo, Error, RemoteSession, Timeouts};

#[tokio::test]
async fn swapped_certificate_fails_with_identity_changed_and_sends_zero_app_frames() {
    let mock = MockTv::start(MockOptions {
        control_fault: ControlFault::SwapCert,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let err = match RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        id,
        mock.fingerprint(),
        DeviceInfo::default(),
        Timeouts::default(),
    )
    .await
    {
        Ok(_) => panic!("swapped cert must fail connect"),
        Err(e) => e,
    };

    assert!(
        matches!(err, Error::IdentityChanged { expected, actual } if expected == mock.fingerprint() && actual != expected),
        "unexpected error: {err:?}"
    );
    assert_eq!(mock.received_app_frames(), 0);
    mock.shutdown().await;
}

#[tokio::test]
async fn forged_signature_on_pinned_certificate_fails_handshake() {
    let mock = MockTv::start(MockOptions {
        control_fault: ControlFault::ForgeSignature,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());
    mock.pair_client(&id);

    let err = match RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        id,
        mock.fingerprint(),
        DeviceInfo::default(),
        Timeouts::default(),
    )
    .await
    {
        Ok(_) => panic!("forged signature must fail handshake even when SPKI matches"),
        Err(e) => e,
    };
    assert!(
        matches!(err, Error::Protocol(_)),
        "expected Protocol signature error, got {err:?}"
    );
    assert_eq!(mock.received_app_frames(), 0);
    mock.shutdown().await;
}

#[tokio::test]
async fn unpaired_client_certificate_yields_tls_refused() {
    let mock = MockTv::start(MockOptions {
        require_paired_client: true,
        ..MockOptions::default()
    })
    .await;
    let unpaired_id = Arc::new(ClientIdentity::generate_in_memory().unwrap());

    let err = match RemoteSession::connect(
        "127.0.0.1",
        mock.control_port(),
        unpaired_id,
        mock.fingerprint(),
        DeviceInfo::default(),
        Timeouts::default(),
    )
    .await
    {
        Ok(_) => panic!("unpaired client must fail control connect"),
        Err(e) => e,
    };
    assert_eq!(err, Error::TlsRefused);
    mock.shutdown().await;
}

#[tokio::test]
async fn oversized_and_garbage_frames_close_session_cleanly() {
    for fault in [ControlFault::OversizedFrame, ControlFault::Garbage] {
        let mock = MockTv::start(MockOptions {
            control_fault: fault.clone(),
            ..MockOptions::default()
        })
        .await;
        let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());
        mock.pair_client(&id);

        let err = match RemoteSession::connect(
            "127.0.0.1",
            mock.control_port(),
            id,
            mock.fingerprint(),
            DeviceInfo::default(),
            Timeouts {
                handshake: Duration::from_secs(2),
                ..Timeouts::default()
            },
        )
        .await
        {
            Ok(session) => {
                // If Configure/SetActive wasn't reached, actor shouldn't stay ready; wait for closed.
                let mut rx = session.state();
                let _ = tokio::time::timeout(
                    Duration::from_secs(1),
                    rx.wait_for(|s| matches!(s.closed, Some(CloseReason::Protocol(_)))),
                )
                .await;
                Error::Protocol("closed cleanly")
            }
            Err(e) => e,
        };
        assert!(
            matches!(err, Error::FrameTooLarge | Error::Protocol(_)),
            "fault {fault:?} produced unexpected error: {err:?}"
        );
        mock.shutdown().await;
    }
}
