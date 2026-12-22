//! State, identity, persistent pin store, and lifecycle management for Remote v2.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use atv_remote2::{
    ClientIdentity, CloseReason, Error as R2Error, Fingerprint, PairingSession, Power,
    RemoteSession, ServerKey, TvState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, OnceCell};
use tokio::task::JoinHandle;

pub const STORE_SCHEMA_VERSION: u32 = 1;
pub const MAX_SAVED_TVS: usize = 16;
pub const PAIRING_TTL: Duration = Duration::from_secs(180);
const EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100);

pub mod codes {
    pub const UNREACHABLE: &str = "UNREACHABLE";
    pub const TIMEOUT: &str = "TIMEOUT";
    pub const NOT_PAIRED: &str = "NOT_PAIRED";
    pub const IDENTITY_CHANGED: &str = "IDENTITY_CHANGED";
    pub const BAD_CODE: &str = "BAD_CODE";
    pub const CODE_REJECTED: &str = "CODE_REJECTED";
    pub const PAIRING_CLOSED: &str = "PAIRING_CLOSED";
    pub const UNSUPPORTED_TV: &str = "UNSUPPORTED_TV";
    pub const NO_TEXT_FIELD: &str = "NO_TEXT_FIELD";
    pub const NOT_READY: &str = "NOT_READY";
    pub const STALE: &str = "STALE";
    pub const LOST: &str = "LOST";
}

/// Format every backend Remote v2 error so ADB's `isConnectionLostError` regex
/// (`/Connection to the TV was lost/i`, `/Not connected to a device\./i`)
/// can never misclassify a Remote v2 failure as an ADB disconnect.
pub fn remote2_err(code: &str, copy: &str) -> String {
    format!("REMOTE2_{code}: {copy}")
}

pub fn map_remote2_error(err: &R2Error) -> (&'static str, String) {
    match err {
        R2Error::Unreachable => (
            codes::UNREACHABLE,
            "Could not reach that TV on the network.".to_string(),
        ),
        R2Error::Timeout(_) => (
            codes::TIMEOUT,
            "The TV took too long to answer the remote.".to_string(),
        ),
        R2Error::TlsRefused => (
            codes::NOT_PAIRED,
            "This phone isn't paired as a remote for that TV yet.".to_string(),
        ),
        R2Error::IdentityChanged { .. } => (
            codes::IDENTITY_CHANGED,
            "A different TV answered at this address. Nothing was sent.".to_string(),
        ),
        R2Error::BadCode => (
            codes::BAD_CODE,
            "That doesn't match the code on the TV.".to_string(),
        ),
        R2Error::CodeRejected => (
            codes::CODE_REJECTED,
            "The TV ended pairing because that code wasn't accepted.".to_string(),
        ),
        R2Error::PairingRefused(_) => (
            codes::PAIRING_CLOSED,
            "The TV ended pairing. Start again.".to_string(),
        ),
        R2Error::UnsupportedKey => (
            codes::UNSUPPORTED_TV,
            "This TV doesn't offer a compatible remote key.".to_string(),
        ),
        R2Error::NoTextField => (
            codes::NO_TEXT_FIELD,
            "Select a text field on the TV first.".to_string(),
        ),
        R2Error::NotReady => (
            codes::NOT_READY,
            "Remote control isn't ready yet.".to_string(),
        ),
        R2Error::FrameTooLarge | R2Error::Protocol(_) => (
            codes::LOST,
            "The TV stopped answering with a valid remote frame.".to_string(),
        ),
        R2Error::InvalidInput(msg) => (codes::NOT_READY, (*msg).to_string()),
        R2Error::Closed(_) => (
            codes::LOST,
            "The TV stopped answering the remote.".to_string(),
        ),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2Identity {
    pub id: String,
    pub short: String,
}

impl From<&Fingerprint> for Remote2Identity {
    fn from(fp: &Fingerprint) -> Self {
        Self {
            id: fp.id(),
            short: fp.short(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2DiscoveredTv {
    pub advertised_name: Option<String>,
    pub host: String,
    pub port: u16,
    pub identity: Option<Remote2Identity>,
    pub saved_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2Discovery {
    pub tvs: Vec<Remote2DiscoveredTv>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2AdbLink {
    pub hardware_id: String,
    pub verified_at: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2SavedTv {
    pub id: String,
    pub short: String,
    pub name: String,
    pub last_host: String,
    pub last_port: u16,
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub paired_at: String,
    pub last_used: String,
    pub adb_link: Option<Remote2AdbLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2PairStart {
    pub pairing_id: String,
    pub identity: Remote2Identity,
    pub already_saved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2Volume {
    pub level: u32,
    pub max: u32,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2TextField {
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2Status {
    pub tv_id: Option<String>,
    pub generation: u64,
    pub liveness: String,
    pub power: String,
    pub volume: Option<Remote2Volume>,
    pub text_field: Option<Remote2TextField>,
    pub current_app: Option<String>,
    pub last_error: Option<String>,
}

impl Remote2Status {
    pub fn idle() -> Self {
        Self {
            tv_id: None,
            generation: 0,
            liveness: "idle".to_string(),
            power: "unknown".to_string(),
            volume: None,
            text_field: None,
            current_app: None,
            last_error: None,
        }
    }

    pub fn from_tv_state(
        tv_id: String,
        generation: u64,
        tv: &TvState,
        last_error: Option<String>,
    ) -> Self {
        let liveness = if tv.closed.is_some() {
            "lost"
        } else if tv.ready {
            "live"
        } else {
            "connecting"
        };
        let power = match tv.power {
            Power::On => "on",
            Power::Standby => "standby",
            Power::Unknown => "unknown",
        };
        Self {
            tv_id: Some(tv_id),
            generation,
            liveness: liveness.to_string(),
            power: power.to_string(),
            volume: tv.volume.map(|v| Remote2Volume {
                level: v.level,
                max: v.max,
                muted: v.muted,
            }),
            text_field: tv.text_field.as_ref().map(|tf| Remote2TextField {
                label: tf.label.clone(),
            }),
            current_app: tv.current_app.clone(),
            last_error,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2ConnectResult {
    pub ok: bool,
    pub code: Option<String>,
    pub message: String,
    pub tv: Option<Remote2SavedTv>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2SendResult {
    pub ok: bool,
    pub message: String,
    pub transport: &'static str,
    pub delivered: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Remote2LinkResult {
    pub linked: bool,
    pub reason: &'static str,
    pub tv: Option<Remote2SavedTv>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct SavedStoreFile {
    schema_version: u32,
    tvs: Vec<Remote2SavedTv>,
}

pub struct SavedStore {
    path: PathBuf,
    tvs: Vec<Remote2SavedTv>,
}

impl SavedStore {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let tvs = match std::fs::read_to_string(&path) {
            Ok(raw) => parse_store_json(&raw)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("read saved remotes: {e}")),
        };
        Ok(Self { path, tvs })
    }

    pub fn list(&self) -> Vec<Remote2SavedTv> {
        let mut copy = self.tvs.clone();
        copy.sort_by(|a, b| b.last_used.cmp(&a.last_used));
        copy
    }

    pub fn get(&self, id: &str) -> Option<Remote2SavedTv> {
        self.tvs.iter().find(|t| t.id == id).cloned()
    }

    pub fn upsert_paired(
        &mut self,
        key: &ServerKey,
        host: &str,
        port: u16,
        name: Option<String>,
        now_iso: String,
    ) -> Result<Remote2SavedTv, String> {
        let id = key.fingerprint.id();
        let short = key.fingerprint.short();
        let clean_name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());

        if let Some(existing) = self.tvs.iter_mut().find(|t| t.id == id) {
            if let Some(next_name) = clean_name {
                existing.name = next_name;
            }
            existing.last_host = host.to_string();
            existing.last_port = port;
            existing.last_used = now_iso;
            let saved = existing.clone();
            self.persist()?;
            return Ok(saved);
        }

        let created = Remote2SavedTv {
            id,
            short: short.clone(),
            name: clean_name.unwrap_or_else(|| format!("Android TV ({short})")),
            last_host: host.to_string(),
            last_port: port,
            model: None,
            vendor: None,
            paired_at: now_iso.clone(),
            last_used: now_iso,
            adb_link: None,
        };
        self.tvs.push(created.clone());
        self.trim_cap();
        self.persist()?;
        Ok(created)
    }

    pub fn update_connection(
        &mut self,
        id: &str,
        host: &str,
        port: u16,
        model: Option<String>,
        vendor: Option<String>,
        now_iso: String,
    ) -> Result<Option<Remote2SavedTv>, String> {
        let Some(existing) = self.tvs.iter_mut().find(|t| t.id == id) else {
            return Ok(None);
        };
        existing.last_host = host.to_string();
        existing.last_port = port;
        if model.is_some() {
            existing.model = model;
        }
        if vendor.is_some() {
            existing.vendor = vendor;
        }
        existing.last_used = now_iso;
        let updated = existing.clone();
        self.persist()?;
        Ok(Some(updated))
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<Remote2SavedTv, String> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err(remote2_err(
                codes::NOT_READY,
                "Please enter a non-empty TV name.",
            ));
        }
        let Some(existing) = self.tvs.iter_mut().find(|t| t.id == id) else {
            return Err(remote2_err(
                codes::NOT_PAIRED,
                "That saved remote TV was removed.",
            ));
        };
        existing.name = clean.to_string();
        let updated = existing.clone();
        self.persist()?;
        Ok(updated)
    }

    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        let before = self.tvs.len();
        self.tvs.retain(|t| t.id != id);
        if self.tvs.len() != before {
            self.persist()?;
        }
        Ok(())
    }

    pub fn set_adb_link(
        &mut self,
        id: &str,
        link: Option<Remote2AdbLink>,
    ) -> Result<Option<Remote2SavedTv>, String> {
        if !self.tvs.iter().any(|t| t.id == id) {
            return Ok(None);
        }
        // A TV has one Remote key at a time, so an older pairing of the same TV loses its link.
        if let Some(link) = &link {
            for other in self.tvs.iter_mut().filter(|t| t.id != id) {
                if other
                    .adb_link
                    .as_ref()
                    .is_some_and(|l| l.hardware_id == link.hardware_id)
                {
                    other.adb_link = None;
                }
            }
        }
        let Some(existing) = self.tvs.iter_mut().find(|t| t.id == id) else {
            return Ok(None);
        };
        existing.adb_link = link;
        let updated = existing.clone();
        self.persist()?;
        Ok(Some(updated))
    }

    fn trim_cap(&mut self) {
        if self.tvs.len() <= MAX_SAVED_TVS {
            return;
        }
        self.tvs.sort_by(|a, b| b.last_used.cmp(&a.last_used));
        self.tvs.truncate(MAX_SAVED_TVS);
    }

    fn persist(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create remote2 dir: {e}"))?;
        }
        let payload = SavedStoreFile {
            schema_version: STORE_SCHEMA_VERSION,
            tvs: self.tvs.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&payload)
            .map_err(|e| format!("serialize remote2 store: {e}"))?;
        crate::write_replacing(&self.path, &bytes).map_err(|e| format!("write remote2 store: {e}"))
    }
}

fn parse_store_json(raw: &str) -> Result<Vec<Remote2SavedTv>, String> {
    let parsed: SavedStoreFile =
        serde_json::from_str(raw).map_err(|e| format!("invalid remote2 store json: {e}"))?;
    if parsed.schema_version == 0 || parsed.schema_version > STORE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported remote2 store schema version {}",
            parsed.schema_version
        ));
    }
    Ok(parsed.tvs)
}

pub struct PendingPairing {
    pub seq: u64,
    pub host: String,
    pub pairing_port: u16,
    pub advertised_name: Option<String>,
    pub session: PairingSession,
    pub started_at: Instant,
}

#[derive(Default)]
struct PairingSlots {
    latest_seq: u64,
    sessions: HashMap<String, PendingPairing>,
}

pub struct ActiveRemote {
    pub tv_id: String,
    pub generation: u64,
    pub session: Option<Arc<RemoteSession>>,
    pub forwarder: Option<JoinHandle<()>>,
    pub status: Remote2Status,
}

#[derive(Default)]
pub(crate) struct ActiveSlot {
    /// Minimum generation allowed for future connects; preserved across `disconnect`
    /// so an older in-flight connect cannot reopen a disconnected session.
    min_generation: u64,
    active: Option<ActiveRemote>,
}

pub struct Remote2Manager {
    dir: PathBuf,
    identity: OnceCell<Arc<ClientIdentity>>,
    store: Arc<Mutex<SavedStore>>,
    pairings: Mutex<PairingSlots>,
    pub(crate) active: Arc<Mutex<ActiveSlot>>,
}

impl Remote2Manager {
    pub fn new(data_dir: PathBuf) -> Self {
        let dir = data_dir.join("remote2");
        let store_path = dir.join("tvs.json");
        let store = match SavedStore::load(store_path.clone()) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(error = %e, "failed loading remote2 tvs store; starting empty");
                SavedStore {
                    path: store_path,
                    tvs: Vec::new(),
                }
            }
        };
        Self {
            dir,
            identity: OnceCell::new(),
            store: Arc::new(Mutex::new(store)),
            pairings: Mutex::new(PairingSlots::default()),
            active: Arc::new(Mutex::new(ActiveSlot::default())),
        }
    }

    pub async fn identity(&self) -> Result<Arc<ClientIdentity>, String> {
        self.identity
            .get_or_try_init(|| async {
                let dir = self.dir.clone();
                tokio::task::spawn_blocking(move || ClientIdentity::load_or_create(&dir))
                    .await
                    .map_err(|e| remote2_err(codes::LOST, &format!("Identity task failed: {e}")))?
                    .map(Arc::new)
                    .map_err(|e| remote2_err(codes::LOST, &e.to_string()))
            })
            .await
            .map(Arc::clone)
    }

    pub async fn list_saved(&self) -> Vec<Remote2SavedTv> {
        self.store.lock().await.list()
    }

    pub async fn get_saved(&self, id: &str) -> Option<Remote2SavedTv> {
        self.store.lock().await.get(id)
    }

    pub fn store(&self) -> &Arc<Mutex<SavedStore>> {
        &self.store
    }

    pub async fn begin_pairing(&self) -> (u64, String) {
        let mut slots = self.pairings.lock().await;
        slots.latest_seq += 1;
        slots.sessions.clear();
        let seq = slots.latest_seq;
        (seq, format!("pair-{seq}"))
    }

    pub async fn install_pairing(
        &self,
        seq: u64,
        pairing_id: String,
        pending: PendingPairing,
    ) -> bool {
        let mut slots = self.pairings.lock().await;
        if slots.latest_seq != seq {
            return false;
        }
        slots.sessions.clear();
        slots.sessions.insert(pairing_id, pending);
        true
    }

    pub async fn take_pairing(&self, pairing_id: &str) -> Result<PendingPairing, String> {
        let mut slots = self.pairings.lock().await;
        let now = Instant::now();
        slots
            .sessions
            .retain(|_, v| now.saturating_duration_since(v.started_at) < PAIRING_TTL);
        slots
            .sessions
            .remove(pairing_id)
            .ok_or_else(|| remote2_err(codes::PAIRING_CLOSED, "Pairing timed out. Start again."))
    }

    pub async fn put_back_pairing_if_empty(&self, pairing_id: String, pending: PendingPairing) {
        let mut slots = self.pairings.lock().await;
        if slots.latest_seq == pending.seq
            && slots.sessions.is_empty()
            && Instant::now().saturating_duration_since(pending.started_at) < PAIRING_TTL
        {
            slots.sessions.insert(pairing_id, pending);
        }
    }

    pub async fn remove_pairing(&self, pairing_id: &str) {
        let mut slots = self.pairings.lock().await;
        slots.sessions.remove(pairing_id);
        if pairing_id == format!("pair-{}", slots.latest_seq) {
            slots.latest_seq += 1;
        }
    }

    pub async fn status(&self) -> Remote2Status {
        self.active
            .lock()
            .await
            .active
            .as_ref()
            .map(|a| a.status.clone())
            .unwrap_or_else(Remote2Status::idle)
    }

    pub async fn set_connecting(&self, tv_id: &str, generation: u64) -> Result<(), String> {
        let previous_session = {
            let mut slot = self.active.lock().await;
            if generation < slot.min_generation {
                return Err(remote2_err(
                    codes::STALE,
                    "A newer remote connection already started.",
                ));
            }
            if let Some(cur) = slot.active.as_ref() {
                if cur.generation > generation {
                    return Err(remote2_err(
                        codes::STALE,
                        "A newer remote connection already started.",
                    ));
                }
            }
            slot.min_generation = slot.min_generation.max(generation);
            let prev = slot.active.take().and_then(|mut old| {
                if let Some(fwd) = old.forwarder.take() {
                    fwd.abort();
                }
                old.session.take()
            });
            let mut status = Remote2Status::idle();
            status.tv_id = Some(tv_id.to_string());
            status.generation = generation;
            status.liveness = "connecting".to_string();
            slot.active = Some(ActiveRemote {
                tv_id: tv_id.to_string(),
                generation,
                session: None,
                forwarder: None,
                status,
            });
            prev
        };

        if let Some(session) = previous_session {
            if let Ok(owned) = Arc::try_unwrap(session) {
                owned.close().await;
            }
        }
        Ok(())
    }

    pub async fn install_live_session(
        &self,
        app: Option<AppHandle>,
        tv_id: String,
        generation: u64,
        session: RemoteSession,
    ) -> Result<Remote2Status, String> {
        let session = Arc::new(session);
        let rx = session.state();
        let (initial, already_closed) = {
            let s = rx.borrow().clone();
            let closed = s.closed;
            let err_msg = match closed {
                Some(CloseReason::ClosedByClient) | None => None,
                Some(_) => Some(remote2_err(
                    codes::LOST,
                    "The TV stopped answering the remote.",
                )),
            };
            (
                Remote2Status::from_tv_state(tv_id.clone(), generation, &s, err_msg),
                closed.is_some(),
            )
        };

        let close_now = {
            let mut slot = self.active.lock().await;
            let current_gen = slot.active.as_ref().map(|a| a.generation).unwrap_or(0);
            if current_gen != generation {
                drop(slot);
                if let Ok(owned) = Arc::try_unwrap(session) {
                    owned.close().await;
                }
                return Err(remote2_err(
                    codes::STALE,
                    "A newer remote connection superseded this one.",
                ));
            }
            if already_closed {
                slot.active = Some(ActiveRemote {
                    tv_id,
                    generation,
                    session: None,
                    forwarder: None,
                    status: initial.clone(),
                });
                Some(session)
            } else {
                let active_arc = self.active.clone();
                let fwd_tv_id = tv_id.clone();
                let fwd_app = app.clone();
                let fwd_initial = initial.clone();
                // Emit `initial` inside the forwarder before observing `rx.changed()`
                // so a fast drop can never emit `lost` ahead of the initial `live`.
                let handle = tokio::spawn(run_state_forwarder(
                    fwd_app,
                    active_arc,
                    fwd_tv_id,
                    generation,
                    fwd_initial,
                    rx,
                ));
                slot.active = Some(ActiveRemote {
                    tv_id,
                    generation,
                    session: Some(session),
                    forwarder: Some(handle),
                    status: initial.clone(),
                });
                None
            }
        };

        if let Some(session) = close_now {
            if let Some(app) = app {
                let _ = app.emit("remote2-state", &initial);
            }
            if let Ok(owned) = Arc::try_unwrap(session) {
                owned.close().await;
            }
        }
        Ok(initial)
    }

    pub async fn mark_connect_failed(
        &self,
        app: Option<AppHandle>,
        tv_id: &str,
        generation: u64,
        err_msg: String,
    ) {
        let next = {
            let mut slot = self.active.lock().await;
            let Some(cur) = slot.active.as_mut() else {
                return;
            };
            if cur.generation != generation || cur.tv_id != tv_id {
                return;
            }
            cur.session = None;
            cur.status.liveness = "lost".to_string();
            cur.status.last_error = Some(err_msg);
            cur.status.clone()
        };
        if let Some(app) = app {
            let _ = app.emit("remote2-state", &next);
        }
    }

    pub async fn disconnect(&self, generation: u64) {
        let previous = {
            let mut slot = self.active.lock().await;
            if let Some(cur) = slot.active.as_ref() {
                if cur.generation > generation {
                    return;
                }
            }
            slot.min_generation = slot.min_generation.max(generation.saturating_add(1));
            slot.active.take().and_then(|mut old| {
                if let Some(fwd) = old.forwarder.take() {
                    fwd.abort();
                }
                old.session.take()
            })
        };
        if let Some(session) = previous {
            if let Ok(owned) = Arc::try_unwrap(session) {
                owned.close().await;
            }
        }
    }

    pub async fn active_session(
        &self,
        tv_id: &str,
        generation: u64,
    ) -> Result<Arc<RemoteSession>, String> {
        let slot = self.active.lock().await;
        let Some(cur) = slot.active.as_ref() else {
            return Err(remote2_err(
                codes::NOT_READY,
                "The remote is not connected to a TV.",
            ));
        };
        if cur.generation != generation || cur.tv_id != tv_id {
            return Err(remote2_err(
                codes::STALE,
                "That press belonged to a previous connection.",
            ));
        }
        cur.session
            .clone()
            .ok_or_else(|| remote2_err(codes::LOST, "The TV stopped answering the remote."))
    }

    /// Close open control and pairing sockets when the app stays backgrounded
    /// past `REMOTE_BACKGROUND_GRACE`, while retaining `active.tv_id` so resume
    /// can redial immediately.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub async fn suspend(&self, app: Option<&AppHandle>) {
        {
            let mut slots = self.pairings.lock().await;
            slots.latest_seq += 1;
            slots.sessions.clear();
        }
        let (previous, suspended) = {
            let mut slot = self.active.lock().await;
            let Some(cur) = slot.active.as_mut() else {
                return;
            };
            if let Some(fwd) = cur.forwarder.take() {
                fwd.abort();
            }
            cur.status.liveness = "lost".to_string();
            cur.status.last_error = None;
            cur.status.text_field = None;
            let suspended = cur.status.clone();
            (cur.session.take(), suspended)
        };
        if let Some(handle) = app {
            let _ = handle.emit("remote2-state", &suspended);
        }
        if let Some(session) = previous {
            if let Ok(owned) = Arc::try_unwrap(session) {
                owned.close().await;
            }
        }
    }
}

async fn run_state_forwarder(
    app: Option<AppHandle>,
    active: Arc<Mutex<ActiveSlot>>,
    tv_id: String,
    generation: u64,
    initial: Remote2Status,
    mut rx: tokio::sync::watch::Receiver<TvState>,
) {
    if let Some(ref handle) = app {
        let _ = handle.emit("remote2-state", &initial);
    }
    let mut last_emit = Instant::now();

    while rx.changed().await.is_ok() {
        let tv_state = rx.borrow().clone();
        let closed_reason = tv_state.closed;
        let err_msg = match closed_reason {
            Some(CloseReason::ClosedByClient) => None,
            Some(_) => Some(remote2_err(
                codes::LOST,
                "The TV stopped answering the remote.",
            )),
            None => None,
        };
        let next_status =
            Remote2Status::from_tv_state(tv_id.clone(), generation, &tv_state, err_msg);

        {
            let mut slot = active.lock().await;
            let Some(cur) = slot.active.as_mut() else {
                return;
            };
            if cur.generation != generation {
                return;
            }
            cur.status = next_status.clone();
            if closed_reason.is_some() {
                cur.session = None;
                cur.forwarder = None;
            }
        }

        let urgent = closed_reason.is_some() || next_status.liveness == "live";
        if !urgent {
            let elapsed = last_emit.elapsed();
            if elapsed < EMIT_MIN_INTERVAL {
                tokio::time::sleep(EMIT_MIN_INTERVAL - elapsed).await;
            }
        }
        last_emit = Instant::now();
        if let Some(ref handle) = app {
            let _ = handle.emit("remote2-state", &next_status);
        }
        if closed_reason.is_some() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atv_remote2::{Error as R2Error, Stage};

    #[test]
    fn saved_store_rejects_bad_schema_and_writes_atomically_with_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("remote2").join("tvs.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();

        std::fs::write(&path, r#"{"schema_version":0,"tvs":[]}"#).unwrap();
        assert!(SavedStore::load(path.clone()).is_err());

        std::fs::write(&path, r#"{"schema_version":2,"tvs":[]}"#).unwrap();
        assert!(SavedStore::load(path.clone()).is_err());

        std::fs::remove_file(&path).unwrap();
        let mut store = SavedStore::load(path.clone()).unwrap();
        let id = atv_remote2::ClientIdentity::generate_in_memory().unwrap();
        let pk = id.rsa_public().clone();

        for i in 0..20u8 {
            let mut fp_bytes = [0u8; 32];
            fp_bytes[0] = i;
            let key = ServerKey {
                fingerprint: Fingerprint(fp_bytes),
                cert_sha256: [i; 32],
                rsa: pk.clone(),
            };
            store
                .upsert_paired(
                    &key,
                    &format!("192.168.1.{}", 10 + i),
                    6466,
                    Some(format!("TV {i}")),
                    format!("2026-12-15T10:{i:02}:00Z"),
                )
                .unwrap();
        }
        let reloaded = SavedStore::load(path).unwrap();
        assert_eq!(reloaded.list().len(), MAX_SAVED_TVS);
    }

    #[test]
    fn no_remote2_error_matches_adb_lost_patterns() {
        let mut sample_fp_a = [0u8; 32];
        sample_fp_a[0] = 1;
        let mut sample_fp_b = [0u8; 32];
        sample_fp_b[0] = 2;

        let errors = [
            R2Error::Unreachable,
            R2Error::Timeout(Stage::Connect),
            R2Error::Timeout(Stage::Handshake),
            R2Error::Timeout(Stage::CodeWait),
            R2Error::TlsRefused,
            R2Error::IdentityChanged {
                expected: Fingerprint(sample_fp_a),
                actual: Fingerprint(sample_fp_b),
            },
            R2Error::BadCode,
            R2Error::CodeRejected,
            R2Error::PairingRefused(400),
            R2Error::UnsupportedKey,
            R2Error::NoTextField,
            R2Error::NotReady,
            R2Error::FrameTooLarge,
            R2Error::Protocol("bad frame"),
            R2Error::InvalidInput("too long"),
            R2Error::Closed(CloseReason::PingTimeout),
            R2Error::Closed(CloseReason::ClosedByPeer),
        ];

        for e in &errors {
            let (code, msg) = map_remote2_error(e);
            let formatted = remote2_err(code, &msg);
            let lower = formatted.to_ascii_lowercase();
            assert!(formatted.starts_with("REMOTE2_"));
            assert!(
                !lower.contains("connection to the tv was lost"),
                "forbidden ADB phrase in {formatted}"
            );
            assert!(
                !lower.contains("not connected to a device."),
                "forbidden ADB phrase in {formatted}"
            );
        }
    }

    #[tokio::test]
    async fn suspend_keeps_tv_id_and_sets_lost_without_error() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Remote2Manager::new(dir.path().to_path_buf());
        manager.set_connecting("r2:11", 7).await.unwrap();
        manager.suspend(None).await;
        let status = manager.status().await;
        assert_eq!(status.tv_id.as_deref(), Some("r2:11"));
        assert_eq!(status.liveness, "lost");
        assert_eq!(status.last_error, None);
    }

    #[tokio::test]
    async fn disconnect_preserves_generation_floor_against_stale_connect() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Remote2Manager::new(dir.path().to_path_buf());
        manager.set_connecting("r2:11", 10).await.unwrap();
        manager.disconnect(10).await;

        let stale = manager.set_connecting("r2:11", 9).await;
        assert!(stale.is_err());
        assert!(stale.unwrap_err().starts_with("REMOTE2_STALE:"));

        let same = manager.set_connecting("r2:11", 10).await;
        assert!(same.is_err());

        manager.set_connecting("r2:11", 11).await.unwrap();
        assert_eq!(manager.status().await.generation, 11);
    }

    #[tokio::test]
    async fn stale_pairing_start_cannot_overwrite_newer_session_and_cancel_prevents_resurrection() {
        use atv_remote2::mock_tv::{MockOptions, MockTv};

        let dir = tempfile::tempdir().unwrap();
        let manager = Remote2Manager::new(dir.path().to_path_buf());
        let id = manager.identity().await.unwrap();
        let tv = MockTv::start(MockOptions::default()).await;

        let (seq1, id1) = manager.begin_pairing().await;
        let (seq2, id2) = manager.begin_pairing().await;

        let (sess1, _) = PairingSession::start(
            "127.0.0.1",
            tv.pairing_port(),
            id.clone(),
            "ATV Optimizer",
            atv_remote2::Timeouts::default(),
        )
        .await
        .unwrap();
        let (sess2, _) = PairingSession::start(
            "127.0.0.1",
            tv.pairing_port(),
            id.clone(),
            "ATV Optimizer",
            atv_remote2::Timeouts::default(),
        )
        .await
        .unwrap();

        assert!(
            manager
                .install_pairing(
                    seq2,
                    id2.clone(),
                    PendingPairing {
                        seq: seq2,
                        host: "127.0.0.1".into(),
                        pairing_port: tv.pairing_port(),
                        advertised_name: None,
                        session: sess2,
                        started_at: Instant::now(),
                    },
                )
                .await
        );
        assert!(
            !manager
                .install_pairing(
                    seq1,
                    id1.clone(),
                    PendingPairing {
                        seq: seq1,
                        host: "127.0.0.1".into(),
                        pairing_port: tv.pairing_port(),
                        advertised_name: None,
                        session: sess1,
                        started_at: Instant::now(),
                    },
                )
                .await
        );

        let pending2 = manager.take_pairing(&id2).await.unwrap();
        manager.remove_pairing(&id2).await;
        manager
            .put_back_pairing_if_empty(id2.clone(), pending2)
            .await;
        assert!(manager.take_pairing(&id2).await.is_err());

        let (seq3, id3) = manager.begin_pairing().await;
        manager.suspend(None).await;
        let (sess3, _) = PairingSession::start(
            "127.0.0.1",
            tv.pairing_port(),
            id,
            "ATV Optimizer",
            atv_remote2::Timeouts::default(),
        )
        .await
        .unwrap();
        assert!(
            !manager
                .install_pairing(
                    seq3,
                    id3,
                    PendingPairing {
                        seq: seq3,
                        host: "127.0.0.1".into(),
                        pairing_port: tv.pairing_port(),
                        advertised_name: None,
                        session: sess3,
                        started_at: Instant::now(),
                    },
                )
                .await
        );

        tv.shutdown().await;
    }
}
