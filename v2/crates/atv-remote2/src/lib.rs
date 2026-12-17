//! Clean-room Android TV Remote Protocol v2 (control + Polo pairing).
//!
//! Pure layers (`frame`, `proto`, `secret`, `machine`) contain no disk, clock,
//! or network I/O. TLS identity management, pinning, async sessions, and probes
//! live in `identity`, `net`, `pairing`, `session`, and `probe`.

pub mod frame;
pub mod identity;
pub mod machine;
pub mod net;
pub mod pairing;
pub mod probe;
pub mod proto;
pub mod secret;
pub mod session;

#[cfg(any(test, feature = "test-support"))]
pub mod mock_tv;

pub use identity::{ClientIdentity, Fingerprint, ServerKey};
pub use net::Timeouts;
pub use pairing::PairingSession;
pub use probe::{probe, probe_blocking};
pub use secret::PairingCode;
pub use session::RemoteSession;

use std::fmt;

/// Direction of a remote key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyDirection {
    Short,
    Down,
    Up,
}

/// Power state reported by the TV over `RemoteStart`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    On,
    Standby,
    Unknown,
}

/// TV volume status reported over `RemoteSetVolumeLevel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub level: u32,
    pub max: u32,
    pub muted: bool,
}

/// Currently focused IME text field reported by the TV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextField {
    pub label: Option<String>,
}

/// Device metadata reported by the TV in `RemoteConfigure`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TvDeviceInfo {
    pub model: Option<String>,
    pub vendor: Option<String>,
}

/// Client device metadata sent to the TV in `RemoteConfigure`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub model: String,
    pub vendor: String,
    pub package_name: String,
    pub app_version: String,
}

impl Default for DeviceInfo {
    fn default() -> Self {
        Self {
            model: "ATV Optimizer".to_string(),
            vendor: "ATV Optimizer".to_string(),
            package_name: "com.atvoptimizer.mobile".to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

/// Observable live state of a `RemoteSession`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TvState {
    pub ready: bool,
    pub power: Power,
    pub volume: Option<Volume>,
    pub text_field: Option<TextField>,
    pub current_app: Option<String>,
    pub device: Option<TvDeviceInfo>,
    pub closed: Option<CloseReason>,
}

impl Default for TvState {
    fn default() -> Self {
        Self {
            ready: false,
            power: Power::Unknown,
            volume: None,
            text_field: None,
            current_app: None,
            device: None,
            closed: None,
        }
    }
}

/// Why a control session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    ClosedByClient,
    ClosedByPeer,
    PingTimeout,
    Io,
    Protocol(&'static str),
}

/// Protocol phase used to attribute timeouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Connect,
    Handshake,
    Pairing,
    CodeWait,
    Control,
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Stage::Connect => "connect",
            Stage::Handshake => "handshake",
            Stage::Pairing => "pairing",
            Stage::CodeWait => "code wait",
            Stage::Control => "control",
        })
    }
}

/// Errors produced by Android TV Remote v2 pairing, control, and probing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("The TV could not be reached.")]
    Unreachable,
    #[error("Timed out during {0}.")]
    Timeout(Stage),
    #[error("The TV rejected this phone's remote certificate.")]
    TlsRefused,
    #[error("The TV's remote identity changed (expected {expected}, got {actual}).")]
    IdentityChanged {
        expected: Fingerprint,
        actual: Fingerprint,
    },
    #[error("The pairing code does not match.")]
    BadCode,
    #[error("The TV rejected the pairing code.")]
    CodeRejected,
    #[error("The TV refused pairing (status {0}).")]
    PairingRefused(u32),
    #[error("The TV does not present an RSA certificate.")]
    UnsupportedKey,
    #[error("No text field is active on the TV.")]
    NoTextField,
    #[error("The remote session is not ready yet.")]
    NotReady,
    #[error("A protocol frame exceeded the 64 KiB limit.")]
    FrameTooLarge,
    #[error("Protocol error: {0}")]
    Protocol(&'static str),
    #[error("Invalid remote input: {0}")]
    InvalidInput(&'static str),
    #[error("Remote session closed ({0:?}).")]
    Closed(CloseReason),
}
