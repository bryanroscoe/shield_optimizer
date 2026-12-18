//! Async LAN probes (discovery) and blocking stream probes (ADB loopback proof).

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::{ClientConnection, StreamOwned};

use crate::identity::{ClientIdentity, Pin, PinVerifier, ServerKey};
use crate::net::{self, build_client_config, map_tls_io_error, server_name_for, Timeouts};
use crate::{Error, Stage};

/// Probe `host:port` over TLS (`Pin::Capture`) and verify the server's RSA
/// certificate + handshake signature without sending any application bytes.
pub async fn probe(
    host: &str,
    port: u16,
    id: Arc<ClientIdentity>,
    timeout: Duration,
) -> Result<ServerKey, Error> {
    let timeouts = Timeouts {
        connect: timeout,
        handshake: timeout,
        ..Timeouts::default()
    };
    let (_stream, server_key) =
        net::connect_tls(host, port, &id, Pin::Capture, timeouts, false).await?;
    Ok(server_key)
}

/// Complete a TLS handshake over an arbitrary blocking byte stream (`AdbDriver`
/// `tcp:6466` stream) to cryptographically verify the remote control identity.
pub fn probe_blocking<S: Read + Write>(
    stream: S,
    id: &ClientIdentity,
    timeout: Duration,
) -> Result<ServerKey, Error> {
    let verifier = Arc::new(PinVerifier::new(Pin::Capture));
    let cfg = build_client_config(id, verifier.clone(), false)?;
    let server_name = server_name_for("127.0.0.1", Pin::Capture);
    let conn = ClientConnection::new(cfg, server_name)
        .map_err(|_| Error::Protocol("Failed to start TLS connection on probe stream."))?;

    let mut tls = StreamOwned::new(conn, stream);
    let started = Instant::now();

    while tls.conn.is_handshaking() {
        if started.elapsed() > timeout {
            return Err(Error::Timeout(Stage::Handshake));
        }
        match tls.conn.complete_io(&mut tls.sock) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(map_tls_io_error(&err, &verifier));
            }
        }
    }

    verifier
        .captured_key()
        .ok_or(Error::Protocol("Server certificate missing after probe."))
}
