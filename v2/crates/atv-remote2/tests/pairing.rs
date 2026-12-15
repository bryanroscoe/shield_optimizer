use std::sync::Arc;

use atv_remote2::mock_tv::{MockOptions, MockTv, PairingFault};
use atv_remote2::proto::pairing::OuterMessage;
use atv_remote2::proto::remote::RemoteMessage;
use atv_remote2::proto::{decode_msg, encode_msg};
use atv_remote2::{ClientIdentity, Error, PairingCode, PairingSession, Timeouts};

fn hex_bytes(raw: &str) -> Vec<u8> {
    hex::decode(raw.trim()).expect("valid fixture hex")
}

#[test]
fn golden_protobuf_fixtures_round_trip_and_skip_unknown_fields() {
    let pairing_fixtures = [
        include_str!("fixtures/pairing_request.hex"),
        include_str!("fixtures/pairing_options.hex"),
        include_str!("fixtures/pairing_config.hex"),
        include_str!("fixtures/pairing_secret.hex"),
    ];
    for raw in pairing_fixtures {
        let bytes = hex_bytes(raw);
        let msg: OuterMessage = decode_msg(&bytes).expect("decode OuterMessage");
        let reencoded = encode_msg(&msg).expect("encode OuterMessage");
        assert_eq!(reencoded, bytes);

        // Append an unknown length-delimited field #99: ((99 << 3) | 2) = 794 = 0x9a 0x06, len 3, "xyz".
        let mut with_unknown = bytes.clone();
        with_unknown.extend_from_slice(&[0x9a, 0x06, 0x03, b'x', b'y', b'z']);
        let decoded_unknown: OuterMessage = decode_msg(&with_unknown).expect("skip unknown");
        assert_eq!(decoded_unknown, msg);
    }

    let remote_fixtures = [
        include_str!("fixtures/remote_configure.hex"),
        include_str!("fixtures/remote_set_active.hex"),
        include_str!("fixtures/remote_ping_request.hex"),
        include_str!("fixtures/remote_ping_response.hex"),
        include_str!("fixtures/remote_key_inject.hex"),
        include_str!("fixtures/remote_ime_key_inject.hex"),
        include_str!("fixtures/remote_ime_batch_edit.hex"),
        include_str!("fixtures/remote_ime_show_request.hex"),
        include_str!("fixtures/remote_start.hex"),
        include_str!("fixtures/remote_set_volume_level.hex"),
        include_str!("fixtures/remote_app_link_launch_request.hex"),
        include_str!("fixtures/remote_error.hex"),
    ];
    for raw in remote_fixtures {
        let bytes = hex_bytes(raw);
        let msg: RemoteMessage = decode_msg(&bytes).expect("decode RemoteMessage");
        let reencoded = encode_msg(&msg).expect("encode RemoteMessage");
        assert_eq!(reencoded, bytes);

        let mut with_unknown = bytes.clone();
        with_unknown.extend_from_slice(&[0x9a, 0x06, 0x02, 0x01, 0x02]);
        let decoded_unknown: RemoteMessage = decode_msg(&with_unknown).expect("skip unknown");
        assert_eq!(decoded_unknown, msg);
    }
}

#[tokio::test]
async fn pairs_and_retries_typo_without_closing_session() {
    let mock = MockTv::start(MockOptions::default()).await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());
    let mut code_rx = mock.subscribe_code();

    let (mut session, server_key) = PairingSession::start(
        "127.0.0.1",
        mock.pairing_port(),
        id.clone(),
        "ATV Optimizer",
        Timeouts::default(),
    )
    .await
    .unwrap();
    assert_eq!(server_key.fingerprint, mock.fingerprint());

    let shown = code_rx.recv().await.unwrap();
    let real_code: PairingCode = shown.parse().unwrap();

    // Typo changes check byte -> local rejection before writing, session stays valid!
    let typo = PairingCode {
        check: real_code.check.wrapping_add(1),
        nonce: real_code.nonce,
    };
    assert_eq!(session.finish_ref(&typo).await, Err(Error::BadCode));

    let paired_key = session.finish(&real_code).await.unwrap();
    assert_eq!(paired_key.fingerprint, mock.fingerprint());
    mock.shutdown().await;
}

#[tokio::test]
async fn maps_bad_secret_status_to_code_rejected() {
    let mock = MockTv::start(MockOptions {
        pairing_fault: PairingFault::RejectSecret,
        ..MockOptions::default()
    })
    .await;
    let id = Arc::new(ClientIdentity::generate_in_memory().unwrap());
    let mut code_rx = mock.subscribe_code();

    let (session, _) = PairingSession::start(
        "127.0.0.1",
        mock.pairing_port(),
        id,
        "ATV Optimizer",
        Timeouts::default(),
    )
    .await
    .unwrap();
    let shown = code_rx.recv().await.unwrap();
    let code: PairingCode = shown.parse().unwrap();
    assert_eq!(session.finish(&code).await, Err(Error::CodeRejected));
    mock.shutdown().await;
}
