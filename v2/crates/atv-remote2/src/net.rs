//! Async TCP/TLS connection setup, timeouts, and shared rustls session cache.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{AlertDescription, ClientConfig};
use socket2::{SockRef, TcpKeepalive};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

use crate::identity::{ClientIdentity, Pin, PinFailure, PinVerifier, ServerKey};
use crate::{Error, Stage};

/// Operation timeouts for Android TV Remote v2 pairing, control, and probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub connect: Duration,
    pub handshake: Duration,
    pub code_wait: Duration,
    pub idle: Duration,
    pub write: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(3),
            handshake: Duration::from_secs(5),
            code_wait: Duration::from_secs(120),
            // Allow TV ping jitter, playback/screensaver pauses, and sub-30 s
            // background freezes without false timeouts; TCP_USER_TIMEOUT (10 s
            // on Android/Linux) and keepalive probes still catch dead sockets.
            idle: Duration::from_secs(45),
            write: Duration::from_secs(2),
        }
    }
}

pub(crate) fn format_socket_addr(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return format!("{trimmed}:{port}");
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return SocketAddr::new(ip, port).to_string();
    }
    format!("{trimmed}:{port}")
}

pub(crate) fn server_name_for(host: &str, pin: Pin) -> ServerName<'static> {
    match pin {
        Pin::Exact(fp) => {
            let label = format!("pin-{}.atvremote.invalid", hex::encode(&fp.0[..16]));
            ServerName::try_from(label).expect("valid fixed pin hostname")
        }
        Pin::Capture => {
            let bare = host
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split('%')
                .next()
                .unwrap_or("tv.atvremote.invalid");
            if let Ok(ip) = bare.parse::<IpAddr>() {
                ServerName::from(ip)
            } else {
                ServerName::try_from("capture.atvremote.invalid".to_string())
                    .expect("valid capture hostname")
            }
        }
    }
}

pub(crate) fn build_client_config(
    identity: &ClientIdentity,
    verifier: Arc<PinVerifier>,
) -> Result<Arc<ClientConfig>, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| Error::Protocol("Failed to configure TLS versions."))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![identity.client_cert_der()], identity.client_key_der())
        .map_err(|_| Error::Protocol("Invalid remote client certificate or key."))?;

    // Every dial builds a fresh PinVerifier, so disable TLS resumption explicitly
    // instead of keeping an unused client session cache.
    cfg.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(cfg))
}

pub(crate) fn map_tls_io_error(err: &std::io::Error, verifier: &PinVerifier) -> Error {
    if let Some(failure) = verifier.take_failure() {
        return match failure {
            PinFailure::IdentityChanged { expected, actual } => {
                Error::IdentityChanged { expected, actual }
            }
            PinFailure::UnsupportedKey => Error::UnsupportedKey,
        };
    }

    if let Some(rustls_err) = err
        .get_ref()
        .and_then(|e| e.downcast_ref::<rustls::Error>())
    {
        return map_rustls_error(rustls_err);
    }

    match err.kind() {
        std::io::ErrorKind::TimedOut => Error::Timeout(Stage::Handshake),
        std::io::ErrorKind::ConnectionRefused => Error::Unreachable,
        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::UnexpectedEof => {
            Error::TlsRefused
        }
        _ => Error::Unreachable,
    }
}

pub(crate) fn map_rustls_error(err: &rustls::Error) -> Error {
    match err {
        rustls::Error::AlertReceived(alert) => match alert {
            AlertDescription::BadCertificate
            | AlertDescription::CertificateRequired
            | AlertDescription::CertificateUnknown
            | AlertDescription::UnknownCA
            | AlertDescription::AccessDenied
            | AlertDescription::HandshakeFailure
            | AlertDescription::BadCertificateStatusResponse => Error::TlsRefused,
            _ => Error::Protocol("TLS peer rejected connection with alert."),
        },
        rustls::Error::InvalidCertificate(_)
        | rustls::Error::DecryptError
        | rustls::Error::InvalidMessage(_) => {
            Error::Protocol("Server TLS handshake verification failed.")
        }
        _ => Error::Protocol("TLS handshake failed."),
    }
}

/// Open a tuned TCP stream (`TCP_NODELAY` + TCP keepalive) and complete TLS
/// client/server authentication with [`PinVerifier`].
pub(crate) async fn connect_tls(
    host: &str,
    port: u16,
    identity: &ClientIdentity,
    pin: Pin,
    timeouts: Timeouts,
) -> Result<(TlsStream<TcpStream>, ServerKey), Error> {
    let target = format_socket_addr(host, port);
    let tcp = tokio::time::timeout(timeouts.connect, TcpStream::connect(&target))
        .await
        .map_err(|_| Error::Timeout(Stage::Connect))?
        .map_err(|_| Error::Unreachable)?;

    let _ = tcp.set_nodelay(true);
    let sock = SockRef::from(&tcp);
    let keepalive = TcpKeepalive::new()
        .with_time(Duration::from_secs(10))
        .with_interval(Duration::from_secs(5))
        .with_retries(3);
    let _ = sock.set_tcp_keepalive(&keepalive);
    #[cfg(any(target_os = "android", target_os = "linux"))]
    let _ = sock.set_tcp_user_timeout(Some(Duration::from_secs(10)));

    let verifier = Arc::new(PinVerifier::new(pin));
    let cfg = build_client_config(identity, verifier.clone())?;
    let connector = TlsConnector::from(cfg);
    let server_name = server_name_for(host, pin);

    let stream = tokio::time::timeout(timeouts.handshake, connector.connect(server_name, tcp))
        .await
        .map_err(|_| Error::Timeout(Stage::Handshake))?
        .map_err(|err| map_tls_io_error(&err, &verifier))?;

    let server_key = verifier.captured_key().ok_or(Error::Protocol(
        "Server certificate missing after handshake.",
    ))?;
    Ok((stream, server_key))
}

#[cfg(test)]
mod tests {
    use super::format_socket_addr;

    #[test]
    fn formats_ipv4_ipv6_and_scoped_addrs() {
        assert_eq!(
            format_socket_addr("192.168.1.20", 6466),
            "192.168.1.20:6466"
        );
        assert_eq!(
            format_socket_addr("2001:db8::1", 6466),
            "[2001:db8::1]:6466"
        );
        assert_eq!(
            format_socket_addr("[2001:db8::1]", 6466),
            "[2001:db8::1]:6466"
        );
        assert_eq!(format_socket_addr("[fe80::1%3]", 6466), "[fe80::1%3]:6466");
        assert_eq!(
            format_socket_addr("shield.local", 6466),
            "shield.local:6466"
        );
    }
}
