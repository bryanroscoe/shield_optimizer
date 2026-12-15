use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use atv_remote2::mock_tv::{ControlFault, MockOptions, MockTv};
use atv_remote2::{probe, probe_blocking, ClientIdentity, Error};

#[tokio::test]
async fn async_and_blocking_probes_verify_server_fingerprint() {
    let mock = MockTv::start(MockOptions {
        require_paired_client: false,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());

    let async_key = probe(
        "127.0.0.1",
        mock.control_port(),
        id.clone(),
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    assert_eq!(async_key.fingerprint, mock.fingerprint());

    let addr = mock.control_addr();
    let blocking_key = tokio::task::spawn_blocking(move || {
        let stream = TcpStream::connect(addr).unwrap();
        probe_blocking(stream, &id, Duration::from_secs(2))
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(blocking_key.fingerprint, mock.fingerprint());
    assert_eq!(mock.received_app_frames(), 0);

    mock.shutdown().await;
}

#[tokio::test]
async fn blocking_probe_rejects_forged_handshake_signature() {
    let mock = MockTv::start(MockOptions {
        require_paired_client: false,
        control_fault: ControlFault::ForgeSignature,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());

    let addr = mock.control_addr();
    let res = tokio::task::spawn_blocking(move || {
        let stream = TcpStream::connect(addr).unwrap();
        probe_blocking(stream, &id, Duration::from_secs(2))
    })
    .await
    .unwrap();

    assert!(
        matches!(res, Err(Error::Protocol(_))),
        "forged blocking probe must fail signature check: {res:?}"
    );
    mock.shutdown().await;
}
