use crate::lock_recovering;
use adb_client::{tcp::AcceptedKey, RustADBError};
use atv_optimizer_core::engine::telemetry_diag::*;
use rsa::{
    pkcs8::{DecodePrivateKey, EncodePublicKey},
    RsaPrivateKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

const MAX_TVS: usize = 32;
const MAX_HISTORY_BYTES: u64 = 32_768;
type Sink = Arc<dyn Fn(AuthDiag) + Send + Sync>;

#[derive(Serialize, Deserialize)]
struct History {
    version: u8,
    key: String,
    tvs: Vec<RememberedTv>,
}
impl Default for History {
    fn default() -> Self {
        Self {
            version: 1,
            key: String::new(),
            tvs: Vec::new(),
        }
    }
}
#[derive(Serialize, Deserialize)]
struct RememberedTv {
    tv: String,
    key: String,
    auth: AuthPrior,
}
struct State {
    history: History,
    available: bool,
    attempt: u32,
}

pub(crate) struct Audit {
    path: PathBuf,
    state: Mutex<Option<State>>,
    sink: Sink,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn key_digest(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_HISTORY_BYTES {
        return None;
    }
    let pem = std::fs::read_to_string(path).ok()?;
    let public = RsaPrivateKey::from_pkcs8_pem(&pem).ok()?.to_public_key();
    Some(digest(public.to_public_key_der().ok()?.as_bytes()))
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Audit {
    pub(crate) fn new(path: PathBuf, sink: impl Fn(AuthDiag) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            path,
            state: Mutex::new(None),
            sink: Arc::new(sink),
        })
    }
    fn load(&self) -> State {
        let loaded = (|| {
            if std::fs::metadata(&self.path)?.len() > MAX_HISTORY_BYTES {
                return Err(std::io::Error::other("oversized auth history"));
            }
            let history: History = serde_json::from_slice(&std::fs::read(&self.path)?)?;
            if history.version != 1
                || !valid_digest(&history.key)
                || history.tvs.len() > MAX_TVS
                || history
                    .tvs
                    .iter()
                    .any(|tv| !valid_digest(&tv.tv) || !valid_digest(&tv.key))
            {
                return Err(std::io::Error::other("invalid auth history"));
            }
            Ok(history)
        })();
        let available = loaded
            .as_ref()
            .err()
            .is_none_or(|e| e.kind() == std::io::ErrorKind::NotFound);
        State {
            history: loaded.unwrap_or_default(),
            available,
            attempt: 0,
        }
    }
    fn save(&self, state: &mut State) {
        if !state.available {
            return;
        }
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut file =
                tempfile::NamedTempFile::new_in(self.path.parent().unwrap_or(Path::new(".")))?;
            serde_json::to_writer(file.as_file_mut(), &state.history)?;
            file.as_file().sync_all()?;
            file.persist(&self.path)?;
            Ok(())
        })();
        if result.is_err() {
            state.available = false;
            tracing::warn!(
                "ADB auth history could not be saved; cross-restart continuity is unavailable"
            );
        }
    }
    fn emit(&self, diag: AuthDiag) {
        // Deliberately serialize only the fixed public diagnostic type, never History.
        if let Ok(summary) = serde_json::to_string(&diag) {
            tracing::info!(auth = %summary, "ADB authorization observation");
        }
        (self.sink)(diag);
    }
    pub(crate) fn start(self: &Arc<Self>, origin: AuthOrigin, expected: Option<&str>) -> Attempt {
        let mut guard = lock_recovering(&self.state);
        let state = guard.get_or_insert_with(|| self.load());
        state.attempt = state.attempt.saturating_add(1).min(9_999);
        Attempt {
            audit: self.clone(),
            started: Instant::now(),
            expected: expected.map(|s| digest(s.as_bytes())),
            key: None,
            key_path: None,
            verified: None,
            diag: Mutex::new(AuthDiag {
                origin,
                stage: AuthStage::Complete,
                key: AuthKeyContinuity::Unavailable,
                key_file: AuthKeyFile::Unavailable,
                prior: AuthPrior::Unknown,
                target: if expected.is_some() {
                    AuthTarget::Expected
                } else {
                    AuthTarget::Unspecified
                },
                auth: AuthOutcome::Pending,
                connection: AuthConnection::Pending,
                failure: AuthFailure::None,
                public_key_offered: false,
                public_key_offers: 0,
                history_available: state.available,
                attempt: state.attempt,
                ms: 0,
            }),
        }
    }
    pub(crate) fn auxiliary_failure(
        self: &Arc<Self>,
        origin: AuthOrigin,
        key: &Path,
        expected: &str,
        error: &RustADBError,
    ) {
        if !matches!(
            error,
            RustADBError::KeyNotAllowed | RustADBError::TlsAuthRejected(_)
        ) && !error.is_client_identity_rejected()
        {
            return;
        }
        let mut attempt = self.start(origin, Some(expected));
        attempt.key_ready(key, false);
        attempt.auth_error(error);
        attempt.finish(false, false, None);
    }
}

pub(crate) struct Attempt {
    audit: Arc<Audit>,
    started: Instant,
    expected: Option<String>,
    key: Option<String>,
    key_path: Option<PathBuf>,
    verified: Option<String>,
    diag: Mutex<AuthDiag>,
}
impl Attempt {
    fn prior(state: &State, key: &str, tv: Option<&str>) -> AuthPrior {
        if !state.available {
            return AuthPrior::Unknown;
        }
        let Some(tv) = tv else {
            return AuthPrior::Unknown;
        };
        state
            .history
            .tvs
            .iter()
            .find(|entry| entry.tv == tv && entry.key == key)
            .map_or(AuthPrior::None, |entry| entry.auth)
    }
    pub(crate) fn key_ready(&mut self, path: &Path, created: bool) {
        let Some(key) = key_digest(path) else {
            return;
        };
        let mut guard = lock_recovering(&self.audit.state);
        let state = guard.as_mut().expect("audit started");
        let mut diag = lock_recovering(&self.diag);
        diag.key_file = if created {
            AuthKeyFile::Created
        } else {
            AuthKeyFile::Existing
        };
        diag.key = if !state.available {
            AuthKeyContinuity::Unavailable
        } else if state.history.key.is_empty() {
            AuthKeyContinuity::FirstObserved
        } else if state.history.key == key {
            AuthKeyContinuity::Same
        } else {
            AuthKeyContinuity::Changed
        };
        diag.prior = Self::prior(state, &key, self.expected.as_deref());
        state.history.key = key.clone();
        self.audit.save(state);
        diag.history_available = state.available;
        if !state.available {
            diag.key = AuthKeyContinuity::Unavailable;
            diag.prior = AuthPrior::Unknown;
        }
        self.key = Some(key);
        self.key_path = Some(path.to_owned());
    }
    pub(crate) fn offer(&self) {
        let mut diag = lock_recovering(&self.diag);
        diag.public_key_offered = true;
        diag.public_key_offers = diag.public_key_offers.saturating_add(1).min(9_999);
        if diag.public_key_offers > 1 {
            return;
        }
        let mut event = diag.clone();
        event.stage = AuthStage::Offer;
        event.ms = self.started.elapsed().as_millis().min(3_600_000) as u64;
        drop(diag);
        self.audit.emit(event);
    }
    pub(crate) fn authenticated(&self, accepted: Option<AcceptedKey>) {
        lock_recovering(&self.diag).auth = match accepted {
            Some(AcceptedKey::Signature(_)) => AuthOutcome::Signature,
            Some(AcceptedKey::PublicKey(_)) => AuthOutcome::PublicKey,
            Some(AcceptedKey::Tls { .. }) => AuthOutcome::Tls,
            None => AuthOutcome::NotRequired,
        };
    }
    pub(crate) fn auth_error(&self, error: &RustADBError) {
        let mut diag = lock_recovering(&self.diag);
        diag.failure = match error {
            RustADBError::KeyNotAllowed => AuthFailure::KeyRejected,
            RustADBError::TlsAuthRejected(_) => AuthFailure::TlsRejected,
            RustADBError::TlsConnectionClosed(_) => AuthFailure::ConnectionClosed,
            _ if error.is_client_identity_rejected() => AuthFailure::TlsRejected,
            _ if error.to_string().to_ascii_lowercase().contains("timed out")
                || error.to_string().to_ascii_lowercase().contains("deadline") =>
            {
                AuthFailure::Timeout
            }
            _ => AuthFailure::Other,
        };
        diag.auth = if matches!(
            diag.failure,
            AuthFailure::KeyRejected | AuthFailure::TlsRejected
        ) {
            AuthOutcome::Rejected
        } else {
            AuthOutcome::Failed
        };
    }
    pub(crate) fn verified(&mut self, hardware: &str) {
        let tv = digest(hardware.as_bytes());
        let guard = lock_recovering(&self.audit.state);
        let state = guard.as_ref().expect("audit started");
        let mut diag = lock_recovering(&self.diag);
        diag.target = AuthTarget::Verified;
        diag.prior = self
            .key
            .as_ref()
            .map_or(AuthPrior::Unknown, |key| Self::prior(state, key, Some(&tv)));
        self.verified = Some(tv);
    }
    pub(crate) fn finish(mut self, connected: bool, canceled: bool, mismatch: Option<bool>) {
        let mut diag = lock_recovering(&self.diag).clone();
        if self.key.is_some() && self.key_path.as_deref().and_then(key_digest) != self.key {
            self.key = None;
            self.verified = None;
            diag.key = AuthKeyContinuity::Unavailable;
            diag.prior = AuthPrior::Unknown;
        }
        diag.connection = if canceled {
            AuthConnection::Cancelled
        } else if mismatch.is_some() {
            AuthConnection::IdentityMismatch
        } else if connected {
            AuthConnection::Connected
        } else {
            AuthConnection::Failed
        };
        if let Some(changed) = mismatch {
            diag.target = if changed {
                AuthTarget::Mismatch
            } else {
                AuthTarget::Unverified
            };
        }
        diag.ms = self.started.elapsed().as_millis().min(3_600_000) as u64;
        if connected {
            if let (Some(tv), Some(key)) = (self.verified, self.key) {
                let auth = match diag.auth {
                    AuthOutcome::NotRequired => AuthPrior::NotRequired,
                    AuthOutcome::Signature => AuthPrior::Signature,
                    AuthOutcome::PublicKey => AuthPrior::PublicKey,
                    AuthOutcome::Tls => AuthPrior::Tls,
                    _ => AuthPrior::Unknown,
                };
                let mut guard = lock_recovering(&self.audit.state);
                let state = guard.as_mut().expect("audit started");
                state.history.tvs.retain(|entry| entry.tv != tv);
                state.history.tvs.push(RememberedTv { tv, key, auth });
                if state.history.tvs.len() > MAX_TVS {
                    state.history.tvs.remove(0);
                }
                self.audit.save(state);
                diag.history_available = state.available;
            }
        }
        self.audit.emit(diag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn audit(path: PathBuf) -> (Arc<Audit>, Arc<Mutex<Vec<AuthDiag>>>) {
        let reports = Arc::new(Mutex::new(Vec::new()));
        let output = reports.clone();
        (
            Audit::new(path, move |diag| lock_recovering(&output).push(diag)),
            reports,
        )
    }
    #[test]
    fn an_approved_key_offered_again_to_the_same_tv_is_visible_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let key = crate::connection_tests::fixture_key();
        let path = dir.path().join("history");
        let hardware = "PRIVATE-HARDWARE-ID";
        let (first, _) = audit(path.clone());
        let mut accepted = first.start(AuthOrigin::Connect, None);
        accepted.key_ready(key.path(), false);
        accepted.offer();
        accepted.authenticated(Some(AcceptedKey::PublicKey(0)));
        accepted.verified(hardware);
        accepted.finish(true, false, None);
        let (next, reports) = audit(path);
        let mut repeated = next.start(AuthOrigin::SavedConnect, Some(hardware));
        repeated.key_ready(key.path(), false);
        repeated.offer();
        repeated.offer();
        repeated.authenticated(Some(AcceptedKey::PublicKey(0)));
        repeated.verified(hardware);
        repeated.finish(true, false, None);
        let rows = lock_recovering(&reports);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].stage, AuthStage::Offer);
        assert_eq!(rows[0].prior, AuthPrior::PublicKey);
        assert_eq!(rows[0].target, AuthTarget::Expected);
        assert_eq!(rows[1].target, AuthTarget::Verified);
        assert_eq!(rows[1].key, AuthKeyContinuity::Same);
        assert_eq!(rows[1].auth, AuthOutcome::PublicKey);
        assert!(rows[1].public_key_offered);
        assert_eq!(rows[1].public_key_offers, 2);
        let json = serde_json::to_string(&*rows).unwrap();
        for private in [
            hardware.to_owned(),
            digest(hardware.as_bytes()),
            key_digest(key.path()).unwrap(),
            key.path().display().to_string(),
            "PRIVATE KEY".into(),
        ] {
            assert!(!json.contains(&private));
        }
    }
    #[test]
    fn key_change_rejection_and_unreadable_history_are_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let key = crate::connection_tests::fixture_key();
        let path = dir.path().join("history");
        let (first, _) = audit(path.clone());
        let mut accepted = first.start(AuthOrigin::Connect, None);
        accepted.key_ready(key.path(), false);
        accepted.authenticated(Some(AcceptedKey::Signature(0)));
        accepted.verified("tv");
        accepted.finish(true, false, None);
        let (next, reports) = audit(path.clone());
        next.auxiliary_failure(
            AuthOrigin::Service,
            key.path(),
            "tv",
            &RustADBError::KeyNotAllowed,
        );
        let rows = lock_recovering(&reports);
        assert_eq!(rows[0].prior, AuthPrior::Signature);
        assert_eq!(rows[0].target, AuthTarget::Expected);
        assert_eq!(rows[0].auth, AuthOutcome::Rejected);
        assert!(!rows[0].public_key_offered);
        drop(rows);
        let mut old: History = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        old.key = "a".repeat(64);
        old.tvs[0].key = old.key.clone();
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let (changed, reports) = audit(path.clone());
        let mut attempt = changed.start(AuthOrigin::Recovery, Some("tv"));
        attempt.key_ready(key.path(), true);
        attempt.finish(false, true, None);
        let rows = lock_recovering(&reports);
        assert_eq!(rows[0].key, AuthKeyContinuity::Changed);
        assert_eq!(rows[0].key_file, AuthKeyFile::Created);
        assert_eq!(rows[0].prior, AuthPrior::None);
        assert_eq!(rows[0].connection, AuthConnection::Cancelled);
        drop(rows);
        std::fs::write(&path, "damaged history").unwrap();
        let (broken, reports) = audit(path.clone());
        let mut attempt = broken.start(AuthOrigin::Connect, Some("tv"));
        attempt.key_ready(key.path(), false);
        attempt.finish(false, false, None);
        assert_eq!(
            lock_recovering(&reports)[0].key,
            AuthKeyContinuity::Unavailable
        );
        assert!(!lock_recovering(&reports)[0].history_available);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "damaged history");
    }
    #[test]
    fn a_mismatch_never_records_the_expected_tv_as_authorized() {
        let dir = tempfile::tempdir().unwrap();
        let key = crate::connection_tests::fixture_key();
        let (audit, reports) = audit(dir.path().join("history"));
        let mut attempt = audit.start(AuthOrigin::Recovery, Some("expected"));
        attempt.key_ready(key.path(), false);
        attempt.authenticated(Some(AcceptedKey::PublicKey(0)));
        attempt.finish(false, false, Some(true));
        assert_eq!(lock_recovering(&reports)[0].target, AuthTarget::Mismatch);
        assert!(lock_recovering(&audit.state)
            .as_ref()
            .unwrap()
            .history
            .tvs
            .is_empty());
    }
    #[test]
    fn changing_the_key_during_a_handshake_does_not_claim_which_key_was_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let key = crate::connection_tests::fixture_key();
        let (audit, reports) = audit(dir.path().join("history"));
        let mut attempt = audit.start(AuthOrigin::Connect, None);
        attempt.key_ready(key.path(), false);
        attempt.authenticated(Some(AcceptedKey::PublicKey(0)));
        attempt.verified("tv");
        std::fs::write(key.path(), "changed during handshake").unwrap();
        attempt.finish(true, false, None);
        assert_eq!(
            lock_recovering(&reports)[0].key,
            AuthKeyContinuity::Unavailable
        );
        assert!(lock_recovering(&audit.state)
            .as_ref()
            .unwrap()
            .history
            .tvs
            .is_empty());
    }
    #[test]
    fn an_unreadable_tv_identity_is_not_reported_as_a_different_tv() {
        let dir = tempfile::tempdir().unwrap();
        let (audit, reports) = audit(dir.path().join("history"));
        audit
            .start(AuthOrigin::Recovery, Some("tv"))
            .finish(false, false, Some(false));
        assert_eq!(lock_recovering(&reports)[0].target, AuthTarget::Unverified);
    }
}
