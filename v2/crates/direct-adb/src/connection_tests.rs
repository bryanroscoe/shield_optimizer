use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

pub(crate) fn fixture_key() -> tempfile::NamedTempFile {
    // Reuse the vendor's public test key; never read a user's ADB identity.
    let source =
        include_str!("../../../vendor/adb_client/src/message_devices/models/adb_rsa_key.rs");
    let start = source.find("-----BEGIN PRIVATE KEY-----").unwrap();
    let end = start
        + source[start..].find("-----END PRIVATE KEY-----").unwrap()
        + "-----END PRIVATE KEY-----".len();
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&source.as_bytes()[start..end]).unwrap();
    file
}

fn receive(socket: &mut TcpStream) -> (Vec<u8>, u32, Vec<u8>) {
    let mut header = [0; 24];
    socket.read_exact(&mut header).unwrap();
    let size = u32::from_le_bytes(header[12..16].try_into().unwrap());
    assert!(size < 65536);
    let mut payload = vec![0; size as usize];
    socket.read_exact(&mut payload).unwrap();
    (
        header[..4].to_vec(),
        u32::from_le_bytes(header[4..8].try_into().unwrap()),
        payload,
    )
}

fn send(socket: &mut TcpStream, command: &[u8; 4], arg0: u32, arg1: u32, payload: &[u8]) {
    let command = u32::from_le_bytes(*command);
    for field in [
        command,
        arg0,
        arg1,
        payload.len() as u32,
        payload.iter().map(|b| u32::from(*b)).sum(),
        command ^ u32::MAX,
    ] {
        socket.write_all(&field.to_le_bytes()).unwrap();
    }
    socket.write_all(payload).unwrap();
}

/// A device banner that negotiates shell v2, as every TV since Android 7 does.
const SHELL_V2_DEVICE: &[u8] = b"device::features=shell_v2\0";

/// Serve one shell v2 command: each `(channel, payload)` is one shell packet
/// in its own WRTE, then the device closes the stream.
fn serve_shell(socket: &mut TcpStream, command: &str, packets: &[(u8, &[u8])]) {
    let (kind, local, payload) = receive(socket);
    assert_eq!(kind, b"OPEN");
    assert_eq!(payload, format!("shell,v2,raw:{command}\0").as_bytes());
    send(socket, b"OKAY", 1, local, &[]);
    for (channel, payload) in packets {
        let mut frame = vec![*channel];
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(payload);
        send(socket, b"WRTE", 1, local, &frame);
        assert_eq!(receive(socket).0, b"OKAY");
    }
    send(socket, b"CLSE", 1, local, &[]);
}

struct Connected {
    driver: WirelessAdb,
    serial: String,
    peer: std::thread::JoinHandle<()>,
    _key: tempfile::NamedTempFile,
}

/// A driver connected to a fresh loopback peer that runs `serve` after CNXN.
async fn connected_driver<F>(serve: F) -> Connected
where
    F: FnOnce(TcpStream, TcpListener) + Send + 'static,
{
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve(socket, listener);
    });
    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port, 1).await.unwrap();
    Connected {
        driver,
        serial: format!("127.0.0.1:{port}"),
        peer,
        _key: key,
    }
}

fn accept(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => panic!("fixture accept deadline: {error}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket.set_nodelay(true).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    socket
}

fn start_tls(socket: &mut TcpStream) {
    send(socket, b"STLS", 0x01000000, 0, &[]);
    assert_eq!(receive(socket).0, b"STLS");
    let mut header = [0; 5];
    socket.read_exact(&mut header).unwrap();
    assert_eq!(header[0], 22); // TLS Handshake record, containing ClientHello.
    let size = u16::from_be_bytes([header[3], header[4]]) as usize;
    socket.read_exact(&mut vec![0; size]).unwrap();
}

fn assert_closed(socket: &mut TcpStream) {
    match socket.read(&mut [0]) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::BrokenPipe
            ) => {}
        result => panic!("canceled handshake still owns its socket: {result:?}"),
    }
}

#[tokio::test]
async fn a_saved_tv_identity_is_checked_before_replacing_the_published_socket() {
    let old = connected_driver(|mut original, listener| {
        for reported in [b"replacement\n".as_slice(), b"unknown\n"] {
            let mut candidate = accept(&listener);
            assert_eq!(receive(&mut candidate).0, b"CNXN");
            send(
                &mut candidate,
                b"CNXN",
                0x01000000,
                1048576,
                SHELL_V2_DEVICE,
            );
            serve_shell(
                &mut candidate,
                "getprop ro.serialno",
                &[(1, reported), (3, &[0])],
            );
            assert_closed(&mut candidate);
            serve_shell(
                &mut original,
                "echo original",
                &[(1, b"original\n"), (3, &[0])],
            );
        }
        let mut candidate = accept(&listener);
        assert_eq!(receive(&mut candidate).0, b"CNXN");
        send(
            &mut candidate,
            b"CNXN",
            0x01000000,
            1048576,
            SHELL_V2_DEVICE,
        );
        serve_shell(
            &mut candidate,
            "getprop ro.serialno",
            &[(1, b"expected\n"), (3, &[0])],
        );
        serve_shell(
            &mut candidate,
            "echo accepted",
            &[(1, b"accepted\n"), (3, &[0])],
        );
    })
    .await;
    let port = old.serial.rsplit_once(':').unwrap().1.parse().unwrap();
    for (request_id, changed) in [(2, true), (3, false)] {
        old.driver.begin_request(request_id).unwrap();
        assert_eq!(
            old.driver
                .connect_saved("127.0.0.1", port, request_id, Some("expected"))
                .await,
            Err(ConnectFailure::IdentityMismatch { changed })
        );
        assert_eq!(
            old.driver
                .shell(&old.serial, "echo original")
                .await
                .unwrap()
                .stdout
                .trim(),
            "original"
        );
    }
    old.driver.begin_request(4).unwrap();
    old.driver
        .connect_saved("127.0.0.1", port, 4, Some("expected"))
        .await
        .unwrap();
    assert_eq!(
        old.driver
            .shell(&old.serial, "echo accepted")
            .await
            .unwrap()
            .stdout
            .trim(),
        "accepted"
    );
    old.peer.join().unwrap();
}

#[tokio::test]
async fn canceling_handshake_closes_socket_before_auth_timeout_and_releases_lease() {
    for stage in [0, 1, 2] {
        let key = fixture_key();
        let operations = Leases::new();
        let driver = Arc::new(WirelessAdb::with_existing_key(
            key.path().into(),
            operations.clone(),
        ));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (waiting, ready) = tokio::sync::oneshot::channel();
        let peer = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            assert_eq!(receive(&mut socket).0, b"CNXN");
            if stage == 1 {
                send(&mut socket, b"AUTH", 1, 0, &[42; 20]);
                let signature = receive(&mut socket);
                assert_eq!(
                    (signature.0.as_slice(), signature.1),
                    (b"AUTH".as_slice(), 2)
                );
                send(&mut socket, b"AUTH", 1, 0, &[43; 20]);
                let public_key = receive(&mut socket);
                assert_eq!(
                    (public_key.0.as_slice(), public_key.1),
                    (b"AUTH".as_slice(), 3)
                );
            }
            if stage == 2 {
                start_tls(&mut socket);
            }
            waiting.send(()).unwrap();
            assert_closed(&mut socket);
        });
        driver.begin_request(1).unwrap();
        let connecting = driver.clone();
        let task = tokio::spawn(async move { connecting.connect("127.0.0.1", port, 1).await });
        tokio::time::timeout(Duration::from_secs(2), ready)
            .await
            .unwrap()
            .unwrap();
        if stage == 1 {
            tokio::time::timeout(Duration::from_secs(2), async {
                while !driver.awaiting_authorization() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            // The mobile cancel/replacement path invalidates a still-running request.
            driver.begin_request(2).unwrap();
            assert!(tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .is_err());
            assert!(lock_recovering(&driver.requests).check(2).is_ok());
        } else {
            // Desktop Forget/timeout drops the asynchronous connection future.
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
        }
        assert!(
            operations
                .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
                .await
        );
        assert!(!driver.awaiting_authorization());
        assert!(driver.info().is_none());
        peer.join().unwrap();
    }
}

#[test]
fn total_handshake_deadline_closes_a_silent_peer() {
    let key = fixture_key();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        assert_closed(&mut socket);
    });
    let control = adb_client::tcp::BoundedShellControl::new(Duration::from_secs(1)).unwrap();
    let start = std::time::Instant::now();
    assert!(ADBTcpDevice::new_with_control_and_auth_observer(
        address,
        key.path(),
        true,
        control,
        &|| panic!("no AUTH challenge was received")
    )
    .is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    peer.join().unwrap();
}

#[tokio::test]
async fn completed_handshake_keeps_socket_for_liveness_after_attempt_guard_drops() {
    let key = fixture_key();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        Leases::new(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_shell(&mut socket, "echo ok", &[(1, b"ok\n"), (3, &[0])]);
    });
    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port, 1).await.unwrap();
    assert!(lock_recovering(&driver.requests).control.is_none());
    assert!(driver.status().await.connected);
    peer.join().unwrap();
}

#[tokio::test]
async fn cancel_after_authentication_closes_socket_while_publication_is_blocked() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        operations.clone(),
    ));
    let connection = driver.conn.clone();
    let (held, held_rx) = tokio::sync::oneshot::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        let _connection = lock_recovering(&connection);
        held.send(()).unwrap();
        // Dropping the sender also releases the lock if an assertion fails.
        let _ = release_rx.recv_timeout(Duration::from_secs(5));
    });
    held_rx.await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (approve, approved) = std::sync::mpsc::channel();
    let (closed, closed_rx) = tokio::sync::oneshot::channel();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"AUTH", 1, 0, &[42; 20]);
        assert_eq!(receive(&mut socket).1, 2);
        send(&mut socket, b"AUTH", 1, 0, &[43; 20]);
        assert_eq!(receive(&mut socket).1, 3);
        approved.recv_timeout(Duration::from_secs(2)).unwrap();
        send(&mut socket, b"CNXN", 0x01000000, 1048576, b"device::\0");
        assert_closed(&mut socket);
        closed.send(()).unwrap();
    });
    driver.begin_request(1).unwrap();
    let connecting = driver.clone();
    let task = tokio::spawn(async move { connecting.connect("127.0.0.1", port, 1).await });
    tokio::time::timeout(Duration::from_secs(2), async {
        while !driver.awaiting_authorization() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    approve.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while driver.awaiting_authorization() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!task.is_finished());
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    tokio::time::timeout(Duration::from_secs(2), closed_rx)
        .await
        .unwrap()
        .unwrap();
    assert!(driver.info().is_none());
    assert!(
        operations
            .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
            .await
    );
    // The canceled worker must drain even while the prior command keeps its lock.
    release.send(()).unwrap();
    assert!(driver.info().is_none());
    holder.join().unwrap();
    peer.join().unwrap();
}

#[tokio::test]
async fn tls_identity_rejection_explains_pairing_without_claiming_a_legacy_prompt() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = WirelessAdb::with_existing_key(key.path().into(), operations.clone());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        start_tls(&mut socket);
        // Fatal CertificateUnknown alert, as sent by an unpaired Android TLS peer.
        socket.write_all(&[21, 3, 3, 0, 2, 2, 46]).unwrap();
    });
    driver.begin_request(1).unwrap();
    let error = driver.connect("127.0.0.1", port, 1).await.unwrap_err();
    assert!(error.contains("hasn't paired"), "{error}");
    assert!(error.contains("Pair device with pairing code"));
    assert!(error.contains("pairing port"));
    assert!(error.contains("separate port"));
    assert!(!error.contains("Allow debugging"));
    assert!(!driver.awaiting_authorization());
    assert!(driver.info().is_none());
    assert_eq!(operations.active(), 0);
    peer.join().unwrap();
}

fn serve_download_identity(socket: &mut TcpStream) {
    let (command, local, payload) = receive(socket);
    assert_eq!(command, b"OPEN");
    assert_eq!(payload, b"shell,v2,raw:getprop ro.serialno\0");
    send(socket, b"OKAY", 1, local, &[]);
    assert_eq!(receive(socket).2, [4, 0, 0, 0, 0]);
    for (channel, payload) in [(1u8, b"fixture-tv\n".as_slice()), (3, &[0][..])] {
        let mut frame = vec![channel];
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(payload);
        send(socket, b"WRTE", 1, local, &frame);
        assert_eq!(receive(socket).0, b"OKAY");
    }
    send(socket, b"CLSE", 1, local, &[]);
}

/// A legacy sync service (no `stat_v2`/`sendrecv_v2` negotiated) serving
/// one three-byte file. Requests are parsed from the byte stream, so it does
/// not depend on how the client batches them into WRTEs.
fn serve_sync(socket: &mut TcpStream, rejected: bool) {
    let (command, local, payload) = receive(socket);
    assert_eq!(command, b"OPEN");
    assert_eq!(payload, b"sync:\0");
    send(socket, b"OKAY", 1, local, &[]);
    let mut pending = Vec::new();
    loop {
        let (command, _, payload) = receive(socket);
        match command.as_slice() {
            b"WRTE" => {
                send(socket, b"OKAY", 1, local, &[]);
                pending.extend_from_slice(&payload);
            }
            b"OKAY" => continue,
            b"CLSE" => return,
            other => panic!("unexpected {other:?} on the sync stream"),
        }
        while pending.len() >= 8 {
            let size = u32::from_le_bytes(pending[4..8].try_into().unwrap()) as usize;
            if pending.len() < 8 + size {
                break;
            }
            let request: Vec<u8> = pending.drain(..8 + size).collect();
            let mut reply = Vec::new();
            match &request[..4] {
                b"STAT" => {
                    assert_eq!(&request[8..], b"/fixture");
                    reply.extend_from_slice(b"STAT");
                    for value in [0o100_644_u32, 3, 0] {
                        reply.extend_from_slice(&value.to_le_bytes());
                    }
                }
                b"RECV" => {
                    assert_eq!(&request[8..], b"/fixture");
                    reply.extend_from_slice(b"DATA");
                    reply.extend_from_slice(&3u32.to_le_bytes());
                    reply.extend_from_slice(b"abc");
                    if rejected {
                        reply.extend_from_slice(b"FAIL");
                        reply.extend_from_slice(&17u32.to_le_bytes());
                        reply.extend_from_slice(b"Permission denied");
                    } else {
                        reply.extend_from_slice(b"DONE");
                        reply.extend_from_slice(&0u32.to_le_bytes());
                    }
                }
                b"QUIT" => {
                    send(socket, b"CLSE", 1, local, &[]);
                    return;
                }
                other => panic!("unexpected sync request {other:?}"),
            }
            for bytes in reply.chunks(5) {
                send(socket, b"WRTE", 1, local, bytes);
            }
        }
    }
}

#[tokio::test]
async fn native_download_publishes_only_success_and_keeps_selected_tv_connected() {
    for rejected in [false, true] {
        for existing in [false, true] {
            let key = fixture_key();
            let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let peer = std::thread::spawn(move || {
                let mut selected = accept(&listener);
                assert_eq!(receive(&mut selected).0, b"CNXN");
                send(&mut selected, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
                serve_download_identity(&mut selected);
                let mut transfer = accept(&listener);
                assert_eq!(receive(&mut transfer).0, b"CNXN");
                send(&mut transfer, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
                serve_download_identity(&mut transfer);
                serve_sync(&mut transfer, rejected);
                // The original session must still accept a fresh read after a
                // dedicated transfer fails, without reconnecting or replaying it.
                serve_download_identity(&mut selected);
            });
            driver.begin_request(1).unwrap();
            driver.connect("127.0.0.1", port, 1).await.unwrap();
            let serial = format!("127.0.0.1:{port}");
            let dir = tempfile::tempdir().unwrap();
            let local = dir.path().join("fixture");
            if existing {
                std::fs::write(&local, b"previous download").unwrap();
            }
            let result = driver
                .raw_transfer(&["-s", &serial, "pull", "/fixture", local.to_str().unwrap()])
                .await;
            if rejected {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("Permission denied"));
                if existing {
                    assert_eq!(std::fs::read(&local).unwrap(), b"previous download");
                } else {
                    assert!(!local.exists());
                }
            } else {
                result.unwrap();
                assert_eq!(std::fs::read(&local).unwrap(), b"abc");
            }
            assert_eq!(
                std::fs::read_dir(dir.path()).unwrap().count(),
                usize::from(!rejected || existing)
            );
            assert_eq!(
                driver
                    .verified_owned_hardware_id(&serial, Duration::from_secs(2))
                    .await
                    .unwrap(),
                "fixture-tv"
            );
            peer.join().unwrap();
        }
    }
}

/// A legacy sync service receiving one upload. `verdict` runs once the whole
/// file and its DONE have arrived, before the device answers. Returns the
/// SEND header (`path,mode`) and the file's bytes.
fn serve_push(socket: &mut TcpStream, rejected: bool, verdict: impl FnOnce()) -> (String, Vec<u8>) {
    let (command, local, payload) = receive(socket);
    assert_eq!(command, b"OPEN");
    assert_eq!(payload, b"sync:\0");
    send(socket, b"OKAY", 1, local, &[]);
    let mut pending = Vec::new();
    let mut header = String::new();
    let mut data = Vec::new();
    let mut verdict = Some(verdict);
    loop {
        let (command, _, payload) = receive(socket);
        match command.as_slice() {
            b"WRTE" => {
                send(socket, b"OKAY", 1, local, &[]);
                pending.extend_from_slice(&payload);
            }
            b"OKAY" => continue,
            b"CLSE" => return (header, data),
            other => panic!("unexpected {other:?} on the sync stream"),
        }
        while pending.len() >= 8 {
            let id: [u8; 4] = pending[..4].try_into().unwrap();
            let arg = u32::from_le_bytes(pending[4..8].try_into().unwrap()) as usize;
            let size = if &id == b"DONE" { 0 } else { arg };
            if pending.len() < 8 + size {
                break;
            }
            let request: Vec<u8> = pending.drain(..8 + size).collect();
            match &id {
                b"SEND" => header = String::from_utf8(request[8..].to_vec()).unwrap(),
                b"DATA" => data.extend_from_slice(&request[8..]),
                b"DONE" => {
                    (verdict.take().unwrap())();
                    let mut reply = Vec::new();
                    if rejected {
                        reply.extend_from_slice(b"FAIL");
                        reply.extend_from_slice(&21u32.to_le_bytes());
                        reply.extend_from_slice(b"Read-only file system");
                    } else {
                        reply.extend_from_slice(b"OKAY");
                        reply.extend_from_slice(&0u32.to_le_bytes());
                    }
                    send(socket, b"WRTE", 1, local, &reply);
                    if rejected {
                        // The client drops its dedicated connection on a
                        // refusal; nothing more arrives.
                        return (header, data);
                    }
                }
                b"QUIT" => {
                    send(socket, b"CLSE", 1, local, &[]);
                    return (header, data);
                }
                other => panic!("unexpected sync request {other:?}"),
            }
        }
    }
}

#[tokio::test]
async fn native_upload_uses_a_dedicated_connection_and_leaves_the_selected_tv_free() {
    for rejected in [false, true] {
        let key = fixture_key();
        let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (uploaded_tx, uploaded) = std::sync::mpsc::channel();
        let peer = std::thread::spawn(move || {
            let mut selected = accept(&listener);
            assert_eq!(receive(&mut selected).0, b"CNXN");
            send(&mut selected, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
            serve_download_identity(&mut selected);
            let mut transfer = accept(&listener);
            assert_eq!(receive(&mut transfer).0, b"CNXN");
            send(&mut transfer, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
            serve_download_identity(&mut transfer);
            let received = serve_push(&mut transfer, rejected, || {
                uploaded_tx.send(()).unwrap();
                // Mid-upload, the selected session still answers its
                // liveness probe instead of queueing behind the transfer.
                serve_shell(&mut selected, "echo ok", &[(1, b"ok\n"), (3, &[0])]);
            });
            // And it still serves requests after the upload, either way.
            serve_download_identity(&mut selected);
            received
        });
        driver.begin_request(1).unwrap();
        driver.connect("127.0.0.1", port, 1).await.unwrap();
        let serial = format!("127.0.0.1:{port}");
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("upload.bin");
        std::fs::write(&local, b"fixture upload").unwrap();
        let args = [
            "-s",
            &serial,
            "push",
            local.to_str().unwrap(),
            "/sdcard/fixture",
        ];
        let push = driver.raw_transfer(&args);
        let status = async {
            tokio::task::spawn_blocking(move || {
                uploaded.recv_timeout(Duration::from_secs(5)).unwrap();
            })
            .await
            .unwrap();
            driver.status().await
        };
        let (pushed, status) = tokio::join!(push, status);
        assert!(status.connected, "the probe ran on the selected session");
        assert_eq!(status.serial.as_deref(), Some(serial.as_str()));
        if rejected {
            let error = pushed.unwrap_err().to_string();
            assert!(error.contains("Read-only file system"), "{error}");
        } else {
            pushed.unwrap();
        }
        assert_eq!(
            driver
                .verified_owned_hardware_id(&serial, Duration::from_secs(2))
                .await
                .unwrap(),
            "fixture-tv"
        );
        let (header, data) = peer.join().unwrap();
        assert!(header.starts_with("/sdcard/fixture,"), "{header}");
        assert_eq!(data, b"fixture upload");
    }
}

#[tokio::test]
async fn status_reports_a_tv_busy_with_a_command_as_connected_without_waiting_for_it() {
    let (release_peer, peer_released) = std::sync::mpsc::channel::<()>();
    let connected = connected_driver(move |mut socket, _listener| {
        // Nothing may reach the TV while the command holds the connection.
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while peer_released.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty) {
            assert!(std::time::Instant::now() < deadline, "never released");
            match socket.read(&mut [0; 64]) {
                Ok(read) => panic!("status sent {read} bytes past a busy connection"),
                Err(error) => assert!(
                    matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ),
                    "{error}"
                ),
            }
        }
    })
    .await;
    let conn = connected.driver.conn.clone();
    let (held_tx, held) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let command = std::thread::spawn(move || {
        let _busy = lock_recovering(&conn);
        held_tx.send(()).unwrap();
        let _ = released.recv_timeout(Duration::from_secs(10));
    });
    held.recv_timeout(Duration::from_secs(5)).unwrap();
    let started = std::time::Instant::now();
    let status = connected.driver.status().await;
    assert!(status.connected);
    assert_eq!(status.serial.as_deref(), Some(connected.serial.as_str()));
    assert!(
        started.elapsed() < STATUS_BUSY_WAIT + Duration::from_secs(2),
        "status waited {:?} for the busy connection",
        started.elapsed()
    );
    assert!(
        connected.driver.info().is_some(),
        "a busy TV is not evicted"
    );
    release.send(()).unwrap();
    command.join().unwrap();
    release_peer.send(()).unwrap();
    connected.peer.join().unwrap();
}

#[tokio::test]
async fn a_peer_silent_before_auth_does_not_claim_the_user_missed_approval() {
    // This peer never sends AUTH, so no approval request is established.
    // It pins the vendored transport's handshake-timeout wording that
    // `is_handshake_timeout` relies on.
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        assert_closed(&mut socket);
    });
    driver.begin_request(1).unwrap();
    let error = driver
        .connect_within("127.0.0.1", port, 1, Duration::from_millis(300))
        .await
        .unwrap_err();
    assert!(
        error.contains("timed out") && !error.contains("didn't approve"),
        "{error}"
    );
    assert!(driver.info().is_none());
    peer.join().unwrap();
}

#[tokio::test]
async fn a_closed_port_is_a_refusal_not_an_approval_wait() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    driver.begin_request(1).unwrap();
    let error = driver.connect("127.0.0.1", port, 1).await.unwrap_err();
    assert!(error.starts_with("Connection refused"), "{error}");
    assert!(!error.contains("Allow"), "{error}");
}

#[tokio::test]
async fn a_shell_without_an_exit_status_is_unknown_and_keeps_the_tv_connected() {
    let Connected {
        driver,
        serial,
        peer,
        _key,
    } = connected_driver(|mut socket, _| {
        // Output, then the stream closes before the exit packet.
        serve_shell(
            &mut socket,
            "pm disable-user com.example",
            &[(1, b"partial")],
        );
        // The post-error liveness probe still succeeds.
        serve_shell(&mut socket, "echo ok", &[(1, b"ok\n"), (3, &[0])]);
    })
    .await;
    let error = driver
        .shell(&serial, "pm disable-user com.example")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown"), "{error}");
    assert!(!error.contains(CONNECTION_LOST_PREFIX), "{error}");
    assert_eq!(driver.info().unwrap().0, serial);
    peer.join().unwrap();
}

#[tokio::test]
async fn a_reported_exit_status_is_the_shell_result() {
    let Connected {
        driver,
        serial,
        peer,
        _key,
    } = connected_driver(|mut socket, _| {
        serve_shell(
            &mut socket,
            "pm path com.example",
            &[(1, b"out"), (2, b"err"), (3, &[7])],
        );
    })
    .await;
    let output = driver.shell(&serial, "pm path com.example").await.unwrap();
    assert_eq!(
        (
            output.stdout.as_str(),
            output.stderr.as_str(),
            output.exit_code
        ),
        ("out", "err", Some(7))
    );
    peer.join().unwrap();
}

#[tokio::test]
async fn lost_framing_drops_the_connection_and_the_next_connect_redials() {
    let Connected {
        driver,
        serial,
        peer,
        _key,
    } = connected_driver(|mut socket, listener| {
        let (kind, local, _) = receive(&mut socket);
        assert_eq!(kind, b"OPEN");
        send(&mut socket, b"OKAY", 1, local, &[]);
        // A WRTE header whose magic does not match its command: the client
        // can no longer trust where the next message starts.
        let command = u32::from_le_bytes(*b"WRTE");
        for field in [command, 1, local, 0, 0, command] {
            socket.write_all(&field.to_le_bytes()).unwrap();
        }
        assert_closed(&mut socket);
        let mut again = accept(&listener);
        assert_eq!(receive(&mut again).0, b"CNXN");
        send(&mut again, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
    })
    .await;
    let error = driver
        .shell(&serial, "echo hi")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains(CONNECTION_LOST_PREFIX), "{error}");
    assert!(driver.info().is_none());
    assert!(driver
        .shell(&serial, "echo hi")
        .await
        .unwrap_err()
        .to_string()
        .contains("Not connected"));
    let (host, port) = serial.rsplit_once(':').unwrap();
    driver.begin_request(2).unwrap();
    driver
        .connect(host, port.parse().unwrap(), 2)
        .await
        .unwrap();
    assert_eq!(driver.info().unwrap().0, serial);
    peer.join().unwrap();
}

/// A second RSA 2048 key for the preferred-key tests, PKCS#1 like an old
/// platform-tools `adbkey` could be, generated once per test binary.
fn preferred_pkcs1_pem() -> &'static str {
    static PEM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PEM.get_or_init(|| {
        use rsa::pkcs1::{EncodeRsaPrivateKey, LineEnding};
        rsa::RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048)
            .unwrap()
            .to_pkcs1_pem(LineEnding::LF)
            .unwrap()
            .to_string()
    })
}

/// The AUTH signature `key` makes over `token`. PKCS#1 v1.5 is
/// deterministic, so the device's view can be compared byte for byte.
fn auth_signature(key: &rsa::RsaPrivateKey, token: &[u8; 20]) -> Vec<u8> {
    const SHA1_DIGEST_INFO: [u8; 15] = [
        0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
    ];
    let mut digest_info = SHA1_DIGEST_INFO.to_vec();
    digest_info.extend_from_slice(token);
    key.sign(rsa::Pkcs1v15Sign::new_unprefixed(), &digest_info)
        .unwrap()
}

/// Serve AUTH: each `(token, expected)` is one token and the signature or
/// public key kind (2 or 3) and payload the host must answer with.
fn serve_auth(listener: TcpListener, rounds: Vec<([u8; 20], u32, Option<Vec<u8>>)>) {
    let mut socket = accept(&listener);
    assert_eq!(receive(&mut socket).0, b"CNXN");
    for (token, kind, expected) in rounds {
        send(&mut socket, b"AUTH", 1, 0, &token);
        let (command, arg0, payload) = receive(&mut socket);
        assert_eq!((command.as_slice(), arg0), (b"AUTH".as_slice(), kind));
        if let Some(expected) = expected {
            assert_eq!(payload, expected, "AUTH answered with the wrong key");
        }
    }
    send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let _ = std::io::copy(&mut socket, &mut std::io::sink());
}

#[tokio::test]
async fn preferred_keys_sign_before_the_own_key() {
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::DecodePrivateKey;
    let own = fixture_key();
    let own_before = std::fs::read(own.path()).unwrap();
    let own_private =
        rsa::RsaPrivateKey::from_pkcs8_pem(&std::fs::read_to_string(own.path()).unwrap()).unwrap();
    let preferred_private = rsa::RsaPrivateKey::from_pkcs1_pem(preferred_pkcs1_pem()).unwrap();
    let preferred = load_external_identity_pem(preferred_pkcs1_pem().as_bytes()).unwrap();
    let driver = WirelessAdb::with_existing_key(own.path().into(), Leases::new())
        .with_preferred_keys(preferred);
    assert_eq!(driver.preferred_key_count(), 1);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let rounds = vec![
        (
            [7; 20],
            2,
            Some(auth_signature(&preferred_private, &[7; 20])),
        ),
        ([8; 20], 2, Some(auth_signature(&own_private, &[8; 20]))),
    ];
    let peer = std::thread::spawn(move || serve_auth(listener, rounds));
    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port, 1).await.unwrap();
    assert!(!driver.awaiting_authorization());
    drop(driver);
    peer.join().unwrap();
    // The own key was only read.
    assert_eq!(std::fs::read(own.path()).unwrap(), own_before);
}

#[tokio::test]
async fn without_preferred_keys_the_own_key_signs_and_is_the_one_offered() {
    use rsa::pkcs8::DecodePrivateKey;
    let own = fixture_key();
    let own_private =
        rsa::RsaPrivateKey::from_pkcs8_pem(&std::fs::read_to_string(own.path()).unwrap()).unwrap();
    let driver = WirelessAdb::with_existing_key(own.path().into(), Leases::new());
    assert_eq!(driver.preferred_key_count(), 0);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let rounds = vec![
        ([7; 20], 2, Some(auth_signature(&own_private, &[7; 20]))),
        ([8; 20], 3, None),
    ];
    let peer = std::thread::spawn(move || serve_auth(listener, rounds));
    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port, 1).await.unwrap();
    drop(driver);
    peer.join().unwrap();
}

#[test]
fn external_identities_load_from_pkcs8_or_pkcs1_and_refuse_anything_else() {
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::{EncodePrivateKey, LineEnding};
    let pkcs1 = preferred_pkcs1_pem();
    let pkcs8 = rsa::RsaPrivateKey::from_pkcs1_pem(pkcs1)
        .unwrap()
        .to_pkcs8_pem(LineEnding::LF)
        .unwrap();
    assert_eq!(
        load_external_identity_pem(pkcs1.as_bytes()).unwrap().len(),
        1
    );
    assert_eq!(
        load_external_identity_pem(pkcs8.as_bytes()).unwrap().len(),
        1
    );

    let mut oversized = pkcs8.as_bytes().to_vec();
    oversized.resize(32769, b'\n');
    let small = rsa::RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 1024)
        .unwrap()
        .to_pkcs8_pem(LineEnding::LF)
        .unwrap();
    for (bytes, why) in [
        (oversized.as_slice(), "over 32 KiB"),
        (&[0xff, 0xfe, 0x00][..], "not UTF-8"),
        (small.as_bytes(), "1024-bit"),
        (
            b"-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n".as_slice(),
            "OpenSSH",
        ),
        (&pkcs1.as_bytes()[..400], "truncated"),
        (b"".as_slice(), "empty"),
    ] {
        let error = load_external_identity_pem(bytes).expect_err(why);
        assert!(
            !error.contains("MII") && !error.contains("AAAA"),
            "{why}: {error}"
        );
    }
}

/// The device's side of a TV that trusts none of the host's keys: one token
/// per key, each answered with a signature, then the token a host that may
/// ask for approval answers with its public key.
fn refuse_every_signature(socket: &mut TcpStream, keys: usize) {
    for round in 0..keys {
        send(socket, b"AUTH", 1, 0, &[40 + round as u8; 20]);
        let (command, kind, _) = receive(socket);
        assert_eq!((command.as_slice(), kind), (b"AUTH".as_slice(), 2));
    }
    send(socket, b"AUTH", 1, 0, &[50; 20]);
}

#[tokio::test]
async fn a_quiet_connect_never_offers_the_key_and_reports_not_allowed() {
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        refuse_every_signature(&mut socket, 1);
        // No AUTH_RSAPUBLICKEY (or anything else) may follow: the host hangs up.
        assert_closed(&mut socket);
    });
    driver.begin_request(1).unwrap();
    let started = std::time::Instant::now();
    let result = driver
        .connect_with(
            "127.0.0.1",
            port,
            1,
            ConnectAuth::SignaturesOnly,
            Duration::from_secs(10),
        )
        .await;
    assert_eq!(result, Err(ConnectFailure::NotAllowed));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "no wait for a person"
    );
    assert!(!driver.awaiting_authorization());
    assert!(driver.info().is_none());
    peer.join().unwrap();
}

#[tokio::test]
async fn a_quiet_connect_succeeds_once_the_tv_trusts_the_key() {
    use rsa::pkcs8::DecodePrivateKey;
    let own = fixture_key();
    let own_private =
        rsa::RsaPrivateKey::from_pkcs8_pem(&std::fs::read_to_string(own.path()).unwrap()).unwrap();
    let driver = WirelessAdb::with_existing_key(own.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let rounds = vec![([7; 20], 2, Some(auth_signature(&own_private, &[7; 20])))];
    let peer = std::thread::spawn(move || serve_auth(listener, rounds));
    driver.begin_request(1).unwrap();
    driver
        .connect_with(
            "127.0.0.1",
            port,
            1,
            ConnectAuth::SignaturesOnly,
            Duration::from_secs(10),
        )
        .await
        .unwrap();
    assert_eq!(driver.info().unwrap().0, format!("127.0.0.1:{port}"));
    drop(driver);
    peer.join().unwrap();
}

/// Upper bound for an event the approval tests wait on. Not a timing claim:
/// they still prove the request keeps waiting (1.5 s) before Allow, and that
/// a canceled or closed request ends without approval.
const OFFER_OR_CONNECT_DEADLINE: Duration = Duration::from_secs(15);

#[tokio::test]
async fn an_approval_request_offers_the_key_and_waits_for_allow_within_its_budget() {
    let key = fixture_key();
    let audit_dir = tempfile::tempdir().unwrap();
    let observations = Arc::new(Mutex::new(Vec::new()));
    let observed = observations.clone();
    let driver = Arc::new(
        WirelessAdb::with_existing_key(key.path().into(), Leases::new())
            .with_auth_diagnostics(audit_dir.path().join("history"), move |diag| {
                lock_recovering(&observed).push(diag)
            }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (offered_tx, offered_rx) = tokio::sync::oneshot::channel();
    let (allow_tx, allow_rx) = std::sync::mpsc::channel::<()>();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        refuse_every_signature(&mut socket, 1);
        let (command, kind, payload) = receive(&mut socket);
        assert_eq!((command.as_slice(), kind), (b"AUTH".as_slice(), 3));
        assert!(payload.starts_with(b"QAAAA"));
        offered_tx.send(()).unwrap();
        // The person reads the prompt and chooses Allow some time later.
        allow_rx.recv().unwrap();
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let _ = std::io::copy(&mut socket, &mut std::io::sink());
    });
    driver.begin_request(1).unwrap();
    let requesting = driver.clone();
    let task = tokio::spawn(async move {
        requesting
            .connect_with(
                "127.0.0.1",
                port,
                1,
                ConnectAuth::OfferPublicKey,
                Duration::from_secs(20),
            )
            .await
    });
    // The offer is an event the peer reports; the bound only stops a hung
    // test. Debug-build RSA signing on a loaded CI runner can take seconds,
    // and it is still well inside the 20 s request budget.
    tokio::time::timeout(OFFER_OR_CONNECT_DEADLINE, offered_rx)
        .await
        .expect("the request offers the public key")
        .unwrap();
    // The peer reports the offer as soon as it reads the AUTH packet; the
    // driver raises the flag only once its own write has returned.
    let flagged = tokio::time::Instant::now() + OFFER_OR_CONNECT_DEADLINE;
    while !driver.awaiting_authorization() {
        assert!(
            tokio::time::Instant::now() < flagged,
            "the driver never reported that it awaits authorization"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Longer than a quiet connect would ever wait for an answer.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        !task.is_finished(),
        "the request keeps waiting for the person"
    );
    allow_tx.send(()).unwrap();
    tokio::time::timeout(OFFER_OR_CONNECT_DEADLINE, task)
        .await
        .expect("the request connects once the person allows it")
        .unwrap()
        .unwrap();
    assert!(!driver.awaiting_authorization());
    assert!(driver.info().is_some());
    let rows = lock_recovering(&observations);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].stage,
        atv_optimizer_core::engine::telemetry_diag::AuthStage::Offer
    );
    assert_eq!(
        rows[1].auth,
        atv_optimizer_core::engine::telemetry_diag::AuthOutcome::PublicKey
    );
    assert!(rows[1].public_key_offered);
    drop(rows);
    drop(driver);
    peer.join().unwrap();
}

#[tokio::test]
async fn a_canceled_or_closed_approval_request_is_not_approved() {
    for cancel in [true, false] {
        let key = fixture_key();
        let driver = Arc::new(WirelessAdb::with_existing_key(
            key.path().into(),
            Leases::new(),
        ));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            assert_eq!(receive(&mut socket).0, b"CNXN");
            refuse_every_signature(&mut socket, 1);
            assert_eq!(receive(&mut socket).1, 3);
            if cancel {
                assert_closed(&mut socket);
            }
            // Otherwise the TV ends the connection itself, as a deny can.
        });
        driver.begin_request(1).unwrap();
        let requesting = driver.clone();
        let task = tokio::spawn(async move {
            requesting
                .connect_with(
                    "127.0.0.1",
                    port,
                    1,
                    ConnectAuth::OfferPublicKey,
                    Duration::from_secs(20),
                )
                .await
        });
        // Hang bounds on events, as in the approval test: debug-build RSA
        // signing on a loaded runner can take seconds before the offer.
        tokio::time::timeout(OFFER_OR_CONNECT_DEADLINE, async {
            while !driver.awaiting_authorization() && !task.is_finished() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        if cancel {
            driver.begin_request(2).unwrap();
        }
        let result = tokio::time::timeout(OFFER_OR_CONNECT_DEADLINE, task)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(result, Err(ConnectFailure::NotApproved(_))),
            "{result:?}"
        );
        assert!(!driver.awaiting_authorization());
        assert!(driver.info().is_none());
        peer.join().unwrap();
    }
}

#[tokio::test]
async fn a_tv_that_no_longer_allows_the_key_fails_quiet_downloads_with_how_to_fix_it() {
    // Default for both apps is quiet; an explicit opt-in remains available.
    for quiet in [true, false] {
        let key = fixture_key();
        let mut driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
        if !quiet {
            driver = driver.with_dedicated_connections(ConnectAuth::OfferPublicKey);
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let mut selected = accept(&listener);
            assert_eq!(receive(&mut selected).0, b"CNXN");
            send(&mut selected, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
            serve_download_identity(&mut selected);
            // Trust was revoked (or Allow was chosen without Always allow).
            let mut transfer = accept(&listener);
            assert_eq!(receive(&mut transfer).0, b"CNXN");
            refuse_every_signature(&mut transfer, 1);
            if quiet {
                assert_closed(&mut transfer);
            } else {
                assert_eq!(
                    receive(&mut transfer).1,
                    3,
                    "an explicit public-key policy still offers its key"
                );
            }
        });
        driver.begin_request(1).unwrap();
        driver.connect("127.0.0.1", port, 1).await.unwrap();
        let serial = format!("127.0.0.1:{port}");
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("fixture");
        let error = driver
            .raw_transfer(&["-s", &serial, "pull", "/fixture", local.to_str().unwrap()])
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(error.contains(NO_LONGER_ALLOWED), quiet, "{error}");
        assert!(!local.exists());
        peer.join().unwrap();
    }
}

#[tokio::test]
async fn an_approval_request_that_runs_out_its_deadline_is_not_approved() {
    // The budget is the approval wait; a short one stands in for ten minutes.
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        refuse_every_signature(&mut socket, 1);
        assert_eq!(receive(&mut socket).1, 3);
        // Nobody answers the prompt.
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert_closed(&mut socket);
    });
    driver.begin_request(1).unwrap();
    let started = std::time::Instant::now();
    let result = driver
        .connect_with(
            "127.0.0.1",
            port,
            1,
            ConnectAuth::OfferPublicKey,
            Duration::from_millis(1500),
        )
        .await;
    assert!(
        matches!(result, Err(ConnectFailure::NotApproved(_))),
        "{result:?}"
    );
    assert!(started.elapsed() >= Duration::from_millis(1400));
    peer.join().unwrap();
}

#[tokio::test]
async fn a_quiet_handshake_timeout_is_a_failure_that_mentions_no_prompt() {
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        // Open but silent: no AUTH, no CNXN.
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert_closed(&mut socket);
    });
    driver.begin_request(1).unwrap();
    let result = driver
        .connect_with(
            "127.0.0.1",
            port,
            1,
            ConnectAuth::SignaturesOnly,
            Duration::from_millis(800),
        )
        .await;
    match result {
        Err(ConnectFailure::Failed(message)) => {
            assert!(
                !message.contains("prompt") && !message.contains("Allow"),
                "{message}"
            );
        }
        other => panic!("{other:?}"),
    }
    peer.join().unwrap();
}

/// Return the actual upload command, then acknowledge its single shell service.
fn serve_upload_phase(socket: &mut TcpStream, marker: &str) -> String {
    let (kind, local, payload) = receive(socket);
    assert_eq!(kind, b"OPEN");
    let command = String::from_utf8(payload).unwrap();
    assert!(command.starts_with("shell,v2,raw:"));
    send(socket, b"OKAY", 1, local, &[]);
    for (channel, bytes) in [(1u8, marker.as_bytes()), (3, &[0][..])] {
        let mut frame = vec![channel];
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(bytes);
        send(socket, b"WRTE", 1, local, &frame);
        assert_eq!(receive(socket).0, b"OKAY");
    }
    send(socket, b"CLSE", 1, local, &[]);
    command
}

#[tokio::test]
async fn upload_transaction_keeps_one_verified_socket_across_every_phase() {
    let connected = connected_driver(|mut selected, listener| {
        serve_download_identity(&mut selected);
        let mut upload = accept(&listener);
        assert_eq!(receive(&mut upload).0, b"CNXN");
        send(&mut upload, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_download_identity(&mut upload);
        assert!(serve_upload_phase(&mut upload, "atvopt-absent\n").contains("if [ -d"));
        assert!(serve_upload_phase(&mut upload, "atvopt-safe-shell\n").contains("KSH_VERSION"));
        let mkdir = serve_upload_phase(&mut upload, "atvopt-created\n");
        assert!(mkdir.contains("mkdir '/sdcard/.atvopt-upload-"));
        let (path, data) = serve_push(&mut upload, false, || {});
        assert!(path.starts_with("/sdcard/.atvopt-upload-"));
        assert!(path.contains("/payload,"));
        assert_eq!(data, b"abc");
        assert!(serve_upload_phase(&mut upload, "3\n").contains("stat -c %s"));
        let commit = serve_upload_phase(&mut upload, "atvopt-committed\n");
        assert!(commit.contains("set -C"));
        assert!(commit.contains("/proc/self/fd/1"));
        assert!(serve_upload_phase(&mut upload, "atvopt-clean\n").contains("rmdir"));
        serve_download_identity(&mut selected);
    })
    .await;
    let local = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(local.path(), b"abc").unwrap();
    let result = connected
        .driver
        .upload_file(
            &connected.serial,
            "fixture-tv",
            local.path(),
            "/sdcard/movie",
            3,
            false,
        )
        .await
        .unwrap();
    assert_eq!(
        result,
        atv_optimizer_core::adb::upload::UploadResult::Uploaded { verified: true }
    );
    assert_eq!(
        connected
            .driver
            .verified_owned_hardware_id(&connected.serial, Duration::from_secs(2))
            .await
            .unwrap(),
        "fixture-tv"
    );
    connected.peer.join().unwrap();
}

#[tokio::test]
async fn dropping_upload_during_commit_cancels_dedicated_socket_not_selected_tv() {
    let (commit_tx, commit_rx) = std::sync::mpsc::channel();
    let connected = connected_driver(move |mut selected, listener| {
        serve_download_identity(&mut selected);
        let mut upload = accept(&listener);
        assert_eq!(receive(&mut upload).0, b"CNXN");
        send(&mut upload, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_download_identity(&mut upload);
        serve_upload_phase(&mut upload, "atvopt-absent\n");
        serve_upload_phase(&mut upload, "atvopt-created\n");
        serve_push(&mut upload, false, || {});
        serve_upload_phase(&mut upload, "3\n");
        let (kind, _, payload) = receive(&mut upload);
        assert_eq!(kind, b"OPEN");
        assert!(String::from_utf8_lossy(&payload).contains("mv -fT"));
        commit_tx.send(()).unwrap();
        let mut byte = [0];
        assert_eq!(
            upload.read(&mut byte).unwrap(),
            0,
            "parent cancellation closes phase socket"
        );
        serve_download_identity(&mut selected);
    })
    .await;
    let driver = Arc::new(connected.driver);
    let local = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(local.path(), b"abc").unwrap();
    let worker_driver = driver.clone();
    let serial = connected.serial.clone();
    let path = local.path().to_owned();
    let worker = tokio::spawn(async move {
        worker_driver
            .upload_file(&serial, "fixture-tv", &path, "/sdcard/movie", 3, true)
            .await
    });
    tokio::task::spawn_blocking(move || commit_rx.recv_timeout(Duration::from_secs(5)).unwrap())
        .await
        .unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert_eq!(
        driver
            .verified_owned_hardware_id(&connected.serial, Duration::from_secs(2))
            .await
            .unwrap(),
        "fixture-tv"
    );
    connected.peer.join().unwrap();
}

#[tokio::test]
async fn queued_upload_refuses_new_generation_at_the_same_endpoint_before_identity_probe() {
    let connected = connected_driver(|selected_a, listener| {
        // A new connection B at the same address is ready to replace A while the
        // upload's identity worker waits for conn. Neither may get an upload probe.
        let mut selected_b = accept(&listener);
        assert_eq!(receive(&mut selected_b).0, b"CNXN");
        send(&mut selected_b, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        drop(selected_a);
        // The only service allowed on B is this explicitly requested later liveness
        // check. A mistaken hardware probe would fail this exact OPEN assertion.
        serve_shell(&mut selected_b, "echo ok", &[(1, b"ok\n"), (3, &[0])]);
        listener.set_nonblocking(true).unwrap();
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock), "no dedicated upload connection may have opened");
    }).await;
    let address: SocketAddr = connected.serial.parse().unwrap();
    let key = connected._key.path().to_owned();
    let replacement = tokio::task::spawn_blocking(move || {
        ADBTcpDevice::new_with_custom_private_key_and_auth_timeout(
            address,
            key,
            Duration::from_secs(2),
        )
        .unwrap()
    })
    .await
    .unwrap();
    let local = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(local.path(), b"abc").unwrap();
    let mut upload = Box::pin(connected.driver.upload_file(
        &connected.serial,
        "fixture-tv",
        local.path(),
        "/sdcard/movie",
        3,
        false,
    ));
    {
        use std::future::Future;
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let mut guard = lock_recovering(&connected.driver.conn);
        // Polling reaches spawn_blocking only AFTER atomically capturing generation 1.
        // Holding conn makes the worker wait, so replacement ordering is deterministic.
        assert!(upload.as_mut().poll(&mut context).is_pending());
        assert_eq!(guard.as_ref().unwrap().request_id, 1);
        *guard = Some(Connection {
            device: replacement,
            serial: connected.serial.clone(),
            request_id: 2,
        });
        lock_recovering(&connected.driver.identity)
            .as_mut()
            .unwrap()
            .request_id = 2;
    }
    let error = upload.await.unwrap_err().to_string();
    assert!(
        error.contains("connection changed while the upload was waiting"),
        "{error}"
    );
    assert_eq!(
        connected
            .driver
            .shell(&connected.serial, "echo ok")
            .await
            .unwrap()
            .stdout,
        "ok\n"
    );
    connected.peer.join().unwrap();
}

#[tokio::test]
async fn upload_rejects_stale_frontend_hardware_identity_before_dedicated_connection() {
    let connected = connected_driver(|mut selected, listener| {
        serve_download_identity(&mut selected); // Actually fixture-tv, not caller's original-tv.
        serve_shell(&mut selected, "echo ok", &[(1, b"ok\n"), (3, &[0])]);
        listener.set_nonblocking(true).unwrap();
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    }).await;
    let local = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(local.path(), b"abc").unwrap();
    // Empty/placeholder identities fail before even querying the selected socket.
    for expected in ["", " unknown "] {
        let error = connected
            .driver
            .upload_file(
                &connected.serial,
                expected,
                local.path(),
                "/sdcard/movie",
                3,
                false,
            )
            .await
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("needs a verified TV hardware identity"),
            "{error}"
        );
    }
    let error = connected
        .driver
        .upload_file(
            &connected.serial,
            "original-tv",
            local.path(),
            "/sdcard/movie",
            3,
            true,
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("hardware identity changed since the upload was selected"),
        "{error}"
    );
    assert_eq!(
        connected
            .driver
            .shell(&connected.serial, "echo ok")
            .await
            .unwrap()
            .stdout,
        "ok\n"
    );
    connected.peer.join().unwrap();
}

const HARDWARE_ID: &[u8] = b"1324619053514\n";

/// A driver allowed one extra connection, connected to a loopback TV that
/// reports `reported` as its hardware id at connect and then runs `serve`.
async fn parallel_driver<F>(reported: &'static [u8], serve: F) -> Connected
where
    F: FnOnce(TcpStream, TcpListener) + Send + 'static,
{
    let key = fixture_key();
    let driver =
        WirelessAdb::with_existing_key(key.path().into(), Leases::new()).with_parallel_commands(1);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_shell(
            &mut socket,
            "getprop ro.serialno",
            &[(1, reported), (3, &[0])],
        );
        serve(socket, listener);
    });
    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port, 1).await.unwrap();
    Connected {
        driver,
        serial: format!("127.0.0.1:{port}"),
        peer,
        _key: key,
    }
}

/// Accept an extra connection and answer its identity check with `reported`.
fn accept_extra(listener: &TcpListener, reported: &[u8]) -> TcpStream {
    let mut extra = accept(listener);
    assert_eq!(receive(&mut extra).0, b"CNXN");
    send(&mut extra, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
    serve_shell(
        &mut extra,
        "getprop ro.serialno",
        &[(1, reported), (3, &[0])],
    );
    extra
}

/// Take `command`'s OPEN and accept it, leaving the stream waiting.
fn hold_shell(socket: &mut TcpStream, command: &str) -> u32 {
    let (kind, local, payload) = receive(socket);
    assert_eq!(kind, b"OPEN");
    assert_eq!(payload, format!("shell,v2,raw:{command}\0").as_bytes());
    send(socket, b"OKAY", 1, local, &[]);
    local
}

/// Finish a stream [`hold_shell`] left waiting with `stdout` and exit 0.
fn finish_shell(socket: &mut TcpStream, local: u32, stdout: &[u8]) {
    for (channel, payload) in [(1u8, stdout), (3, &[0])] {
        let mut frame = vec![channel];
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(payload);
        send(socket, b"WRTE", 1, local, &frame);
        assert_eq!(receive(socket).0, b"OKAY");
    }
    send(socket, b"CLSE", 1, local, &[]);
}

fn assert_no_new_connection(listener: &TcpListener) {
    listener.set_nonblocking(true).unwrap();
    match listener.accept() {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("an extra connection was opened: {other:?}"),
    }
}

/// Run `dumpsys meminfo` (held by the TV until it finishes the others) and,
/// once the TV holds it, `commands` one after another.
async fn beside_a_slow_command(
    tv: &Connected,
    held: std::sync::mpsc::Receiver<()>,
    commands: &[&str],
) -> (String, Vec<String>) {
    let slow = tv.driver.shell(&tv.serial, "dumpsys meminfo");
    let others = async {
        tokio::task::spawn_blocking(move || held.recv().unwrap())
            .await
            .unwrap();
        let mut outputs = Vec::new();
        for command in commands {
            outputs.push(tv.driver.shell(&tv.serial, command).await.unwrap().stdout);
        }
        outputs
    };
    let (slow, others) = tokio::join!(slow, others);
    (slow.unwrap().stdout, others)
}

#[tokio::test]
async fn commands_run_beside_a_slow_one_on_an_extra_connection_that_is_reused() {
    let (held, holding) = std::sync::mpsc::channel();
    let tv = parallel_driver(HARDWARE_ID, move |mut main, listener| {
        let slow = hold_shell(&mut main, "dumpsys meminfo");
        held.send(()).unwrap();
        // Both commands finish on one extra connection while the slow one
        // still holds the main connection.
        let mut extra = accept_extra(&listener, HARDWARE_ID);
        serve_shell(&mut extra, "echo fast", &[(1, b"fast\n"), (3, &[0])]);
        serve_shell(&mut extra, "echo again", &[(1, b"again\n"), (3, &[0])]);
        assert_no_new_connection(&listener);
        finish_shell(&mut main, slow, b"slow\n");
    })
    .await;
    let (slow, others) = beside_a_slow_command(&tv, holding, &["echo fast", "echo again"]).await;
    assert_eq!(slow, "slow\n");
    assert_eq!(others, ["fast\n", "again\n"]);
    tv.peer.join().unwrap();
}

#[tokio::test]
async fn an_extra_connection_reaching_another_tv_is_closed_and_the_command_waits() {
    let (held, holding) = std::sync::mpsc::channel();
    let tv = parallel_driver(HARDWARE_ID, move |mut main, listener| {
        let slow = hold_shell(&mut main, "dumpsys meminfo");
        held.send(()).unwrap();
        let mut extra = accept_extra(&listener, b"0323716101827\n");
        assert_closed(&mut extra);
        finish_shell(&mut main, slow, b"slow\n");
        serve_shell(&mut main, "echo fast", &[(1, b"fast\n"), (3, &[0])]);
    })
    .await;
    let (slow, others) = beside_a_slow_command(&tv, holding, &["echo fast"]).await;
    assert_eq!(slow, "slow\n");
    assert_eq!(others, ["fast\n"]);
    tv.peer.join().unwrap();
}

#[tokio::test]
async fn a_tv_without_a_hardware_id_gets_no_extra_connections() {
    let (held, holding) = std::sync::mpsc::channel();
    let tv = parallel_driver(b"unknown\n", move |mut main, listener| {
        let slow = hold_shell(&mut main, "dumpsys meminfo");
        held.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert_no_new_connection(&listener);
        finish_shell(&mut main, slow, b"slow\n");
        serve_shell(&mut main, "echo fast", &[(1, b"fast\n"), (3, &[0])]);
    })
    .await;
    let (slow, others) = beside_a_slow_command(&tv, holding, &["echo fast"]).await;
    assert_eq!(slow, "slow\n");
    assert_eq!(others, ["fast\n"]);
    tv.peer.join().unwrap();
}

#[tokio::test]
async fn disconnecting_closes_the_extra_connections() {
    let (held, holding) = std::sync::mpsc::channel();
    let tv = parallel_driver(HARDWARE_ID, move |mut main, listener| {
        let slow = hold_shell(&mut main, "dumpsys meminfo");
        held.send(()).unwrap();
        let mut extra = accept_extra(&listener, HARDWARE_ID);
        serve_shell(&mut extra, "echo fast", &[(1, b"fast\n"), (3, &[0])]);
        finish_shell(&mut main, slow, b"slow\n");
        assert_closed(&mut extra);
        assert_closed(&mut main);
    })
    .await;
    let (_, others) = beside_a_slow_command(&tv, holding, &["echo fast"]).await;
    assert_eq!(others, ["fast\n"]);
    tv.driver
        .raw(&["disconnect", tv.serial.as_str()])
        .await
        .unwrap();
    tv.peer.join().unwrap();
}

#[tokio::test]
async fn an_extra_connection_that_dies_leaves_the_tv_connected() {
    let (held, holding) = std::sync::mpsc::channel();
    let tv = parallel_driver(HARDWARE_ID, move |mut main, listener| {
        let slow = hold_shell(&mut main, "dumpsys meminfo");
        held.send(()).unwrap();
        let mut extra = accept_extra(&listener, HARDWARE_ID);
        hold_shell(&mut extra, "echo fast");
        drop(extra);
        finish_shell(&mut main, slow, b"slow\n");
        serve_shell(&mut main, "echo after", &[(1, b"after\n"), (3, &[0])]);
    })
    .await;
    let slow = tv.driver.shell(&tv.serial, "dumpsys meminfo");
    let fast = async {
        tokio::task::spawn_blocking(move || holding.recv().unwrap())
            .await
            .unwrap();
        tv.driver.shell(&tv.serial, "echo fast").await
    };
    let (slow, fast) = tokio::join!(slow, fast);
    assert_eq!(slow.unwrap().stdout, "slow\n");
    let error = fast.unwrap_err().to_string();
    assert!(error.contains("outcome is unknown"), "{error}");
    assert!(!error.contains(CONNECTION_LOST_PREFIX), "{error}");
    assert_eq!(
        tv.driver
            .shell(&tv.serial, "echo after")
            .await
            .unwrap()
            .stdout,
        "after\n",
        "the main connection was kept"
    );
    tv.peer.join().unwrap();
}

#[tokio::test]
async fn automatic_recovery_never_requests_approval_after_a_signature_refusal() {
    use atv_optimizer_core::engine::telemetry_diag::{AuthFailure, AuthOutcome};
    let key = fixture_key();
    let dir = tempfile::tempdir().unwrap();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let sink = reports.clone();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new())
        .with_auth_diagnostics(dir.path().join("history"), move |diag| {
            lock_recovering(&sink).push(diag)
        });
    for (request, expected) in [(1, Some("fixture-tv")), (2, None)] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            assert_eq!(receive(&mut socket).0, b"CNXN");
            refuse_every_signature(&mut socket, 1);
            assert_closed(&mut socket);
        });
        driver.begin_request(request).unwrap();
        let result = driver
            .connect_saved_with_origin("127.0.0.1", port, request, expected, AuthOrigin::Recovery)
            .await;
        peer.join().unwrap();
        assert_eq!(result, Err(ConnectFailure::NotAllowed));
        assert!(!driver.awaiting_authorization());
        assert!(driver.info().is_none());
    }
    let rows = lock_recovering(&reports);
    assert_eq!(rows.len(), 2);
    for row in rows.iter() {
        assert_eq!(row.origin, AuthOrigin::Recovery);
        assert_eq!(row.failure, AuthFailure::KeyRejected);
        assert_eq!(row.auth, AuthOutcome::Rejected);
        assert!(!row.public_key_offered);
    }
}

#[tokio::test]
async fn automatic_recovery_checks_the_hardware_id_after_a_trusted_signature() {
    let key = fixture_key();
    let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new());
    for (request, reported) in [(1, "replacement"), (2, "fixture-tv")] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            assert_eq!(receive(&mut socket).0, b"CNXN");
            send(&mut socket, b"AUTH", 1, 0, &[40; 20]);
            let (command, kind, _) = receive(&mut socket);
            assert_eq!((command.as_slice(), kind), (b"AUTH".as_slice(), 2));
            send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
            serve_shell(
                &mut socket,
                "getprop ro.serialno",
                &[(1, reported.as_bytes()), (3, &[0])],
            );
        });
        driver.begin_request(request).unwrap();
        let result = driver
            .connect_saved_with_origin(
                "127.0.0.1",
                port,
                request,
                Some("fixture-tv"),
                AuthOrigin::Recovery,
            )
            .await;
        peer.join().unwrap();
        if reported == "fixture-tv" {
            result.unwrap();
            assert!(driver.info().is_some());
        } else {
            assert_eq!(
                result,
                Err(ConnectFailure::IdentityMismatch { changed: true })
            );
            assert!(driver.info().is_none());
        }
    }
}

#[tokio::test]
async fn a_real_reauthorization_exchange_keeps_same_key_and_tv_history_after_restart() {
    use atv_optimizer_core::engine::telemetry_diag::{
        AuthKeyContinuity, AuthOrigin, AuthPrior, AuthTarget,
    };
    let dir = tempfile::tempdir().unwrap();
    let key = fixture_key();
    let reports = Arc::new(Mutex::new(Vec::new()));
    for iteration in 0..2 {
        let sink = reports.clone();
        let driver = WirelessAdb::with_existing_key(key.path().into(), Leases::new())
            .with_auth_diagnostics(dir.path().join("history"), move |diag| {
                lock_recovering(&sink).push(diag)
            });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            assert_eq!(receive(&mut socket).0, b"CNXN");
            refuse_every_signature(&mut socket, 1);
            assert_eq!(receive(&mut socket).1, 3);
            send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
            serve_shell(
                &mut socket,
                "getprop ro.serialno",
                &[(1, b"fixture-tv\n"), (3, &[0])],
            );
        });
        driver.begin_request(1).unwrap();
        driver
            .connect_saved_with_origin(
                "127.0.0.1",
                port,
                1,
                Some("fixture-tv"),
                AuthOrigin::SavedConnect,
            )
            .await
            .unwrap();
        peer.join().unwrap();
        let rows = lock_recovering(&reports);
        let final_row = rows.last().unwrap();
        assert_eq!(final_row.target, AuthTarget::Verified);
        assert!(final_row.public_key_offered);
        if iteration == 1 {
            assert_eq!(final_row.key, AuthKeyContinuity::Same);
            assert_eq!(final_row.prior, AuthPrior::PublicKey);
            assert_eq!(final_row.origin, AuthOrigin::SavedConnect);
        }
    }
}

#[tokio::test]
async fn stalled_handshake_does_not_block_or_overwrite_newer_connect() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        operations.clone(),
    ));

    let slow_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let slow_port = slow_listener.local_addr().unwrap().port();
    let (in_probe_tx, in_probe_rx) = tokio::sync::oneshot::channel();
    let (release_probe_tx, release_probe_rx) = std::sync::mpsc::channel();
    let slow_peer = std::thread::spawn(move || {
        let mut socket = accept(&slow_listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        let (kind, local, payload) = receive(&mut socket);
        assert_eq!(kind, b"OPEN");
        assert_eq!(payload, b"shell,v2,raw:getprop ro.serialno\0");
        in_probe_tx.send(()).unwrap();
        // Wait until the newer connect on `fast_peer` has already published.
        let _ = release_probe_rx.recv_timeout(Duration::from_secs(5));
        // Ignore write errors in case control cancellation already closed the socket.
        let _ = local;
    });

    driver.begin_request(1).unwrap();
    let slow_driver = driver.clone();
    let slow_task = tokio::spawn(async move {
        slow_driver
            .connect_saved("127.0.0.1", slow_port, 1, Some("slow-tv"))
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), in_probe_rx)
        .await
        .unwrap()
        .unwrap();

    let fast_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let fast_port = fast_listener.local_addr().unwrap().port();
    let fast_peer = std::thread::spawn(move || {
        let mut socket = accept(&fast_listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_shell(&mut socket, "echo fast", &[(1, b"fast\n"), (3, &[0])]);
    });

    driver.begin_request(2).unwrap();
    tokio::time::timeout(
        Duration::from_secs(2),
        driver.connect("127.0.0.1", fast_port, 2),
    )
    .await
    .unwrap()
    .unwrap();

    let fast_serial = format!("127.0.0.1:{fast_port}");
    assert_eq!(driver.info().unwrap().0, fast_serial);
    assert_eq!(
        driver
            .shell(&fast_serial, "echo fast")
            .await
            .unwrap()
            .stdout
            .trim(),
        "fast"
    );

    let _ = release_probe_tx.send(());
    assert!(tokio::time::timeout(Duration::from_secs(2), slow_task)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert_eq!(driver.info().unwrap().0, fast_serial);
    assert!(
        operations
            .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
            .await
    );
    fast_peer.join().unwrap();
    slow_peer.join().unwrap();
}

#[tokio::test]
async fn disconnect_serial_cancels_in_flight_connect_and_prevents_resurrection() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        operations.clone(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let serial = format!("127.0.0.1:{port}");
    let (waiting_tx, waiting_rx) = tokio::sync::oneshot::channel();
    let peer = std::thread::spawn(move || {
        let mut socket = accept(&listener);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"AUTH", 1, 0, &[42; 20]);
        assert_eq!(receive(&mut socket).1, 2);
        send(&mut socket, b"AUTH", 1, 0, &[43; 20]);
        assert_eq!(receive(&mut socket).1, 3);
        waiting_tx.send(()).unwrap();
        assert_closed(&mut socket);
    });

    driver.begin_request(1).unwrap();
    let connecting = driver.clone();
    let task = tokio::spawn(async move { connecting.connect("127.0.0.1", port, 1).await });
    tokio::time::timeout(Duration::from_secs(2), waiting_rx)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !driver.awaiting_authorization() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    // `disconnect_serial` must not block behind the stalled handshake, must cancel it
    // immediately, and must leave no published connection.
    tokio::time::timeout(Duration::from_secs(2), driver.raw(&["disconnect", &serial]))
        .await
        .unwrap()
        .unwrap();

    assert!(tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(!driver.awaiting_authorization());
    assert!(driver.info().is_none());
    assert!(
        operations
            .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
            .await
    );
    peer.join().unwrap();
}

#[tokio::test]
async fn disconnect_serial_cancels_pending_switch_without_dropping_published_tv() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        operations.clone(),
    ));

    let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_a = listener_a.local_addr().unwrap().port();
    let serial_a = format!("127.0.0.1:{port_a}");
    let (done_a_tx, done_a_rx) = std::sync::mpsc::channel();
    let peer_a = std::thread::spawn(move || {
        let mut socket = accept(&listener_a);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        serve_shell(&mut socket, "echo still-a", &[(1, b"still-a\n"), (3, &[0])]);
        let _ = done_a_rx.recv_timeout(Duration::from_secs(5));
    });

    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port_a, 1).await.unwrap();
    assert_eq!(driver.info().unwrap().0, serial_a);

    let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_b = listener_b.local_addr().unwrap().port();
    let serial_b = format!("127.0.0.1:{port_b}");
    let (waiting_b_tx, waiting_b_rx) = tokio::sync::oneshot::channel();
    let peer_b = std::thread::spawn(move || {
        let mut socket = accept(&listener_b);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"AUTH", 1, 0, &[42; 20]);
        assert_eq!(receive(&mut socket).1, 2);
        send(&mut socket, b"AUTH", 1, 0, &[43; 20]);
        assert_eq!(receive(&mut socket).1, 3);
        waiting_b_tx.send(()).unwrap();
        assert_closed(&mut socket);
    });

    driver.begin_request(2).unwrap();
    let driver_b = driver.clone();
    let task_b = tokio::spawn(async move { driver_b.connect("127.0.0.1", port_b, 2).await });
    tokio::time::timeout(Duration::from_secs(2), waiting_b_rx)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !driver.awaiting_authorization() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    // Disconnecting the pending TV B cancels B immediately and leaves TV A published.
    tokio::time::timeout(
        Duration::from_secs(2),
        driver.raw(&["disconnect", &serial_b]),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(2), task_b)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    assert!(!driver.awaiting_authorization());
    assert_eq!(driver.info().unwrap().0, serial_a);
    assert_eq!(
        driver
            .shell(&serial_a, "echo still-a")
            .await
            .unwrap()
            .stdout
            .trim(),
        "still-a"
    );

    // An unrelated serial still fails against the published connection.
    assert!(driver.raw(&["disconnect", "127.0.0.1:1"]).await.is_err());
    assert_eq!(driver.info().unwrap().0, serial_a);

    done_a_tx.send(()).unwrap();
    peer_a.join().unwrap();
    peer_b.join().unwrap();
    drop(driver);
    assert!(
        operations
            .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
            .await
    );
}

#[tokio::test]
async fn disconnect_serial_cancels_phase_c_blocked_on_busy_connection() {
    let key = fixture_key();
    let operations = Leases::new();
    let driver = Arc::new(WirelessAdb::with_existing_key(
        key.path().into(),
        operations.clone(),
    ));

    let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_a = listener_a.local_addr().unwrap().port();
    let serial_a = format!("127.0.0.1:{port_a}");
    let (shell_started_tx, shell_started_rx) = tokio::sync::oneshot::channel();
    let (release_shell_tx, release_shell_rx) = std::sync::mpsc::channel();
    let peer_a = std::thread::spawn(move || {
        let mut socket = accept(&listener_a);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        let (kind, local, payload) = receive(&mut socket);
        assert_eq!(kind, b"OPEN");
        assert_eq!(payload, b"shell,v2,raw:echo slow\0");
        send(&mut socket, b"OKAY", 1, local, &[]);
        shell_started_tx.send(()).unwrap();
        release_shell_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        for (channel, data) in &[(1u8, &b"slow\n"[..]), (3u8, &[0u8][..])] {
            let mut frame = vec![*channel];
            frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
            frame.extend_from_slice(data);
            send(&mut socket, b"WRTE", 1, local, &frame);
            assert_eq!(receive(&mut socket).0, b"OKAY");
        }
        send(&mut socket, b"CLSE", 1, local, &[]);
    });

    driver.begin_request(1).unwrap();
    driver.connect("127.0.0.1", port_a, 1).await.unwrap();

    // Hold `conn` inside an in-flight shell command on TV A.
    let shell_driver = driver.clone();
    let shell_serial = serial_a.clone();
    let shell_task =
        tokio::spawn(async move { shell_driver.shell(&shell_serial, "echo slow").await });
    tokio::time::timeout(Duration::from_secs(2), shell_started_rx)
        .await
        .unwrap()
        .unwrap();

    // Connect TV B through Phase B so it enters Phase C waiting on `conn.try_lock()`.
    let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
    let port_b = listener_b.local_addr().unwrap().port();
    let serial_b = format!("127.0.0.1:{port_b}");
    let (handshake_b_tx, handshake_b_rx) = tokio::sync::oneshot::channel();
    let peer_b = std::thread::spawn(move || {
        let mut socket = accept(&listener_b);
        assert_eq!(receive(&mut socket).0, b"CNXN");
        send(&mut socket, b"CNXN", 0x01000000, 1048576, SHELL_V2_DEVICE);
        handshake_b_tx.send(()).unwrap();
        assert_closed(&mut socket);
    });

    driver.begin_request(2).unwrap();
    let driver_b = driver.clone();
    let task_b = tokio::spawn(async move { driver_b.connect("127.0.0.1", port_b, 2).await });
    tokio::time::timeout(Duration::from_secs(2), handshake_b_rx)
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;

    // Even while `conn` is still busy with TV A's shell command, `disconnect B`
    // must return immediately and abort Phase C before `release_shell_tx` fires.
    tokio::time::timeout(
        Duration::from_secs(2),
        driver.raw(&["disconnect", &serial_b]),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(2), task_b)
        .await
        .unwrap()
        .unwrap()
        .is_err());

    release_shell_tx.send(()).unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), shell_task)
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .stdout
            .trim(),
        "slow"
    );
    assert_eq!(driver.info().unwrap().0, serial_a);

    peer_a.join().unwrap();
    peer_b.join().unwrap();
    drop(driver);
    assert!(
        operations
            .wait_idle(tokio::time::Instant::now() + Duration::from_secs(2))
            .await
    );
}
