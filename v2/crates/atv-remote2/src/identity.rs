//! Persistent RSA-2048 client identity and SPKI pin + signature verifier.

use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rcgen::{
    CertificateParams, DistinguishedName, DnType, KeyPair, KeyUsagePurpose, PKCS_RSA_SHA256,
};
use rsa::pkcs8::{DecodePrivateKey as _, DecodePublicKey as _, EncodePrivateKey as _, LineEnding};
use rsa::{RsaPrivateKey, RsaPublicKey};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest as _, Sha256};

use crate::Error;

const CLIENT_KEY_FILE: &str = "client-key.pem";
const CLIENT_CERT_FILE: &str = "client-cert.der";

/// SHA-256 of the TV TLS certificate's SubjectPublicKeyInfo (DER bytes).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// Canonical saved identifier (`"r2:<64 lowercase hex>"`).
    pub fn id(&self) -> String {
        format!("r2:{}", hex::encode(self.0))
    }

    /// Short uppercase visual tag (`"AB12·CD34"`).
    pub fn short(&self) -> String {
        format!(
            "{:02X}{:02X}\u{00B7}{:02X}{:02X}",
            self.0[0], self.0[1], self.0[2], self.0[3]
        )
    }

    /// Parse `"r2:<64 hex chars>"` into a [`Fingerprint`].
    pub fn parse_id(s: &str) -> Option<Self> {
        let hex_part = s.strip_prefix("r2:")?;
        if hex_part.len() != 64 {
            return None;
        }
        let decoded = hex::decode(hex_part).ok()?;
        let bytes: [u8; 32] = decoded.try_into().ok()?;
        Some(Self(bytes))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.short())
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.short())
    }
}

/// Verified TV server key captured during a TLS handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerKey {
    pub fingerprint: Fingerprint,
    pub cert_sha256: [u8; 32],
    pub rsa: RsaPublicKey,
}

/// Persistent RSA-2048 client keypair and self-signed certificate presented to TVs.
#[derive(Clone)]
pub struct ClientIdentity {
    cert_der: CertificateDer<'static>,
    pkcs8_der: Vec<u8>,
    public_key: RsaPublicKey,
}

impl fmt::Debug for ClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientIdentity")
            .field("cert_len", &self.cert_der.len())
            .finish_non_exhaustive()
    }
}

impl ClientIdentity {
    /// Load `client-key.pem` and `client-cert.der` from `dir`, or generate and
    /// atomically store a new RSA-2048 identity on first use.
    ///
    /// Key generation is CPU-intensive; callers in async contexts should invoke
    /// this inside `tokio::task::spawn_blocking`.
    pub fn load_or_create(dir: &Path) -> Result<Self, Error> {
        let key_path = dir.join(CLIENT_KEY_FILE);
        let cert_path = dir.join(CLIENT_CERT_FILE);

        if key_path.exists() && cert_path.exists() {
            if let Ok(loaded) = Self::load_existing(&key_path, &cert_path) {
                return Ok(loaded);
            }
        }

        fs::create_dir_all(dir)
            .map_err(|_| Error::Protocol("Could not create remote identity directory."))?;

        let (identity, key_pem) = Self::generate_pair()?;
        atomic_write_file(&key_path, key_pem.as_bytes(), true)?;
        atomic_write_file(&cert_path, identity.cert_der.as_ref(), false)?;
        Ok(identity)
    }

    /// Generate an ephemeral identity in memory (for unit/integration tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn generate_in_memory() -> Result<Self, Error> {
        let (id, _) = Self::generate_pair()?;
        Ok(id)
    }

    pub fn client_cert_der(&self) -> CertificateDer<'static> {
        self.cert_der.clone()
    }

    pub fn client_key_der(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.pkcs8_der.clone()))
    }

    pub fn rsa_public(&self) -> &RsaPublicKey {
        &self.public_key
    }

    fn load_existing(key_path: &Path, cert_path: &Path) -> Result<Self, Error> {
        let pem = fs::read_to_string(key_path)
            .map_err(|_| Error::Protocol("Failed to read stored remote client key."))?;
        let cert_bytes = fs::read(cert_path)
            .map_err(|_| Error::Protocol("Failed to read stored remote client certificate."))?;
        if cert_bytes.is_empty() {
            return Err(Error::Protocol(
                "Stored remote client certificate is empty.",
            ));
        }
        let private_key = RsaPrivateKey::from_pkcs8_pem(&pem)
            .map_err(|_| Error::Protocol("Stored remote client key is invalid."))?;
        let pkcs8 = private_key
            .to_pkcs8_der()
            .map_err(|_| Error::Protocol("Failed to encode client key as PKCS#8."))?;
        let public_key = RsaPublicKey::from(&private_key);
        Ok(Self {
            cert_der: CertificateDer::from(cert_bytes),
            pkcs8_der: pkcs8.as_bytes().to_vec(),
            public_key,
        })
    }

    fn generate_pair() -> Result<(Self, String), Error> {
        let mut rng = rsa::rand_core::OsRng;
        let private_key = RsaPrivateKey::new(&mut rng, 2048)
            .map_err(|_| Error::Protocol("RSA-2048 key generation failed."))?;
        let public_key = RsaPublicKey::from(&private_key);
        let pkcs8_der = private_key
            .to_pkcs8_der()
            .map_err(|_| Error::Protocol("Failed to serialize PKCS#8 DER."))?;
        let pkcs8_pem = private_key
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|_| Error::Protocol("Failed to serialize PKCS#8 PEM."))?;

        let key_pair = KeyPair::from_pkcs8_pem_and_sign_algo(&pkcs8_pem, &PKCS_RSA_SHA256)
            .map_err(|_| Error::Protocol("Failed to initialize rcgen RSA key pair."))?;

        let mut params = CertificateParams::default();
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "atvremote");
        params.distinguished_name = dn;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        // Keep rcgen's wide validity window so skewed TV/phone clocks don't reject the cert.
        let cert = params
            .self_signed(&key_pair)
            .map_err(|_| Error::Protocol("Failed to self-sign client certificate."))?;

        Ok((
            Self {
                cert_der: cert.der().clone(),
                pkcs8_der: pkcs8_der.as_bytes().to_vec(),
                public_key,
            },
            pkcs8_pem.to_string(),
        ))
    }
}

fn atomic_write_file(dest: &Path, bytes: &[u8], secret: bool) -> Result<(), Error> {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let file_name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("identity");
    let tmp: PathBuf = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(unix)]
        if secret {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = secret;
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, dest)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err(Error::Protocol("Failed to write remote identity file."));
    }
    Ok(())
}

/// Pinning mode for server certificate verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    /// Capture the presented SPKI and RSA key (pairing & discovery probes).
    Capture,
    /// Reject any certificate whose SPKI SHA-256 differs from `Fingerprint`.
    Exact(Fingerprint),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PinFailure {
    IdentityChanged {
        expected: Fingerprint,
        actual: Fingerprint,
    },
    UnsupportedKey,
}

#[derive(Debug, Default)]
struct PinOutcome {
    captured: Option<ServerKey>,
    failure: Option<PinFailure>,
}

/// Server certificate verifier enforcing SPKI pinning **and** real TLS 1.2 / 1.3
/// handshake signature verification.
#[derive(Debug)]
pub(crate) struct PinVerifier {
    mode: Pin,
    algs: WebPkiSupportedAlgorithms,
    outcome: Arc<Mutex<PinOutcome>>,
}

impl PinVerifier {
    pub(crate) fn new(mode: Pin) -> Self {
        Self {
            mode,
            algs: rustls::crypto::ring::default_provider().signature_verification_algorithms,
            outcome: Arc::new(Mutex::new(PinOutcome::default())),
        }
    }

    pub(crate) fn captured_key(&self) -> Option<ServerKey> {
        self.outcome
            .lock()
            .expect("pin verifier mutex")
            .captured
            .clone()
    }

    pub(crate) fn take_failure(&self) -> Option<PinFailure> {
        self.outcome
            .lock()
            .expect("pin verifier mutex")
            .failure
            .take()
    }
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let (_, cert) = x509_parser::parse_x509_certificate(end_entity.as_ref()).map_err(|_| {
            rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding)
        })?;

        let spki_der = cert.public_key().raw;
        let Ok(rsa) = RsaPublicKey::from_public_key_der(spki_der) else {
            self.outcome.lock().expect("pin verifier mutex").failure =
                Some(PinFailure::UnsupportedKey);
            return Err(rustls::Error::General(
                "TV presented a non-RSA public key.".into(),
            ));
        };

        let fingerprint = Fingerprint(Sha256::digest(spki_der).into());
        let cert_sha256: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        let server_key = ServerKey {
            fingerprint,
            cert_sha256,
            rsa,
        };

        let mut guard = self.outcome.lock().expect("pin verifier mutex");
        guard.captured = Some(server_key);
        if let Pin::Exact(expected) = self.mode {
            if fingerprint != expected {
                guard.failure = Some(PinFailure::IdentityChanged {
                    expected,
                    actual: fingerprint,
                });
                return Err(rustls::Error::General(
                    "TV SPKI fingerprint does not match saved pin.".into(),
                ));
            }
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::{ClientIdentity, Fingerprint};

    #[test]
    fn fingerprint_formats_and_parses_id() {
        let mut raw = [0u8; 32];
        raw[0] = 0xab;
        raw[1] = 0x12;
        raw[2] = 0xcd;
        raw[3] = 0x34;
        let fp = Fingerprint(raw);
        assert_eq!(fp.short(), "AB12·CD34");
        let id = fp.id();
        assert!(id.starts_with("r2:ab12cd34"));
        assert_eq!(Fingerprint::parse_id(&id), Some(fp));
        assert_eq!(Fingerprint::parse_id("ab12"), None);
        assert_eq!(Fingerprint::parse_id("r2:short"), None);
    }

    #[test]
    fn load_or_create_persists_client_identity_across_calls() {
        let dir = std::env::temp_dir().join(format!(
            "atv_remote2_id_test_{}_{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let first = ClientIdentity::load_or_create(&dir).unwrap();
        let second = ClientIdentity::load_or_create(&dir).unwrap();
        assert_eq!(first.client_cert_der(), second.client_cert_der());
        assert_eq!(first.rsa_public(), second.rsa_public());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
