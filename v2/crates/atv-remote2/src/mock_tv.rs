//! Scriptable mock Android TV server (TLS Polo pairing + Remote v2 control) for tests.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_RSA_SHA256};
use rsa::pkcs8::{DecodePublicKey as _, EncodePrivateKey as _, LineEnding};
use rsa::{RsaPrivateKey, RsaPublicKey};
use rustls::client::danger::HandshakeSignatureValid;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{DigitallySignedStruct, DistinguishedName as RustlsDn, ServerConfig, SignatureScheme};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::frame::{encode_frame, FrameDecoder};
use crate::identity::{ClientIdentity, Fingerprint, ServerKey};
use crate::proto::pairing::{
    ConfigurationAck, Encoding, EncodingType, Options, OuterMessage, PairingRequestAck, PoloStatus,
    RoleType, SecretAck,
};
use crate::proto::remote::{
    RemoteAppInfo, RemoteConfigure, RemoteDeviceInfo, RemoteImeKeyInject, RemoteImeShowRequest,
    RemoteMessage, RemotePingRequest, RemoteSetActive, RemoteSetVolumeLevel, RemoteStart,
    RemoteTextFieldStatus,
};
use crate::proto::{decode_msg, encode_msg};
use crate::secret::rsa_component_bytes;
use crate::KeyDirection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlFault {
    None,
    SwapCert,
    ForgeSignature,
    DropAfterFrames(usize),
    StallPings,
    SlowHandshake(Duration),
    OversizedFrame,
    Garbage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingFault {
    None,
    RejectSecret,
    RefuseStatus(i32),
    DropOnConnect,
}

#[derive(Debug, Clone)]
pub struct MockOptions {
    pub ping_interval: Option<Duration>,
    pub pairing_fault: PairingFault,
    pub control_fault: ControlFault,
    pub require_paired_client: bool,
    pub initial_started: bool,
    pub emit_ime_on_ready: bool,
    pub nonce: [u8; 2],
}

impl Default for MockOptions {
    fn default() -> Self {
        Self {
            ping_interval: Some(Duration::from_millis(50)),
            pairing_fault: PairingFault::None,
            control_fault: ControlFault::None,
            require_paired_client: true,
            initial_started: true,
            emit_ime_on_ready: true,
            nonce: [0x1a, 0x2b],
        }
    }
}

#[derive(Debug, Clone)]
pub enum ServerPush {
    ImeFocus(Option<String>),
    ImeBlur,
    Start(bool),
    Volume { level: u32, max: u32, muted: bool },
    CurrentApp(String),
}

pub struct MockTv {
    pairing_addr: SocketAddr,
    control_addr: SocketAddr,
    server_key: ServerKey,
    shared: Arc<SharedState>,
    code_tx: broadcast::Sender<String>,
    push_tx: broadcast::Sender<ServerPush>,
    stop: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
}

#[derive(Debug)]
struct SharedState {
    opts: Mutex<MockOptions>,
    paired_certs: Mutex<Vec<Vec<u8>>>,
    received_keys: Mutex<Vec<(u32, KeyDirection)>>,
    received_texts: Mutex<Vec<String>>,
    received_links: Mutex<Vec<String>>,
    app_frames: AtomicUsize,
    swap_cert: Mutex<Option<Arc<CertifiedKey>>>,
    forge_cert: Mutex<Option<Arc<CertifiedKey>>>,
    primary_cert: Arc<CertifiedKey>,
}

impl MockTv {
    pub async fn start(opts: MockOptions) -> Self {
        let (cert_der, pkcs8_der, rsa_pub) = generate_server_keypair();
        let (_, spki_cert) = x509_parser::parse_x509_certificate(cert_der.as_ref()).unwrap();
        let spki = spki_cert.public_key().raw;
        let fingerprint = Fingerprint(Sha256::digest(spki).into());
        let cert_sha256: [u8; 32] = Sha256::digest(cert_der.as_ref()).into();
        let server_key = ServerKey {
            fingerprint,
            cert_sha256,
            rsa: rsa_pub,
        };

        let provider = rustls::crypto::ring::default_provider();
        let signing_key = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
                pkcs8_der.clone(),
            )))
            .unwrap();
        let primary_cert = Arc::new(CertifiedKey::new(vec![cert_der.clone()], signing_key));

        let (swap_der, swap_pkcs8, _) = generate_server_keypair();
        let swap_signing = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
                swap_pkcs8.clone(),
            )))
            .unwrap();
        let swap_cert = Arc::new(CertifiedKey::new(vec![swap_der], swap_signing));

        // Forgery: presents the ORIGINAL pinned cert, but signs with swap_pkcs8!
        let forge_signing = provider
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(swap_pkcs8)))
            .unwrap();
        let forge_cert = Arc::new(CertifiedKey::new(vec![cert_der], forge_signing));

        let shared = Arc::new(SharedState {
            opts: Mutex::new(opts),
            paired_certs: Mutex::new(Vec::new()),
            received_keys: Mutex::new(Vec::new()),
            received_texts: Mutex::new(Vec::new()),
            received_links: Mutex::new(Vec::new()),
            app_frames: AtomicUsize::new(0),
            swap_cert: Mutex::new(Some(swap_cert)),
            forge_cert: Mutex::new(Some(forge_cert)),
            primary_cert,
        });

        let pairing_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let control_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let pairing_addr = pairing_listener.local_addr().unwrap();
        let control_addr = control_listener.local_addr().unwrap();

        let (code_tx, _) = broadcast::channel(8);
        let (push_tx, _) = broadcast::channel(32);
        let (stop, stop_rx) = watch::channel(false);

        let t1 = tokio::spawn(run_pairing_accept(
            pairing_listener,
            shared.clone(),
            code_tx.clone(),
            stop_rx.clone(),
        ));
        let t2 = tokio::spawn(run_control_accept(
            control_listener,
            shared.clone(),
            push_tx.clone(),
            stop_rx,
        ));

        Self {
            pairing_addr,
            control_addr,
            server_key,
            shared,
            code_tx,
            push_tx,
            stop,
            tasks: vec![t1, t2],
        }
    }

    pub fn pairing_addr(&self) -> SocketAddr {
        self.pairing_addr
    }

    pub fn pairing_port(&self) -> u16 {
        self.pairing_addr.port()
    }

    pub fn control_addr(&self) -> SocketAddr {
        self.control_addr
    }

    pub fn control_port(&self) -> u16 {
        self.control_addr.port()
    }

    pub fn fingerprint(&self) -> Fingerprint {
        self.server_key.fingerprint
    }

    pub fn server_key(&self) -> &ServerKey {
        &self.server_key
    }

    pub fn pair_client(&self, id: &ClientIdentity) {
        self.shared
            .paired_certs
            .lock()
            .unwrap()
            .push(id.client_cert_der().as_ref().to_vec());
    }

    pub fn subscribe_code(&self) -> broadcast::Receiver<String> {
        self.code_tx.subscribe()
    }

    pub fn push(&self, event: ServerPush) {
        let _ = self.push_tx.send(event);
    }

    pub fn set_control_fault(&self, fault: ControlFault) {
        self.shared.opts.lock().unwrap().control_fault = fault;
    }

    pub fn set_pairing_fault(&self, fault: PairingFault) {
        self.shared.opts.lock().unwrap().pairing_fault = fault;
    }

    pub fn received_keys(&self) -> Vec<(u32, KeyDirection)> {
        self.shared.received_keys.lock().unwrap().clone()
    }

    pub fn received_texts(&self) -> Vec<String> {
        self.shared.received_texts.lock().unwrap().clone()
    }

    pub fn received_links(&self) -> Vec<String> {
        self.shared.received_links.lock().unwrap().clone()
    }

    pub fn received_app_frames(&self) -> usize {
        self.shared.app_frames.load(Ordering::SeqCst)
    }

    pub async fn shutdown(mut self) {
        let _ = self.stop.send(true);
        for task in self.tasks.drain(..) {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for MockTv {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn generate_server_keypair() -> (CertificateDer<'static>, Vec<u8>, RsaPublicKey) {
    let mut rng = rsa::rand_core::OsRng;
    let priv_key = RsaPrivateKey::new(&mut rng, 2048).unwrap();
    let pub_key = RsaPublicKey::from(&priv_key);
    let pkcs8_der = priv_key.to_pkcs8_der().unwrap().as_bytes().to_vec();
    let pkcs8_pem = priv_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let kp = KeyPair::from_pkcs8_pem_and_sign_algo(&pkcs8_pem, &PKCS_RSA_SHA256).unwrap();
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, "androidtv-mock");
    params.distinguished_name = dn;
    let cert = params.self_signed(&kp).unwrap();
    (cert.der().clone(), pkcs8_der, pub_key)
}

#[derive(Debug)]
struct MockCertResolver {
    shared: Arc<SharedState>,
    control: bool,
}

impl ResolvesServerCert for MockCertResolver {
    fn resolve(&self, _client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        if self.control {
            let fault = self.shared.opts.lock().unwrap().control_fault.clone();
            match fault {
                ControlFault::SwapCert => return self.shared.swap_cert.lock().unwrap().clone(),
                ControlFault::ForgeSignature => {
                    return self.shared.forge_cert.lock().unwrap().clone()
                }
                _ => {}
            }
        }
        Some(self.shared.primary_cert.clone())
    }
}

#[derive(Debug)]
struct MockClientVerifier {
    shared: Arc<SharedState>,
    enforce_paired: bool,
}

impl ClientCertVerifier for MockClientVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[RustlsDn] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        if self.enforce_paired && self.shared.opts.lock().unwrap().require_paired_client {
            let paired = self.shared.paired_certs.lock().unwrap();
            if !paired.iter().any(|c| c.as_slice() == end_entity.as_ref()) {
                return Err(rustls::Error::General(
                    "client certificate is not paired".into(),
                ));
            }
        }
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algs = rustls::crypto::ring::default_provider().signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, cert, dss, &algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algs = rustls::crypto::ring::default_provider().signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, cert, dss, &algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn build_server_acceptor(shared: Arc<SharedState>, control: bool) -> TlsAcceptor {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(Arc::new(MockClientVerifier {
            shared: shared.clone(),
            enforce_paired: control,
        }))
        .with_cert_resolver(Arc::new(MockCertResolver { shared, control }));
    cfg.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
    TlsAcceptor::from(Arc::new(cfg))
}

async fn run_pairing_accept(
    listener: TcpListener,
    shared: Arc<SharedState>,
    code_tx: broadcast::Sender<String>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            res = listener.accept() => {
                let Ok((tcp, _)) = res else { break };
                let shared = shared.clone();
                let code_tx = code_tx.clone();
                tokio::spawn(async move {
                    let _ = handle_pairing_conn(tcp, shared, code_tx).await;
                });
            }
        }
    }
}

async fn handle_pairing_conn(
    mut tcp: TcpStream,
    shared: Arc<SharedState>,
    code_tx: broadcast::Sender<String>,
) -> Result<(), ()> {
    let fault = shared.opts.lock().unwrap().pairing_fault.clone();
    if matches!(fault, PairingFault::DropOnConnect) {
        let _ = tcp.shutdown().await;
        return Ok(());
    }

    let acceptor = build_server_acceptor(shared.clone(), false);
    let mut tls = acceptor.accept(tcp).await.map_err(|_| ())?;
    let client_cert_der = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .map(|c| c.as_ref().to_vec())
        .ok_or(())?;

    let (_, parsed_client) =
        x509_parser::parse_x509_certificate(&client_cert_der).map_err(|_| ())?;
    let client_rsa =
        RsaPublicKey::from_public_key_der(parsed_client.public_key().raw).map_err(|_| ())?;
    let (_, parsed_server) =
        x509_parser::parse_x509_certificate(shared.primary_cert.cert[0].as_ref())
            .map_err(|_| ())?;
    let server_rsa =
        RsaPublicKey::from_public_key_der(parsed_server.public_key().raw).map_err(|_| ())?;

    let nonce = shared.opts.lock().unwrap().nonce;
    let expected_digest = compute_polo_digest(&client_rsa, &server_rsa, nonce);
    let code_str = format!("{:02X}{:02X}{:02X}", expected_digest[0], nonce[0], nonce[1]);

    let mut decoder = FrameDecoder::new();
    let mut buf = [0u8; 4096];

    loop {
        while let Some(payload) = decoder.next_frame().map_err(|_| ())? {
            let msg = decode_msg::<OuterMessage>(&payload).map_err(|_| ())?;
            if msg.pairing_request.is_some() {
                let reply = OuterMessage {
                    protocol_version: Some(2),
                    status: Some(PoloStatus::Ok as i32),
                    pairing_request_ack: Some(PairingRequestAck {
                        server_name: Some("Mock TV".to_string()),
                    }),
                    ..OuterMessage::default()
                };
                write_outer(&mut tls, &reply).await?;
            } else if msg.options.is_some() {
                let reply = OuterMessage {
                    protocol_version: Some(2),
                    status: Some(PoloStatus::Ok as i32),
                    options: Some(Options {
                        input_encodings: vec![],
                        output_encodings: vec![Encoding {
                            encoding_type: Some(EncodingType::Hexadecimal as i32),
                            symbol_length: Some(6),
                        }],
                        preferred_role: Some(RoleType::Output as i32),
                    }),
                    ..OuterMessage::default()
                };
                write_outer(&mut tls, &reply).await?;
            } else if msg.configuration.is_some() {
                let reply = OuterMessage {
                    protocol_version: Some(2),
                    status: Some(PoloStatus::Ok as i32),
                    configuration_ack: Some(ConfigurationAck {}),
                    ..OuterMessage::default()
                };
                write_outer(&mut tls, &reply).await?;
                let _ = code_tx.send(code_str.clone());
            } else if let Some(sec) = msg.secret {
                let fault = shared.opts.lock().unwrap().pairing_fault.clone();
                let provided = sec.secret.unwrap_or_default();
                let bad_status = match fault {
                    PairingFault::RejectSecret => Some(PoloStatus::BadSecret as i32),
                    PairingFault::RefuseStatus(s) => Some(s),
                    _ if provided.as_slice() != expected_digest.as_slice() => {
                        Some(PoloStatus::BadSecret as i32)
                    }
                    _ => None,
                };
                if let Some(status) = bad_status {
                    let reply = OuterMessage {
                        protocol_version: Some(2),
                        status: Some(status),
                        ..OuterMessage::default()
                    };
                    let _ = write_outer(&mut tls, &reply).await;
                    return Ok(());
                }
                shared
                    .paired_certs
                    .lock()
                    .unwrap()
                    .push(client_cert_der.clone());
                let reply = OuterMessage {
                    protocol_version: Some(2),
                    status: Some(PoloStatus::Ok as i32),
                    secret_ack: Some(SecretAck {
                        secret: Some(provided),
                    }),
                    ..OuterMessage::default()
                };
                write_outer(&mut tls, &reply).await?;
                return Ok(());
            }
        }
        let n = tls.read(&mut buf).await.map_err(|_| ())?;
        if n == 0 {
            return Ok(());
        }
        decoder.push(&buf[..n]);
    }
}

fn compute_polo_digest(client: &RsaPublicKey, server: &RsaPublicKey, nonce: [u8; 2]) -> [u8; 32] {
    use rsa::traits::PublicKeyParts as _;
    let mut hasher = Sha256::new();
    hasher.update(rsa_component_bytes(&client.n().to_bytes_be()));
    hasher.update(rsa_component_bytes(&client.e().to_bytes_be()));
    hasher.update(rsa_component_bytes(&server.n().to_bytes_be()));
    hasher.update(rsa_component_bytes(&server.e().to_bytes_be()));
    hasher.update(nonce);
    hasher.finalize().into()
}

async fn write_outer<S: tokio::io::AsyncWrite + Unpin>(
    stream: &mut S,
    msg: &OuterMessage,
) -> Result<(), ()> {
    let payload = encode_msg(msg).map_err(|_| ())?;
    let frame = encode_frame(&payload).map_err(|_| ())?;
    stream.write_all(&frame).await.map_err(|_| ())?;
    stream.flush().await.map_err(|_| ())
}

async fn write_remote<S: tokio::io::AsyncWrite + Unpin>(
    stream: &mut S,
    msg: &RemoteMessage,
) -> Result<(), ()> {
    let payload = encode_msg(msg).map_err(|_| ())?;
    let frame = encode_frame(&payload).map_err(|_| ())?;
    stream.write_all(&frame).await.map_err(|_| ())?;
    stream.flush().await.map_err(|_| ())
}

async fn run_control_accept(
    listener: TcpListener,
    shared: Arc<SharedState>,
    push_tx: broadcast::Sender<ServerPush>,
    mut stop: watch::Receiver<bool>,
) {
    let acceptor = build_server_acceptor(shared.clone(), true);
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            res = listener.accept() => {
                let Ok((tcp, _)) = res else { break };
                let shared = shared.clone();
                let acceptor = acceptor.clone();
                let push_rx = push_tx.subscribe();
                tokio::spawn(async move {
                    let _ = handle_control_conn(tcp, acceptor, shared, push_rx).await;
                });
            }
        }
    }
}

async fn handle_control_conn(
    tcp: TcpStream,
    acceptor: TlsAcceptor,
    shared: Arc<SharedState>,
    mut push_rx: broadcast::Receiver<ServerPush>,
) -> Result<(), ()> {
    let opts = shared.opts.lock().unwrap().clone();
    if let ControlFault::SlowHandshake(delay) = opts.control_fault {
        tokio::time::sleep(delay).await;
    }

    let mut tls = acceptor.accept(tcp).await.map_err(|_| ())?;

    match opts.control_fault {
        ControlFault::Garbage => {
            let _ = tls
                .write_all(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00])
                .await;
            return Ok(());
        }
        ControlFault::OversizedFrame => {
            // Length 70_000 varint = [0x90, 0xa2, 0x04]
            let _ = tls.write_all(&[0x90, 0xa2, 0x04]).await;
            return Ok(());
        }
        _ => {}
    }

    write_remote(
        &mut tls,
        &RemoteMessage {
            remote_configure: Some(RemoteConfigure {
                code1: Some(615),
                device_info: Some(RemoteDeviceInfo {
                    model: Some("Mock Shield TV".to_string()),
                    vendor: Some("NVIDIA".to_string()),
                    unknown1: Some(1),
                    unknown2: Some("1".to_string()),
                    package_name: Some("com.google.android.tv.remote.service".to_string()),
                    app_version: Some("1.0".to_string()),
                }),
            }),
            ..RemoteMessage::default()
        },
    )
    .await?;

    let mut decoder = FrameDecoder::new();
    let mut buf = [0u8; 4096];
    let mut ready = false;
    let mut seen_frames = 0usize;
    let mut ping_seq = 1i32;

    let ping_dur = opts.ping_interval.unwrap_or(Duration::from_secs(3600));
    let mut ping_tick = tokio::time::interval(ping_dur);
    ping_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        while let Some(payload) = decoder.next_frame().map_err(|_| ())? {
            shared.app_frames.fetch_add(1, Ordering::SeqCst);
            seen_frames += 1;
            let fault_now = shared.opts.lock().unwrap().control_fault.clone();
            if let ControlFault::DropAfterFrames(limit) = fault_now {
                if seen_frames >= limit {
                    let _ = tls.shutdown().await;
                    return Ok(());
                }
            }
            let msg = decode_msg::<RemoteMessage>(&payload).map_err(|_| ())?;
            if msg.remote_configure.is_some() && !ready {
                write_remote(
                    &mut tls,
                    &RemoteMessage {
                        remote_set_active: Some(RemoteSetActive { active: Some(615) }),
                        ..RemoteMessage::default()
                    },
                )
                .await?;
            } else if msg.remote_set_active.is_some() && !ready {
                ready = true;
                write_remote(
                    &mut tls,
                    &RemoteMessage {
                        remote_start: Some(RemoteStart {
                            started: Some(opts.initial_started),
                        }),
                        ..RemoteMessage::default()
                    },
                )
                .await?;
                write_remote(
                    &mut tls,
                    &RemoteMessage {
                        remote_set_volume_level: Some(RemoteSetVolumeLevel {
                            volume_max: Some(100),
                            volume_level: Some(35),
                            volume_muted: Some(false),
                            ..RemoteSetVolumeLevel::default()
                        }),
                        ..RemoteMessage::default()
                    },
                )
                .await?;
                if opts.emit_ime_on_ready {
                    write_remote(
                        &mut tls,
                        &RemoteMessage {
                            remote_ime_show_request: Some(RemoteImeShowRequest {
                                remote_text_field_status: Some(RemoteTextFieldStatus {
                                    counter_field: Some(1),
                                    value: Some(String::new()),
                                    start: Some(0),
                                    end: Some(0),
                                    int5: None,
                                    label: Some("Search".to_string()),
                                }),
                            }),
                            ..RemoteMessage::default()
                        },
                    )
                    .await?;
                }
            } else if let Some(key) = msg.remote_key_inject {
                let code = key.key_code.unwrap_or_default() as u32;
                let dir = match key.direction {
                    Some(1) => KeyDirection::Down,
                    Some(2) => KeyDirection::Up,
                    _ => KeyDirection::Short,
                };
                shared.received_keys.lock().unwrap().push((code, dir));
            } else if let Some(ime) = msg.remote_ime_batch_edit {
                if let Some(val) = ime
                    .edit_info
                    .into_iter()
                    .filter_map(|i| i.text_field_status.and_then(|s| s.value))
                    .next_back()
                {
                    shared.received_texts.lock().unwrap().push(val);
                }
            } else if let Some(link) = msg.remote_app_link_launch_request {
                if let Some(u) = link.app_link {
                    shared.received_links.lock().unwrap().push(u);
                }
            }
        }

        tokio::select! {
            read_res = tls.read(&mut buf) => {
                match read_res {
                    Ok(0) | Err(_) => return Ok(()),
                    Ok(n) => decoder.push(&buf[..n]),
                }
            }
            push = push_rx.recv() => {
                if let Ok(ev) = push {
                    let msg = match ev {
                        ServerPush::ImeFocus(label) => RemoteMessage {
                            remote_ime_show_request: Some(RemoteImeShowRequest {
                                remote_text_field_status: Some(RemoteTextFieldStatus {
                                    counter_field: Some(2),
                                    value: Some(String::new()),
                                    start: Some(0),
                                    end: Some(0),
                                    int5: None,
                                    label,
                                }),
                            }),
                            ..RemoteMessage::default()
                        },
                        ServerPush::ImeBlur => RemoteMessage {
                            remote_ime_show_request: Some(RemoteImeShowRequest {
                                remote_text_field_status: None,
                            }),
                            ..RemoteMessage::default()
                        },
                        ServerPush::Start(started) => RemoteMessage {
                            remote_start: Some(RemoteStart { started: Some(started) }),
                            ..RemoteMessage::default()
                        },
                        ServerPush::Volume { level, max, muted } => RemoteMessage {
                            remote_set_volume_level: Some(RemoteSetVolumeLevel {
                                volume_level: Some(level),
                                volume_max: Some(max),
                                volume_muted: Some(muted),
                                ..RemoteSetVolumeLevel::default()
                            }),
                            ..RemoteMessage::default()
                        },
                        ServerPush::CurrentApp(pkg) => RemoteMessage {
                            remote_ime_key_inject: Some(RemoteImeKeyInject {
                                app_info: Some(RemoteAppInfo { app_package: Some(pkg) }),
                                text_field_status: None,
                            }),
                            ..RemoteMessage::default()
                        },
                    };
                    let _ = write_remote(&mut tls, &msg).await;
                }
            }
            _ = ping_tick.tick() => {
                let stall = opts.ping_interval.is_none()
                    || matches!(shared.opts.lock().unwrap().control_fault, ControlFault::StallPings);
                if ready && !stall {
                    let _ = write_remote(
                        &mut tls,
                        &RemoteMessage {
                            remote_ping_request: Some(RemotePingRequest {
                                val1: Some(ping_seq),
                                val2: Some(0),
                            }),
                            ..RemoteMessage::default()
                        },
                    )
                    .await;
                    ping_seq = ping_seq.wrapping_add(1);
                }
            }
        }
    }
}
