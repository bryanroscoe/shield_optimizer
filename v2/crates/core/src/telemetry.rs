//! Anonymous device and error reports: the user's setting, a bounded queue,
//! the background uploader, and the support-tier refresh.
//!
//! Payloads are built and redacted by the pure `engine::telemetry`; this
//! module only stores, batches and sends them. Everything here is best
//! effort: no call blocks, fails or slows a user action, and every network
//! failure is silent.
//!
//! The endpoint is fixed at compile time by `ATVOPT_TELEMETRY_URL`. A build
//! without it never touches the network from here, whatever the setting says.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::commands::AppState;
use crate::engine::telemetry::{
    action_event, device_seen_event, diagnostic_event, encode_batches, error_event, excerpt_key,
    once_a_day_key, telemetry_device, AppKind, DailyLedger, EventContext, TelemetryAction,
    TelemetryDevice, TelemetryEvent,
};
pub use crate::engine::telemetry::{ERRORS_PER_DAY, EXCERPTS_PER_DAY};
use crate::engine::telemetry_diag::{expected_empty_read, AdbDiag, Diag, DiagReason};
use crate::engine::types::Device;
use crate::engine::{parse_support_rules, SupportRules};

/// The build-time variable that turns telemetry on for a build.
pub const URL_ENV: &str = "ATVOPT_TELEMETRY_URL";
const SETTINGS_FILE: &str = "telemetry.json";
const SUPPORT_CACHE_FILE: &str = "support-tiers.json";
/// Oldest events are dropped past this; a TV that's offline for a week can't
/// grow the queue without bound.
const MAX_QUEUE: usize = 200;
/// How long the uploader waits after the first event so several go in one
/// request.
const FLUSH_DELAY: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SUPPORT_DOC_BYTES: usize = 256 * 1024;
/// Error reports: a burst allowance, a per-session ceiling, and a cap on
/// repeats of one code, so a polling loop that fails every few seconds sends
/// a handful of reports rather than thousands.
const ERRORS_PER_MINUTE: u32 = 10;
const ERRORS_PER_SESSION: u32 = 100;
const REPEATS_PER_CODE: u32 = 5;
/// "Found nothing" reports: a per-session ceiling and a cap per reason. A
/// TV stuck unauthorized is also reported once per transport per session.
const DIAGNOSTICS_PER_SESSION: u32 = 30;
const DIAGNOSTIC_REPEATS_PER_REASON: u32 = 10;
/// Bumped when what the reports collect changes, so the first-launch notice
/// shows once more to everyone who dismissed an older one. 2: connection
/// diagnostics, desktop log excerpts and the support id.
pub const NOTICE_VERSION: u32 = 2;

/// The build-time variable that marks a test build. Only the native test
/// package jobs in `v2-tests.yml` set it, to `<built>-pr-<head>`: the commit
/// actually built (a pull request's merge commit, the one in the test app's
/// window title and provenance), then the pull request head it came from. A
/// release build never has it.
pub const TEST_BUILD_ENV: &str = "ATVOPT_TEST_BUILD";

/// The test-build label compiled into this build: the built commit shortened
/// to seven characters, with the PR head alongside when it differs. `None`
/// for a release build.
pub fn build_test_marker() -> Option<String> {
    normalize_test_marker(option_env!("ATVOPT_TEST_BUILD"))
}

fn normalize_test_marker(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty()
        || raw.len() > 100
        || !raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return None;
    }
    let short = |part: &str| {
        if part.len() > 12 && part.chars().all(|c| c.is_ascii_hexdigit()) {
            part[..7].to_string()
        } else {
            part.to_string()
        }
    };
    match raw.split_once("-pr-") {
        Some((built, head)) if !built.is_empty() && !head.is_empty() => {
            let (built, head) = (short(built), short(head));
            Some(if built == head {
                built
            } else {
                format!("{built} (merge commit; PR head {head})")
            })
        }
        _ => Some(short(raw)),
    }
}

/// A test build's uploads carry its version as a `-dev` release, which the
/// worker accepts and no release build ever sends.
fn dev_version(version: &str) -> String {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    format!("{core}-dev")
}

/// The base URL compiled into this build, without a trailing slash.
pub fn build_base_url() -> Option<String> {
    normalize_base_url(option_env!("ATVOPT_TELEMETRY_URL"))
}

/// HTTPS only. Plain HTTP is accepted for a loopback host, which is what
/// local development and the tests use; anything else would send every
/// report in cleartext, so the build gets no endpoint at all.
fn normalize_base_url(raw: Option<&str>) -> Option<String> {
    let url = raw?.trim().trim_end_matches('/');
    if url.len() > "https://".len() && url.starts_with("https://") {
        return Some(url.to_string());
    }
    let rest = url.strip_prefix("http://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match host.rsplit_once(':') {
        Some((h, port)) if !h.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host,
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]").then(|| url.to_string())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredSettings {
    enabled: bool,
    install_id: String,
    #[serde(default)]
    notice_seen: bool,
    /// The [`NOTICE_VERSION`] last dismissed. Files written before it
    /// existed read as 0, so their users see the new notice.
    #[serde(default)]
    notice_version: u32,
    /// What was sent today: the excerpt budget, the first excerpt per
    /// error, the daily error ceiling and once-a-day diagnostics. Kept
    /// across restarts; never sent.
    #[serde(flatten)]
    ledger: DailyLedger,
}

impl StoredSettings {
    fn fresh() -> Self {
        Self {
            enabled: true,
            install_id: new_install_id(),
            ..Default::default()
        }
    }

    fn opted_out() -> Self {
        Self {
            enabled: false,
            install_id: new_install_id(),
            notice_seen: true,
            notice_version: NOTICE_VERSION,
            ..Default::default()
        }
    }

    /// Someone who opted out is sent nothing automatically, so a changed
    /// notice has nothing new to tell them.
    fn notice_current(&self) -> bool {
        !self.enabled || (self.notice_seen && self.notice_version >= NOTICE_VERSION)
    }
}

fn new_install_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What the settings screen shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetrySettings {
    /// The user's choice. On by default.
    pub enabled: bool,
    /// Whether this build can send anything at all. A build without
    /// `ATVOPT_TELEMETRY_URL` says so instead of implying it reports.
    pub available: bool,
    /// The current first-launch notice has been dismissed.
    pub notice_seen: bool,
    /// The random install id reports carry, so a user can quote it and the
    /// developer can find their reports. `None` while reports are off or the
    /// build has no endpoint. Never derived from hardware, a serial or an
    /// address, and replaced whenever reports are turned back on. A test
    /// build shows the id its log uploads carry.
    pub support_id: Option<String>,
    /// The commit of a test build. Its automatic reports are always off;
    /// Send logs still works and marks each upload as a test build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_build: Option<String>,
}

/// What `upload_diagnostics` needs to post the user's logs.
pub struct UploadTarget {
    pub url: String,
    pub install_id: String,
    pub app: AppKind,
    pub app_version: String,
    pub os: String,
    /// The test build's commit, which the upload names on its first line.
    pub test_build: Option<String>,
}

/// Builds the redacted log excerpt for an automatic report from the
/// identifiers this session knows. Installed by the desktop app only.
pub type ExcerptSource = Box<dyn Fn(&[String]) -> Option<String> + Send + Sync>;

struct Queued {
    event: TelemetryEvent,
    /// [`excerpt_key`]: may carry a log excerpt when sent, if it is the
    /// first with this key today (desktop only, budgeted).
    excerpt_key: Option<String>,
    /// The day and [`once_a_day_key`] of a once-a-day diagnostic, given
    /// back to the ledger if the report never reaches the server.
    daily_key: Option<(String, String)>,
}

pub struct TelemetryConfig {
    pub base_url: Option<String>,
    pub app: AppKind,
    pub app_version: String,
    pub os: String,
    /// [`build_test_marker`]: a test build sends no automatic reports.
    pub test_build: Option<String>,
}

impl TelemetryConfig {
    /// Configuration for a shipped app: the compiled-in URL, the host OS and
    /// whether this is a test build.
    pub fn for_build(app: AppKind, app_version: &str) -> Self {
        Self {
            base_url: build_base_url(),
            app,
            app_version: app_version.to_string(),
            os: host_os(),
            test_build: build_test_marker(),
        }
    }
}

#[derive(Default)]
struct DiagnosticLimiter {
    session: u32,
    per_reason: HashMap<&'static str, u32>,
    /// `reason|transport|why`, so one stuck TV is reported once a session.
    reported: HashSet<String>,
}

impl DiagnosticLimiter {
    fn allow(&mut self, reason: DiagReason, once_key: Option<&str>) -> bool {
        let repeats = self.per_reason.entry(reason.code()).or_default();
        if self.session >= DIAGNOSTICS_PER_SESSION || *repeats >= DIAGNOSTIC_REPEATS_PER_REASON {
            return false;
        }
        if let Some(key) = once_key {
            if !self.reported.insert(format!("{}|{key}", reason.code())) {
                return false;
            }
        }
        self.session += 1;
        *repeats += 1;
        true
    }
}

#[derive(Default)]
struct ErrorLimiter {
    window_start: Option<Instant>,
    in_window: u32,
    session: u32,
    /// Keyed by [`excerpt_key`], so repeats of one command's failure never
    /// hide the first failure of another that shares its code.
    per_key: HashMap<String, u32>,
}

impl ErrorLimiter {
    /// The burst and session ceilings, checked before an event is built.
    fn has_room(&mut self, now: Instant) -> bool {
        match self.window_start {
            Some(start) if now.duration_since(start) < Duration::from_secs(60) => {}
            _ => {
                self.window_start = Some(now);
                self.in_window = 0;
            }
        }
        self.in_window < ERRORS_PER_MINUTE && self.session < ERRORS_PER_SESSION
    }

    fn repeats_left(&self, key: &str) -> bool {
        self.per_key.get(key).copied().unwrap_or(0) < REPEATS_PER_CODE
    }

    /// Count an event that is actually queued.
    fn charge(&mut self, key: &str) {
        self.in_window += 1;
        self.session += 1;
        *self.per_key.entry(key.to_string()).or_default() += 1;
    }
}

struct Inner {
    settings: StoredSettings,
    queue: VecDeque<Queued>,
    /// TVs already reported this session. Keys stay in memory only.
    seen: HashSet<String>,
    /// Last profile per transport serial, so an action can say which kind of
    /// TV it ran on. In memory only; the serial is never sent.
    devices: HashMap<String, TelemetryDevice>,
    limiter: ErrorLimiter,
    diagnostics: DiagnosticLimiter,
    auth_diagnostics: DiagnosticLimiter,
    /// Every transport serial, hardware id and TV name seen this session,
    /// scrubbed from messages and log excerpts by exact match. In memory only.
    identifiers: HashSet<String>,
    /// Where adb came from and its version, merged into diagnostics that
    /// can't see it themselves.
    adb_facts: Option<AdbDiag>,
    /// Bumped on opt-out so a batch drained before it is never sent.
    generation: u64,
    /// The ledger changed since it was last saved. Saved by the uploader,
    /// so recording an event never touches the disk.
    ledger_dirty: bool,
}

pub struct Telemetry {
    config: TelemetryConfig,
    settings_path: Option<PathBuf>,
    inner: Mutex<Inner>,
    wake: Notify,
    cancel: Notify,
    started: AtomicBool,
    client: OnceLock<Option<reqwest::Client>>,
    excerpt_source: OnceLock<ExcerptSource>,
    /// Serializes writes of `telemetry.json`; see [`Telemetry::persist`].
    persist_lock: Mutex<()>,
}

impl Telemetry {
    /// A hub that never records or sends. The default in `AppState`, and
    /// what tests and the e2e harness get.
    pub fn disabled() -> Arc<Self> {
        Arc::new(Self::build(
            TelemetryConfig {
                base_url: None,
                app: AppKind::Desktop,
                app_version: String::new(),
                os: String::new(),
                test_build: None,
            },
            None,
            StoredSettings {
                enabled: false,
                install_id: String::new(),
                notice_seen: true,
                notice_version: NOTICE_VERSION,
                ..Default::default()
            },
        ))
    }

    /// Load (or create) the persisted setting under `data_dir`. Does not
    /// start the uploader; call [`Telemetry::start`] once a runtime exists.
    pub fn new(config: TelemetryConfig, data_dir: &Path) -> Arc<Self> {
        let path = data_dir.join(SETTINGS_FILE);
        let (settings, changed) = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (StoredSettings::fresh(), true),
            // The file exists but can't be read or parsed: the user's choice
            // is unknown, so assume they opted out rather than resume
            // reporting. Nothing is sent, so there is no notice to show.
            Err(_) => (StoredSettings::opted_out(), true),
            Ok(text) => match serde_json::from_str::<StoredSettings>(&text) {
                Ok(mut s) if uuid::Uuid::parse_str(&s.install_id).is_err() => {
                    s.install_id = new_install_id();
                    (s, true)
                }
                Ok(s) => (s, false),
                Err(_) => (StoredSettings::opted_out(), true),
            },
        };
        let hub = Self::build(config, Some(path), settings);
        if changed {
            let _ = hub.persist();
        }
        Arc::new(hub)
    }

    fn build(config: TelemetryConfig, settings_path: Option<PathBuf>, s: StoredSettings) -> Self {
        Self {
            config,
            settings_path,
            inner: Mutex::new(Inner {
                settings: s,
                queue: VecDeque::new(),
                seen: HashSet::new(),
                devices: HashMap::new(),
                limiter: ErrorLimiter::default(),
                diagnostics: DiagnosticLimiter::default(),
                auth_diagnostics: DiagnosticLimiter::default(),
                identifiers: HashSet::new(),
                adb_facts: None,
                generation: 0,
                ledger_dirty: false,
            }),
            wake: Notify::new(),
            cancel: Notify::new(),
            started: AtomicBool::new(false),
            client: OnceLock::new(),
            excerpt_source: OnceLock::new(),
            persist_lock: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Write the current settings to a sibling file and rename, so a crash
    /// or full disk never leaves a half-written file that would read back as
    /// a fresh install.
    ///
    /// The snapshot is taken under `persist_lock`, after any earlier writer
    /// has finished, so the last write is always the latest state: a budget
    /// update from the uploader can't land after an opt-out and save the
    /// old `enabled: true` over it.
    fn persist(&self) -> Result<(), String> {
        let Some(path) = &self.settings_path else {
            return Ok(());
        };
        let _writing = self.persist_lock.lock().unwrap_or_else(|p| p.into_inner());
        let settings = self.lock().settings.clone();
        let settings = &settings;
        let result = (|| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let json = serde_json::to_string(settings).map_err(std::io::Error::other)?;
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, json)?;
            std::fs::rename(&tmp, path)
        })();
        result.map_err(|e| {
            tracing::warn!(error = %e, "could not save telemetry setting");
            format!("Couldn't save the report setting: {e}")
        })
    }

    /// Whether automatic reports can be sent at all: an endpoint, and not a
    /// test build.
    fn configured(&self) -> bool {
        self.has_endpoint() && self.config.test_build.is_none()
    }

    /// Whether anything can leave this build at all, Send logs included. The
    /// identifiers that upload is scrubbed of are collected whenever it can.
    fn has_endpoint(&self) -> bool {
        self.config.base_url.is_some()
    }

    fn active(inner: &Inner, configured: bool) -> bool {
        configured && inner.settings.enabled
    }

    pub fn is_active(&self) -> bool {
        Self::active(&self.lock(), self.configured())
    }

    pub fn settings(&self) -> TelemetrySettings {
        let inner = self.lock();
        let active = Self::active(&inner, self.configured());
        let test_build = self.config.test_build.clone();
        let uploads_carry_id = test_build.is_some()
            && self.config.base_url.is_some()
            && uuid::Uuid::parse_str(&inner.settings.install_id).is_ok();
        TelemetrySettings {
            enabled: inner.settings.enabled && test_build.is_none(),
            available: self.config.base_url.is_some(),
            // A test build sends no reports, so the notice has nothing to say.
            notice_seen: test_build.is_some() || inner.settings.notice_current(),
            support_id: (active || uploads_carry_id).then(|| inner.settings.install_id.clone()),
            test_build,
        }
    }

    /// Where a user-initiated log upload goes and under which id: the
    /// current install id, never a new one. Available whether reports are
    /// on or off, since pressing Send logs is its own consent; `None` for a
    /// build without an endpoint.
    pub fn upload_target(&self) -> Option<UploadTarget> {
        let base = self.config.base_url.as_deref()?;
        let inner = self.lock();
        uuid::Uuid::parse_str(&inner.settings.install_id).ok()?;
        Some(UploadTarget {
            url: format!("{base}/v1/diagnostics"),
            install_id: inner.settings.install_id.clone(),
            app: self.config.app,
            app_version: match self.config.test_build {
                Some(_) => dev_version(&self.config.app_version),
                None => self.config.app_version.clone(),
            },
            os: self.config.os.clone(),
            test_build: self.config.test_build.clone(),
        })
    }

    /// The HTTP client reports use, for the upload command.
    pub fn http_client(&self) -> Option<reqwest::Client> {
        self.client().cloned()
    }

    /// Every serial, hardware id and TV name seen this session.
    pub fn known_identifiers(&self) -> Vec<String> {
        self.lock().identifiers.iter().cloned().collect()
    }

    /// Install the desktop log-excerpt builder. Ignored for the phone app,
    /// whose declared data doesn't include logs, and after the first call.
    pub fn set_excerpt_source(&self, source: ExcerptSource) {
        if self.config.app == AppKind::Desktop {
            let _ = self.excerpt_source.set(source);
        }
    }

    /// Remember where adb came from, for diagnostics that can't see it.
    pub fn set_adb_facts(&self, facts: AdbDiag) {
        if self.configured() {
            self.lock().adb_facts = Some(facts);
        }
    }

    /// Off discards everything queued and cancels an upload in flight. Back
    /// on starts over under a new random install id, so the two periods
    /// can't be linked.
    ///
    /// Off takes effect in this session even if saving fails; the error is
    /// returned so the UI can say the choice may not survive a restart.
    pub fn set_enabled(&self, enabled: bool) -> Result<TelemetrySettings, String> {
        if enabled && self.config.test_build.is_some() {
            return Err("Test builds never send anonymous reports.".into());
        }
        {
            let mut inner = self.lock();
            if inner.settings.enabled != enabled {
                inner.settings.enabled = enabled;
                if enabled {
                    inner.settings.install_id = new_install_id();
                    inner.settings.ledger.forget_keys();
                    // Turned on from the setting, next to the same notice
                    // text: nothing to show again.
                    inner.settings.notice_seen = true;
                    inner.settings.notice_version = NOTICE_VERSION;
                } else {
                    inner.queue.clear();
                    inner.generation += 1;
                }
                inner.seen.clear();
            }
        }
        if !enabled {
            self.cancel.notify_waiters();
        }
        self.persist()?;
        Ok(self.settings())
    }

    pub fn dismiss_notice(&self) -> Result<TelemetrySettings, String> {
        {
            let mut inner = self.lock();
            inner.settings.notice_seen = true;
            inner.settings.notice_version = NOTICE_VERSION;
        }
        self.persist()?;
        Ok(self.settings())
    }

    fn context(&self, inner: &Inner) -> EventContext {
        EventContext {
            install_id: inner.settings.install_id.clone(),
            app: self.config.app,
            app_version: self.config.app_version.clone(),
            os: self.config.os.clone(),
        }
    }

    fn enqueue(&self, inner: &mut Inner, event: TelemetryEvent) {
        self.enqueue_daily(inner, event, None);
    }

    fn enqueue_daily(
        &self,
        inner: &mut Inner,
        event: TelemetryEvent,
        daily_key: Option<(String, String)>,
    ) {
        let excerpt_key = excerpt_key(&event);
        inner.queue.push_back(Queued {
            event,
            excerpt_key,
            daily_key,
        });
        while inner.queue.len() > MAX_QUEUE {
            if let Some(dropped) = inner.queue.pop_front() {
                Self::give_back(inner, &[dropped], None);
            }
        }
        self.wake.notify_one();
    }

    /// Return what these unsent events took from today's ledger: their
    /// once-a-day marks and the excerpt `grant`, so a later occurrence is
    /// still reported in full.
    fn give_back(inner: &mut Inner, events: &[Queued], grant: Option<&(String, String)>) {
        for q in events {
            if let Some((day, key)) = &q.daily_key {
                inner.settings.ledger.unmark_sent(day, key);
                inner.ledger_dirty = true;
            }
        }
        if let Some((day, key)) = grant {
            inner.settings.ledger.return_excerpt(day, key);
            inner.ledger_dirty = true;
        }
    }

    /// Called by the canonical device listing after a TV was profiled.
    /// Reports each TV once per session, keyed in memory by its verified
    /// hardware id (or its transport when it has none).
    pub fn device_profiled(&self, device: &Device) {
        // A test build sends no reports, but its Send logs upload is still
        // scrubbed of every identifier seen.
        if !self.has_endpoint() {
            return;
        }
        let Some(props) = device.properties.as_ref() else {
            return;
        };
        let snapshot = telemetry_device(
            props,
            device.device_type,
            device.tv_evidence,
            &device.support,
        );
        let hardware_id = props.serial_number.trim();
        let key = if hardware_id.is_empty() || hardware_id.eq_ignore_ascii_case("unknown") {
            format!("transport:{}", device.serial)
        } else {
            format!("hw:{hardware_id}")
        };
        let mut inner = self.lock();
        inner.identifiers.insert(device.serial.clone());
        if key.starts_with("hw:") {
            inner.identifiers.insert(hardware_id.to_string());
        }
        if let Some(name) = props.friendly_name.as_deref().map(str::trim) {
            if !name.is_empty() {
                inner.identifiers.insert(name.to_string());
            }
        }
        inner
            .devices
            .insert(device.serial.clone(), snapshot.clone());
        if !Self::active(&inner, self.configured()) || !inner.seen.insert(key) {
            return;
        }
        let event = device_seen_event(&self.context(&inner), &now(), snapshot);
        self.enqueue(&mut inner, event);
    }

    /// Remember a transport serial so it is scrubbed from any later message,
    /// even for a TV that could never be profiled (unauthorized, offline).
    pub fn note_transport(&self, serial: &str) {
        if self.has_endpoint() {
            self.lock().identifiers.insert(serial.to_string());
        }
    }

    fn known(inner: &Inner, serial: Option<&str>) -> Vec<String> {
        let mut known: Vec<String> = inner.identifiers.iter().cloned().collect();
        known.extend(serial.map(str::to_string));
        known
    }

    /// A finished user action. `serial` only selects which profiled TV to
    /// describe; it is never sent.
    pub fn record_action(
        &self,
        action: TelemetryAction,
        serial: Option<&str>,
        ok: bool,
        error_code: Option<&str>,
        message: Option<&str>,
    ) {
        let mut inner = self.lock();
        if !Self::active(&inner, self.configured()) {
            return;
        }
        let device = serial.and_then(|s| inner.devices.get(s).cloned());
        let known = Self::known(&inner, serial);
        let known: Vec<&str> = known.iter().map(String::as_str).collect();
        let event = action_event(
            &self.context(&inner),
            &now(),
            action,
            device,
            ok,
            error_code,
            message,
            &known,
        );
        self.enqueue(&mut inner, event);
    }

    /// An unexpected failure. Rate limited per session and per day. An App
    /// List read the TV answered with nothing ([`expected_empty_read`]) is
    /// a state of that TV, so it becomes a once-a-day diagnostic instead.
    pub fn record_error(
        &self,
        action: TelemetryAction,
        serial: Option<&str>,
        error_code: &str,
        message: &str,
    ) {
        let mut inner = self.lock();
        self.record_error_locked(&mut inner, action, serial, error_code, message);
    }

    fn record_error_locked(
        &self,
        inner: &mut Inner,
        action: TelemetryAction,
        serial: Option<&str>,
        error_code: &str,
        message: &str,
    ) {
        if !Self::active(inner, self.configured()) {
            return;
        }
        if let Some(reason) = expected_empty_read(message) {
            let diag = Diag {
                errors: vec![reason.code().to_string()],
                ..Default::default()
            };
            self.record_diagnostic_locked(inner, reason, serial, None, diag);
            return;
        }
        if !inner.limiter.has_room(Instant::now()) {
            return;
        }
        let code = crate::engine::telemetry::sanitize_error_code(error_code);
        let device = serial.and_then(|s| inner.devices.get(s).cloned());
        let known = Self::known(inner, serial);
        let known: Vec<&str> = known.iter().map(String::as_str).collect();
        let event = error_event(
            &self.context(inner),
            &now(),
            action,
            device,
            &code,
            message,
            &known,
        );
        let key = excerpt_key(&event).unwrap_or_default();
        let day = today();
        let first = inner.settings.ledger.first_error_today(&day, &key);
        if !first && !inner.limiter.repeats_left(&key) {
            return;
        }
        inner.ledger_dirty = true;
        if !inner.settings.ledger.allow_error(&day, &key) {
            return;
        }
        inner.limiter.charge(&key);
        self.enqueue(inner, event);
    }

    /// A scan or device read that found nothing usable. `once_key` (a
    /// transport serial plus what was wrong) limits a report to once per
    /// session; it stays in memory and is never sent. `serial` only selects
    /// which profiled TV to describe.
    pub fn record_diagnostic(
        &self,
        reason: DiagReason,
        serial: Option<&str>,
        once_key: Option<&str>,
        diag: Diag,
    ) {
        let mut inner = self.lock();
        self.record_diagnostic_locked(&mut inner, reason, serial, once_key, diag);
    }

    fn record_diagnostic_locked(
        &self,
        inner: &mut Inner,
        reason: DiagReason,
        serial: Option<&str>,
        once_key: Option<&str>,
        mut diag: Diag,
    ) {
        if !Self::active(inner, self.configured()) {
            return;
        }
        let device = serial.and_then(|s| inner.devices.get(s).cloned());
        // Checked before the session limiter, so a read already reported
        // today doesn't use up the session's diagnostics.
        let daily = reason
            .once_a_day()
            .then(|| (today(), once_a_day_key(reason, device.as_ref())));
        if let Some((day, key)) = &daily {
            if inner.settings.ledger.sent_today(day, key) {
                return;
            }
        }
        let limiter = if reason.is_auth() {
            &mut inner.auth_diagnostics
        } else {
            &mut inner.diagnostics
        };
        if !limiter.allow(reason, once_key) {
            return;
        }
        let mut daily_key = None;
        if let Some((day, key)) = daily {
            inner.ledger_dirty = true;
            // A full ledger can't record it; it still goes.
            if inner.settings.ledger.mark_sent(&day, &key) {
                daily_key = Some((day, key));
            }
        }
        if diag.adb.is_none() {
            diag.adb = inner.adb_facts.clone();
        }
        let event = diagnostic_event(&self.context(inner), &now(), reason, device, diag);
        self.enqueue_daily(inner, event, daily_key);
    }

    /// Attach a log excerpt to the newest event in the batch that is the
    /// first with its [`excerpt_key`] today, within the daily budget.
    /// The log is read here, at send time, so it includes the lines written
    /// after the failure was recorded, and it is one tail: older first
    /// occurrences in the same batch don't take theirs, so their next
    /// occurrence still carries one. Repeats go with their code and message
    /// only. Returns the grant, to give back if the upload fails.
    fn attach_excerpt(&self, batch: &mut [Queued]) -> Option<(String, String)> {
        if self.config.app != AppKind::Desktop {
            return None;
        }
        let source = self.excerpt_source.get()?;
        let day = today();
        let (index, grant) = {
            let mut inner = self.lock();
            let found = batch.iter().enumerate().rev().find_map(|(i, q)| {
                let key = q.excerpt_key.as_deref()?;
                inner
                    .settings
                    .ledger
                    .take_excerpt(&day, key)
                    .then(|| (i, (day.clone(), key.to_string())))
            });
            if found.is_some() {
                inner.ledger_dirty = true;
            }
            found?
        };
        let known = self.known_identifiers();
        match source(&known) {
            Some(excerpt) => {
                batch[index].event.log_excerpt = Some(excerpt);
                Some(grant)
            }
            None => {
                Self::give_back(&mut self.lock(), &[], Some(&grant));
                None
            }
        }
    }

    /// Save the ledger if it changed. Called by the uploader, never on the
    /// path that records an event (that may hold the lock in a panic hook).
    fn persist_ledger(&self) {
        let dirty = std::mem::take(&mut self.lock().ledger_dirty);
        if dirty {
            let _ = self.persist();
        }
    }

    /// Start the background uploader. Idempotent, and a no-op for a build
    /// without an endpoint.
    pub fn start(self: &Arc<Self>) {
        if !self.configured() || self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = Arc::clone(self);
        tauri::async_runtime::spawn(async move { hub.upload_loop().await });
    }

    async fn upload_loop(self: Arc<Self>) {
        loop {
            self.wake.notified().await;
            tokio::time::sleep(FLUSH_DELAY).await;
            self.flush().await;
        }
    }

    /// Send everything queued. Public for tests and for a best-effort flush.
    pub async fn flush(&self) {
        loop {
            let (events, generation) = {
                let mut inner = self.lock();
                if !Self::active(&inner, self.configured()) {
                    inner.queue.clear();
                    return;
                }
                let n = inner
                    .queue
                    .len()
                    .min(crate::engine::telemetry::MAX_BATCH_EVENTS);
                if n == 0 {
                    return;
                }
                let events: Vec<_> = inner.queue.drain(..n).collect();
                (events, inner.generation)
            };
            let mut queued = events;
            let grant = self.attach_excerpt(&mut queued);
            self.persist_ledger();
            let events: Vec<TelemetryEvent> = queued.iter().map(|q| q.event.clone()).collect();
            let mut delivered = true;
            for body in encode_batches(&events) {
                // Register for cancellation before the last check, so an
                // opt-out landing in between still wakes this waiter.
                let cancelled = self.cancel.notified();
                tokio::pin!(cancelled);
                cancelled.as_mut().enable();
                if !self.still_sending(generation) {
                    delivered = false;
                    break;
                }
                let sent = tokio::select! {
                    sent = self.post_events(body) => sent,
                    _ = &mut cancelled => false,
                };
                if !sent {
                    delivered = false;
                    break;
                }
            }
            if !delivered {
                // Nothing is retried, so what these events took from today's
                // ledger goes back for the next occurrence. When the batch
                // was split and an earlier part arrived, that part's
                // once-a-day reports can go a second time; never fewer.
                Self::give_back(&mut self.lock(), &queued, grant.as_ref());
                self.persist_ledger();
                return;
            }
        }
    }

    fn still_sending(&self, generation: u64) -> bool {
        let inner = self.lock();
        Self::active(&inner, self.configured()) && inner.generation == generation
    }

    fn client(&self) -> Option<&reqwest::Client> {
        self.client.get_or_init(build_client).as_ref()
    }

    /// Whether the server accepted the batch. Failures stay silent.
    async fn post_events(&self, body: String) -> bool {
        let (Some(base), Some(client)) = (self.config.base_url.as_deref(), self.client()) else {
            return false;
        };
        let result = client
            .post(format!("{base}/v1/events"))
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await;
        match result {
            Ok(resp) if resp.status().is_success() => true,
            Ok(resp) => {
                tracing::debug!(status = %resp.status(), "telemetry upload refused");
                false
            }
            Err(e) => {
                tracing::debug!(error = %e, "telemetry upload failed");
                false
            }
        }
    }

    /// Fetch the published rules. An opt-out while the request is in flight
    /// cancels it, and a response that arrives after one is discarded, so
    /// Off never caches or applies anything from the server.
    async fn fetch_support_rules(&self) -> Option<(String, SupportRules, u64)> {
        let base = self.config.base_url.as_deref()?;
        let generation = self.lock().generation;
        let cancelled = self.cancel.notified();
        tokio::pin!(cancelled);
        cancelled.as_mut().enable();
        if !self.still_sending(generation) {
            return None;
        }
        let client = self.client()?;
        let url = format!("{base}/v1/support-tiers");
        let download = async {
            let mut resp = client.get(url).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = resp.chunk().await.ok()? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_SUPPORT_DOC_BYTES {
                    return None;
                }
            }
            String::from_utf8(bytes).ok()
        };
        let text = tokio::select! {
            text = download => text?,
            _ = &mut cancelled => return None,
        };
        if !self.still_sending(generation) {
            return None;
        }
        let rules = parse_support_rules(&text).ok()?;
        Some((text, rules, generation))
    }

    /// Run `apply` only if reports are still on and haven't been toggled
    /// since `generation`, holding the lock so an opt-out can't land between
    /// the check and the write.
    fn apply_if_current(&self, generation: u64, apply: impl FnOnce()) -> bool {
        let inner = self.lock();
        if !Self::active(&inner, self.configured()) || inner.generation != generation {
            return false;
        }
        apply();
        true
    }

    #[cfg(test)]
    fn queued(&self) -> Vec<TelemetryEvent> {
        self.lock().queue.iter().map(|q| q.event.clone()).collect()
    }

    #[cfg(test)]
    fn install_id(&self) -> String {
        self.lock().settings.install_id.clone()
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The UTC day the ledger counts in.
fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

fn build_client() -> Option<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("ATV-Optimizer/", env!("CARGO_PKG_VERSION")));
    #[cfg(target_os = "android")]
    let builder = android_system_roots(builder);
    match builder.build() {
        Ok(client) => Some(client),
        Err(e) => {
            tracing::debug!(error = %e, "telemetry client unavailable");
            None
        }
    }
}

/// Android's own CA store. Newer releases keep it in the Conscrypt APEX; the
/// classic location is still populated on older ones.
#[cfg(target_os = "android")]
fn android_system_roots(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    add_pem_roots(
        builder,
        &[
            "/apex/com.android.conscrypt/cacerts",
            "/system/etc/security/cacerts",
        ],
    )
    .0
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
const PEM_CERT_MARKER: &[u8] = b"-----BEGIN CERTIFICATE-----";

/// Trust every PEM certificate in the first directory that has any.
/// Compiled on every target so host tests cover what Android runs.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn add_pem_roots(
    mut builder: reqwest::ClientBuilder,
    dirs: &[&str],
) -> (reqwest::ClientBuilder, usize) {
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut added = 0;
        for entry in entries.flatten() {
            let Ok(pem) = std::fs::read(entry.path()) else {
                continue;
            };
            // reqwest parses lazily, so a stray non-certificate file would
            // only surface as a failed `build()` and no client at all.
            if !pem
                .windows(PEM_CERT_MARKER.len())
                .any(|w| w == PEM_CERT_MARKER)
            {
                continue;
            }
            if let Ok(cert) = reqwest::Certificate::from_pem(&pem) {
                builder = builder.add_root_certificate(cert);
                added += 1;
            }
        }
        if added > 0 {
            return (builder, added);
        }
    }
    (builder, 0)
}

/// Load a previously fetched rules document from `data_dir`, if it's still
/// valid. Local only; runs whatever the telemetry setting is.
pub fn load_cached_support_rules(state: &AppState) {
    let path = state.data_dir.join(SUPPORT_CACHE_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    match parse_support_rules(&text) {
        Ok(rules) if not_older_than_bundled(&rules) => state.set_support_rules(Arc::new(rules)),
        Ok(_) => tracing::debug!("ignoring cached support rules older than this build's"),
        Err(e) => tracing::debug!(error = %e, "ignoring cached support rules"),
    }
}

/// A rules document dated before the ones this build shipped with is stale:
/// an app update that corrects a tier must not be undone by an old cache or
/// an out-of-date server. Dates are compared as dates; a missing or malformed
/// one is older than any.
fn not_older_than_bundled(rules: &SupportRules) -> bool {
    let bundled = crate::commands::loader::embedded_support_rules();
    match (
        crate::engine::support::support_rules_date(&rules.updated),
        crate::engine::support::support_rules_date(&bundled.updated),
    ) {
        (Some(fetched), Some(bundled)) => fetched >= bundled,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

/// Replace `path` with `text` without ever leaving a partial file.
fn write_atomically(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map(drop).map_err(|e| e.error)
}

/// Fetch the current rules from the report server and cache them. Only when
/// reports are on: turning them off means the app doesn't contact that
/// server at all. Any failure keeps the rules already loaded.
///
/// Returns whether the rules changed, so the caller can tell the UI to
/// re-list devices.
pub async fn refresh_support_rules(state: &AppState) -> bool {
    let Some((text, rules, generation)) = state.telemetry.fetch_support_rules().await else {
        return false;
    };
    if !not_older_than_bundled(&rules) || *state.support_rules() == rules {
        return false;
    }
    let applied = state.telemetry.apply_if_current(generation, || {
        state.set_support_rules(Arc::new(rules));
    });
    // Cached only once applied, and written off the telemetry lock and off
    // the async runtime.
    if applied {
        let path = state.data_dir.join(SUPPORT_CACHE_FILE);
        let written = tokio::task::spawn_blocking(move || write_atomically(&path, &text)).await;
        match written {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::debug!(error = %e, "could not cache support rules"),
            Err(e) => tracing::debug!(error = %e, "could not cache support rules"),
        }
    }
    applied
}

/// Event emitted when fetched support rules replaced the ones in use. Both
/// frontends re-list devices on it, so a tier shown before the fetch landed
/// doesn't linger until the next manual refresh.
pub const SUPPORT_TIERS_UPDATED: &str = "support-tiers-updated";

/// Refresh the support rules in the background and notify the UI if they
/// changed. Used at startup and when the user turns reports back on.
pub fn spawn_support_refresh<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    use tauri::{Emitter, Manager};
    tauri::async_runtime::spawn(async move {
        let changed = refresh_support_rules(app.state::<AppState>().inner()).await;
        if changed {
            let _ = app.emit(SUPPORT_TIERS_UPDATED, ());
        }
    });
}

/// Report Rust panics, then hand them to whatever hook was there before.
/// Never blocks: if the panic happened while the queue was locked on this
/// thread, the report is skipped.
pub fn install_panic_hook(telemetry: Arc<Telemetry>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut inner) = telemetry.inner.try_lock() {
            let payload = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_string());
            let location = info
                .location()
                .map(|l| format!(" at {}:{}", l.file(), l.line()))
                .unwrap_or_default();
            telemetry.record_error_locked(
                &mut inner,
                TelemetryAction::Other,
                None,
                "panic",
                &format!("{payload}{location}"),
            );
        }
        previous(info);
    }));
}

/// How long a user-initiated upload may take: a slow uplink sends 300 KiB.
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// What the server answered to an upload the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadReceipt {
    /// The report number, when the server gave one.
    pub id: Option<u64>,
}

/// Post a Send logs or bug report body to `url`. The error is the message
/// the user sees: why it failed, never the URL.
pub async fn post_upload(
    client: &reqwest::Client,
    url: &str,
    kind: crate::engine::bug_report::UploadKind,
    body: String,
) -> Result<UploadReceipt, String> {
    use crate::engine::bug_report::{receipt_id, refusal_message};
    let noun = kind.noun();
    let response = client
        .post(url)
        .timeout(UPLOAD_TIMEOUT)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("{noun} failed: {}", without_url(e)))?;
    let status = response.status();
    // The answer is a few bytes of JSON; an unreadable one costs only the
    // report number.
    let text = response.text().await.unwrap_or_default();
    if status.is_success() {
        Ok(UploadReceipt {
            id: receipt_id(&text),
        })
    } else {
        Err(refusal_message(kind, status.as_u16(), &text))
    }
}

/// reqwest errors name the URL; the user needs the reason.
fn without_url(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "the request timed out.".to_string()
    } else if e.is_connect() {
        "couldn't reach the server. Check your internet connection.".to_string()
    } else {
        e.without_url().to_string()
    }
}

/// The phone's maker and model (`Google Pixel 10 Pro`), for the phone app's
/// bug report. `None` anywhere else, and whenever Android doesn't say.
pub fn host_device_model() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        let prop = |name: &str| {
            std::process::Command::new("getprop")
                .arg(name)
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_string())
        };
        device_model_from(
            prop("ro.product.manufacturer").as_deref(),
            prop("ro.product.model").as_deref(),
        )
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// A model name the phone reported, kept only when it reads as one: short,
/// printable, with the maker in front unless the model already starts with it.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn device_model_from(manufacturer: Option<&str>, model: Option<&str>) -> Option<String> {
    let clean = |s: Option<&str>| {
        s.map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 40
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || " -_.+()".contains(c))
            })
            .map(str::to_string)
    };
    let model = clean(model)?;
    match clean(manufacturer) {
        Some(maker) if !model.to_lowercase().starts_with(&maker.to_lowercase()) => {
            Some(format!("{maker} {model}"))
        }
        _ => Some(model),
    }
}

/// `android 15`, `macos 15.1`, `windows`, `linux`. Version detail only where
/// the OS publishes it without spawning a console or reading anything
/// personal.
pub fn host_os() -> String {
    #[cfg(target_os = "android")]
    {
        let release = std::process::Command::new("getprop")
            .arg("ro.build.version.release")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.len() < 16);
        match release {
            Some(r) => format!("android {r}"),
            None => "android".to_string(),
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
            .ok()
            .and_then(|plist| macos_product_version(&plist))
            .map(|v| format!("macos {v}"))
            .unwrap_or_else(|| "macos".to_string())
    }
    #[cfg(not(any(target_os = "android", target_os = "macos")))]
    {
        std::env::consts::OS.to_string()
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn macos_product_version(plist: &str) -> Option<String> {
    let after_key = plist.split("<key>ProductVersion</key>").nth(1)?;
    let value = after_key
        .trim_start()
        .strip_prefix("<string>")?
        .split("</string>")
        .next()?
        .trim();
    (!value.is_empty() && value.len() < 16 && value.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::telemetry::EventKind;
    use crate::engine::types::{ConnectionType, DeviceProperties, DeviceStatus};
    use crate::engine::{DeviceType, SupportInfo, SupportTier, TvEvidence};
    use pretty_assertions::assert_eq;

    fn config(base: Option<&str>) -> TelemetryConfig {
        TelemetryConfig {
            base_url: base.map(str::to_string),
            app: AppKind::Mobile,
            app_version: "0.1.0".into(),
            os: "android 15".into(),
            test_build: None,
        }
    }

    #[test]
    fn a_release_build_has_no_test_marker_and_only_ci_test_packages_set_one() {
        // `cargo test` and release builds are compiled without it.
        assert_eq!(build_test_marker(), None);
        assert_eq!(normalize_test_marker(None), None);
        assert_eq!(normalize_test_marker(Some("  ")), None);
        assert_eq!(normalize_test_marker(Some("abc def")), None);
        assert_eq!(
            normalize_test_marker(Some("4f156e4c0ffee1234567890abcdef0123456789a")),
            Some("4f156e4".into())
        );
        assert_eq!(
            normalize_test_marker(Some("4f156e4")),
            Some("4f156e4".into())
        );
        assert_eq!(
            normalize_test_marker(Some(
                "1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-pr-2222222bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            )),
            Some("1111111 (merge commit; PR head 2222222)".into()),
            "the commit built, then the PR head"
        );
        assert_eq!(
            normalize_test_marker(Some(
                "1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-pr-1111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            )),
            Some("1111111".into()),
            "a branch build is its own head"
        );
        let workflows = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.github/workflows");
        let release = std::fs::read_to_string(format!("{workflows}/v2-release.yml")).unwrap();
        assert!(
            !release.contains(TEST_BUILD_ENV),
            "release builds must never be marked as test builds"
        );
        let tests = std::fs::read_to_string(format!("{workflows}/v2-tests.yml")).unwrap();
        assert_eq!(
            tests.matches(&format!("{TEST_BUILD_ENV}:")).count(),
            2,
            "both native test package jobs (macOS, and Linux/Windows) mark their builds"
        );
    }

    #[test]
    fn a_test_build_sends_logs_marked_dev_but_never_automatic_reports() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(
            TelemetryConfig {
                app: AppKind::Desktop,
                app_version: "2.5.0".into(),
                test_build: Some("4f156e4".into()),
                ..config(Some("https://t.example"))
            },
            dir.path(),
        );
        let settings = hub.settings();
        assert!(!settings.enabled, "reports are off in a test build");
        assert!(settings.available);
        assert!(settings.notice_seen, "no reports, so no notice");
        assert_eq!(settings.test_build.as_deref(), Some("4f156e4"));
        assert_eq!(
            settings.support_id.as_deref(),
            Some(hub.install_id().as_str()),
            "the id its log uploads carry"
        );
        assert!(!hub.is_active());
        assert!(hub.set_enabled(true).is_err());
        assert!(!hub.settings().enabled);
        hub.device_profiled(&shield("192.0.2.1:5555", "SERIAL1"));
        assert!(hub.lock().queue.is_empty(), "nothing is queued for upload");
        let target = hub.upload_target().unwrap();
        assert_eq!(target.app_version, "2.5.0-dev");
        assert_eq!(target.test_build.as_deref(), Some("4f156e4"));
        assert_eq!(dev_version("2.6.0-beta.2"), "2.6.0-dev");
    }

    #[test]
    fn a_test_build_still_scrubs_every_identifier_it_saw_from_send_logs() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(
            TelemetryConfig {
                app: AppKind::Desktop,
                test_build: Some("4f156e4".into()),
                ..config(Some("https://t.example"))
            },
            dir.path(),
        );
        // Letters-only serials and a name not in `name=` form are exactly
        // what the generic redaction rules miss.
        let mut tv = shield("QWERTYUIOPAS", "QWERTYUIOPAS");
        tv.properties.as_mut().unwrap().friendly_name = Some("Grandma Den TV".into());
        hub.device_profiled(&tv);
        hub.note_transport("ZXCVBNMLKJHG");
        assert!(hub.lock().queue.is_empty(), "nothing reported");
        let known = hub.known_identifiers();
        for id in ["QWERTYUIOPAS", "Grandma Den TV", "ZXCVBNMLKJHG"] {
            assert!(known.iter().any(|k| k == id), "{id} missing from {known:?}");
        }
        let known: Vec<&str> = known.iter().map(String::as_str).collect();
        let text = crate::engine::log_redact::redact_text(
            "profiled QWERTYUIOPAS (Grandma Den TV); unauthorized ZXCVBNMLKJHG",
            &crate::engine::log_redact::Scrub {
                known: &known,
                words: &[],
            },
            4096,
        );
        for id in ["QWERTYUIOPAS", "Grandma Den TV", "ZXCVBNMLKJHG"] {
            assert!(!text.contains(id), "{text}");
        }
        // A build without an endpoint can't upload, so it keeps nothing.
        let none = Telemetry::new(
            TelemetryConfig {
                test_build: Some("4f156e4".into()),
                ..config(None)
            },
            tempfile::tempdir().unwrap().path(),
        );
        none.note_transport("ZXCVBNMLKJHG");
        assert!(none.known_identifiers().is_empty());
    }

    #[test]
    fn a_release_build_reports_and_uploads_exactly_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(
            TelemetryConfig {
                app: AppKind::Desktop,
                app_version: "2.5.0".into(),
                ..config(Some("https://t.example"))
            },
            dir.path(),
        );
        let settings = hub.settings();
        assert!(settings.enabled && settings.available);
        assert_eq!(settings.test_build, None);
        assert!(serde_json::to_value(&settings)
            .unwrap()
            .get("test_build")
            .is_none());
        assert!(hub.is_active());
        let target = hub.upload_target().unwrap();
        assert_eq!(target.app_version, "2.5.0");
        assert_eq!(target.test_build, None);
    }

    fn shield(serial: &str, hardware_id: &str) -> Device {
        Device {
            id: 1,
            serial: serial.into(),
            name: "Bedroom TV".into(),
            model: "Shield TV Pro (2019)".into(),
            device_type: DeviceType::Shield,
            tv_evidence: TvEvidence::Tv,
            status: DeviceStatus::Device,
            connection: ConnectionType::Network,
            properties: Some(DeviceProperties {
                friendly_name: Some("Bedroom TV".into()),
                manufacturer: "NVIDIA".into(),
                brand: "NVIDIA".into(),
                model: "SHIELD Android TV".into(),
                device_codename: "mdarcy".into(),
                sdk_level: "30".into(),
                android_release: "11".into(),
                serial_number: hardware_id.into(),
                ..Default::default()
            }),
            support: SupportInfo {
                tier: SupportTier::FullySupported,
                note: Some("n".into()),
            },
        }
    }

    #[test]
    fn first_launch_is_on_with_a_v4_install_id_that_persists() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        let s = hub.settings();
        assert!(s.enabled && s.available && !s.notice_seen);
        let id = hub.install_id();
        assert_eq!(uuid::Uuid::parse_str(&id).unwrap().get_version_num(), 4);
        let again = Telemetry::new(config(Some("https://t.example")), dir.path());
        assert_eq!(again.install_id(), id);
    }

    #[test]
    fn a_build_without_an_endpoint_records_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(None), dir.path());
        assert!(!hub.settings().available);
        hub.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        hub.record_action(TelemetryAction::Disable, None, false, Some("x"), Some("y"));
        hub.record_error(TelemetryAction::Other, None, "panic", "boom");
        assert!(hub.queued().is_empty());
        assert!(!Telemetry::disabled().settings().available);
    }

    #[test]
    fn opting_out_discards_the_queue_and_opting_in_rotates_the_id() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        let first_id = hub.install_id();
        hub.record_action(TelemetryAction::Scan, None, true, None, None);
        assert_eq!(hub.queued().len(), 1);

        assert!(!hub.set_enabled(false).unwrap().enabled);
        assert!(hub.queued().is_empty());
        hub.record_action(TelemetryAction::Scan, None, true, None, None);
        assert!(hub.queued().is_empty(), "nothing is recorded while off");
        // The choice survives a restart.
        assert!(
            !Telemetry::new(config(Some("https://t.example")), dir.path())
                .settings()
                .enabled
        );

        assert!(hub.set_enabled(true).unwrap().enabled);
        assert_ne!(hub.install_id(), first_id);
        // Re-sending the current setting is not a toggle.
        let id = hub.install_id();
        hub.set_enabled(true).unwrap();
        assert_eq!(hub.install_id(), id);
    }

    #[test]
    fn device_seen_once_per_tv_per_session_without_identifiers() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        // Same TV reached a second way.
        hub.device_profiled(&shield(
            "adb-1324619053514-x._adb-tls-connect._tcp",
            "1324619053514",
        ));
        // A TV with no readable id is keyed by its transport.
        hub.device_profiled(&shield("10.0.0.3:5555", ""));
        hub.device_profiled(&shield("10.0.0.3:5555", ""));
        let events = hub.queued();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|e| e.kind == EventKind::DeviceSeen));
        // The random install id is hex and can contain "adb-" by chance.
        let devices: Vec<_> = events.iter().map(|e| &e.device).collect();
        let text = serde_json::to_string(&devices).unwrap();
        for secret in ["1324619053514", "10.0.0", "Bedroom", "adb-"] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
    }

    #[test]
    fn actions_describe_the_profiled_tv() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.device_profiled(&shield("10.0.0.2:5555", "1"));
        hub.record_action(
            TelemetryAction::Uninstall,
            Some("10.0.0.2:5555"),
            false,
            Some("pm_failure"),
            Some("Failure [DELETE_FAILED_INTERNAL_ERROR] for com.example.private"),
        );
        let e = hub.queued().pop().unwrap();
        assert_eq!(e.kind, EventKind::ActionResult);
        assert_eq!(e.device.unwrap().model, "SHIELD Android TV");
        assert_eq!(e.error_code.as_deref(), Some("pm_failure"));
        assert_eq!(
            e.message.as_deref(),
            Some("Failure [DELETE_FAILED_INTERNAL_ERROR] for <pkg>")
        );
    }

    #[test]
    fn error_reports_are_rate_limited() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        for _ in 0..20 {
            hub.record_error(TelemetryAction::Other, None, "same_code", "m");
        }
        assert_eq!(hub.queued().len(), REPEATS_PER_CODE as usize);
        for i in 0..20 {
            hub.record_error(TelemetryAction::Other, None, &format!("code_{i}"), "m");
        }
        assert_eq!(hub.queued().len(), ERRORS_PER_MINUTE as usize);
    }

    #[test]
    fn queue_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        for _ in 0..(MAX_QUEUE + 50) {
            hub.record_action(TelemetryAction::Scan, None, true, None, None);
        }
        assert_eq!(hub.queued().len(), MAX_QUEUE);
    }

    #[test]
    fn an_unreadable_setting_is_treated_as_opted_out() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SETTINGS_FILE), "{not json").unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        let s = hub.settings();
        assert!(!s.enabled && s.notice_seen);
        // A readable choice with a bad id keeps the choice and gets a new id.
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"enabled":false,"install_id":"1324619053514"}"#,
        )
        .unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        assert!(!hub.settings().enabled);
        assert!(uuid::Uuid::parse_str(&hub.install_id()).is_ok());
    }

    #[test]
    fn a_failed_save_is_reported_but_opt_out_still_applies_now() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.record_action(TelemetryAction::Scan, None, true, None, None);
        // Make the save fail: the temp file's name is taken by a directory.
        std::fs::create_dir(dir.path().join("telemetry.json.tmp")).unwrap();
        assert!(hub.set_enabled(false).is_err());
        assert!(!hub.settings().enabled);
        assert!(hub.queued().is_empty());
    }

    #[test]
    fn known_transports_are_scrubbed_from_messages() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.note_transport("ABCDEFABCDEF");
        hub.device_profiled(&shield("10.0.0.2:5555", "HWIDNODIGITS"));
        hub.record_error(
            TelemetryAction::Other,
            None,
            "not_connected",
            "device_profile: device ABCDEFABCDEF not found; HWIDNODIGITS gone",
        );
        hub.record_action(
            TelemetryAction::Connect,
            Some("QQQQRRRRSSSS"),
            false,
            None,
            Some("QQQQRRRRSSSS refused"),
        );
        let text = serde_json::to_string(&hub.queued()).unwrap();
        for secret in ["ABCDEFABCDEF", "HWIDNODIGITS", "QQQQRRRRSSSS"] {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
    }

    #[test]
    fn base_url_must_be_https_or_loopback_and_loses_its_trailing_slash() {
        assert_eq!(
            normalize_base_url(Some(" https://t.example/ ")),
            Some("https://t.example".into())
        );
        assert_eq!(normalize_base_url(Some("")), None);
        assert_eq!(normalize_base_url(Some("ftp://x")), None);
        assert_eq!(normalize_base_url(Some("https://")), None);
        assert_eq!(
            normalize_base_url(Some("http://telemetry.example.com")),
            None
        );
        assert_eq!(
            normalize_base_url(Some("http://127.0.0.1.example.com")),
            None
        );
        assert_eq!(
            normalize_base_url(Some("http://127.0.0.1:8787/")),
            Some("http://127.0.0.1:8787".into())
        );
        assert_eq!(
            normalize_base_url(Some("http://localhost:8787")),
            Some("http://localhost:8787".into())
        );
        assert_eq!(normalize_base_url(None), None);
    }

    #[test]
    fn pem_roots_skip_missing_dirs_and_non_certificates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("junk.0"), "not a certificate").unwrap();
        let path = dir.path().to_str().unwrap();
        let (builder, added) = add_pem_roots(reqwest::Client::builder(), &["/nonexistent", path]);
        assert_eq!(added, 0);
        assert!(builder.build().is_ok());
    }

    #[test]
    fn macos_version_parses_from_system_version_plist() {
        let plist = "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>15.1</string>\n</dict>";
        assert_eq!(macos_product_version(plist), Some("15.1".into()));
        assert_eq!(macos_product_version("<dict></dict>"), None);
    }

    /// One HTTP request, read off a real socket, so the uploader is proven
    /// end to end: batching, the path, the body and the opt-out gate.
    async fn capture_one_post(listener: tokio::net::TcpListener) -> (String, String) {
        answer_one_post(
            listener,
            "HTTP/1.1 204 No Content\r\ncontent-length: 0\r\n\r\n".to_string(),
        )
        .await
    }

    /// [`capture_one_post`], answering with `response`.
    async fn answer_one_post(
        listener: tokio::net::TcpListener,
        response: String,
    ) -> (String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = sock.read(&mut chunk).await.unwrap();
            buf.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buf).to_string();
            if let Some(split) = text.find("\r\n\r\n") {
                let head = text[..split].to_ascii_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map(|v| v.trim().parse().unwrap())
                    .unwrap_or(0);
                if buf.len() >= split + 4 + len {
                    sock.write_all(response.as_bytes()).await.unwrap();
                    let request_line = text.lines().next().unwrap().to_string();
                    return (request_line, text[split + 4..].to_string());
                }
            }
            if n == 0 {
                panic!("connection closed early");
            }
        }
    }

    fn json_response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn a_bug_report_upload_returns_its_number_or_the_refusal() {
        use crate::engine::bug_report::UploadKind;
        let client = reqwest::Client::new();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/diagnostics", listener.local_addr().unwrap());
        let server = tokio::spawn(answer_one_post(
            listener,
            json_response("201 Created", r#"{"ok":true,"id":17,"bytes":5}"#),
        ));
        let receipt = post_upload(&client, &url, UploadKind::Bug, r#"{"schema":2}"#.into())
            .await
            .unwrap();
        assert_eq!(receipt.id, Some(17));
        let (request_line, body) = server.await.unwrap();
        assert_eq!(request_line, "POST /v1/diagnostics HTTP/1.1");
        assert_eq!(body, r#"{"schema":2}"#);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/diagnostics", listener.local_addr().unwrap());
        let server = tokio::spawn(answer_one_post(
            listener,
            json_response("429 Too Many Requests", r#"{"error":"upload_daily_cap"}"#),
        ));
        let err = post_upload(&client, &url, UploadKind::Bug, "{}".into())
            .await
            .unwrap_err();
        server.await.unwrap();
        assert!(err.starts_with("Bug report limit reached"), "{err}");
        assert!(!err.contains("127.0.0.1"), "{err}");
    }

    #[test]
    fn a_phone_model_is_kept_only_when_it_reads_as_one() {
        assert_eq!(
            device_model_from(Some("Google"), Some("Pixel 10 Pro")).as_deref(),
            Some("Google Pixel 10 Pro")
        );
        assert_eq!(
            device_model_from(Some("samsung"), Some("SM-S918B")).as_deref(),
            Some("samsung SM-S918B")
        );
        assert_eq!(
            device_model_from(Some("OnePlus"), Some("OnePlus 12")).as_deref(),
            Some("OnePlus 12")
        );
        assert_eq!(device_model_from(Some("Google"), Some("")), None);
        assert_eq!(device_model_from(None, Some("Bryan's phone\n")), None);
        assert_eq!(
            device_model_from(Some("x\u{1b}[31m"), Some("Pixel 9")).as_deref(),
            Some("Pixel 9")
        );
    }

    #[tokio::test]
    async fn flush_posts_the_batch_to_v1_events() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some(&base)), dir.path());
        hub.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        hub.record_action(
            TelemetryAction::Disable,
            Some("10.0.0.2:5555"),
            true,
            None,
            None,
        );

        let server = tokio::spawn(capture_one_post(listener));
        hub.flush().await;
        let (request_line, body) = server.await.unwrap();
        assert_eq!(request_line, "POST /v1/events HTTP/1.1");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        let events = v["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["kind"], "device_seen");
        assert_eq!(events[0]["app"], "mobile");
        assert_eq!(events[1]["action"], "disable");
        assert!(!body.contains("1324619053514"));
        assert!(hub.queued().is_empty());
    }

    #[test]
    fn rule_dates_compare_as_dates_and_a_bad_date_is_stale() {
        let bundled = crate::commands::loader::embedded_support_rules();
        assert!(crate::engine::support::support_rules_date(&bundled.updated).is_some());
        let with = |updated: &str| SupportRules {
            schema: 1,
            updated: updated.into(),
            rules: Vec::new(),
        };
        assert!(not_older_than_bundled(&with("2999-01-01T00:00:00.000Z")));
        assert!(not_older_than_bundled(&with(&bundled.updated)));
        assert!(!not_older_than_bundled(&with("2000-01-01T00:00:00Z")));
        // As text, "9" sorts after any real year.
        assert!(!not_older_than_bundled(&with("9")));
        assert!(!not_older_than_bundled(&with("")));
    }

    #[test]
    fn the_support_cache_is_replaced_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SUPPORT_CACHE_FILE);
        write_atomically(&path, "first").unwrap();
        write_atomically(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_cache_older_than_the_bundled_rules_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(
            Arc::new(crate::commands::test_support::MockAdb::default()),
            crate::engine::AppListBundle::default(),
            dir.path().to_path_buf(),
        );
        let bundled = crate::commands::loader::embedded_support_rules();
        let stale = r#"{"schema":1,"updated":"2000-01-01","rules":[{"match":{"manufacturer":"NVIDIA"},"tier":"beta","note":"old"}]}"#;
        std::fs::write(dir.path().join(SUPPORT_CACHE_FILE), stale).unwrap();
        load_cached_support_rules(&state);
        assert_eq!(*state.support_rules(), *bundled);

        let newer = r#"{"schema":1,"updated":"2999-01-01","rules":[{"match":{"manufacturer":"NVIDIA"},"tier":"beta","note":"new"}]}"#;
        std::fs::write(dir.path().join(SUPPORT_CACHE_FILE), newer).unwrap();
        load_cached_support_rules(&state);
        assert_eq!(state.support_rules().updated, "2999-01-01");
    }

    #[test]
    fn rules_are_not_applied_after_an_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        let generation = hub.lock().generation;
        hub.set_enabled(false).unwrap();
        let mut applied = false;
        assert!(!hub.apply_if_current(generation, || applied = true));
        assert!(!applied);
    }

    #[tokio::test]
    async fn opting_out_cancels_a_pending_support_fetch() {
        // A server that accepts and never answers: the GET stays pending
        // until the opt-out cancels it.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let _hold = tokio::spawn(async move {
            let (_sock, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some(&base)), dir.path());
        let fetch = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move { hub.fetch_support_rules().await.map(|(_, r, _)| r) })
        };
        tokio::time::sleep(Duration::from_millis(200)).await;
        hub.set_enabled(false).unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), fetch)
            .await
            .expect("the opt-out ends the fetch")
            .unwrap();
        assert!(result.is_none());
    }

    fn desktop(base: Option<&str>) -> TelemetryConfig {
        TelemetryConfig {
            app: AppKind::Desktop,
            ..config(base)
        }
    }

    #[test]
    fn the_support_id_is_the_install_id_only_while_reporting() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        let id = hub.install_id();
        assert_eq!(hub.settings().support_id.as_deref(), Some(id.as_str()));

        hub.set_enabled(false).unwrap();
        assert_eq!(hub.settings().support_id, None);
        // Send logs still works while off, under the current id, and
        // doesn't mint a new one.
        let target = hub.upload_target().unwrap();
        assert_eq!(target.install_id, id);
        assert_eq!(target.url, "https://t.example/v1/diagnostics");
        assert_eq!(hub.install_id(), id);

        // Back on is a new, unlinkable id, and that's the one shown.
        hub.set_enabled(true).unwrap();
        let fresh = hub.settings().support_id.unwrap();
        assert_ne!(fresh, id);
        assert_eq!(uuid::Uuid::parse_str(&fresh).unwrap().get_version_num(), 4);

        let none = Telemetry::new(config(None), dir.path());
        assert_eq!(none.settings().support_id, None);
        assert!(none.upload_target().is_none());
        assert_eq!(Telemetry::disabled().settings().support_id, None);
    }

    #[test]
    fn the_changed_notice_shows_once_more_to_people_still_reporting() {
        let dir = tempfile::tempdir().unwrap();
        // Written by a version before the notice changed.
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"enabled":true,"install_id":"7d0b0b9e-1f43-4e43-9b47-3a5d6f0f9c11","notice_seen":true}"#,
        )
        .unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        assert!(!hub.settings().notice_seen);
        assert!(hub.dismiss_notice().unwrap().notice_seen);
        let again = Telemetry::new(config(Some("https://t.example")), dir.path());
        assert!(again.settings().notice_seen, "dismissal survives a restart");

        // Someone who opted out is sent nothing new, so isn't asked again.
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"enabled":false,"install_id":"7d0b0b9e-1f43-4e43-9b47-3a5d6f0f9c11","notice_seen":true}"#,
        )
        .unwrap();
        let off = Telemetry::new(config(Some("https://t.example")), dir.path());
        assert!(off.settings().notice_seen);
        // Turning reports on from the setting is reading that same text.
        assert!(off.set_enabled(true).unwrap().notice_seen);
    }

    #[test]
    fn diagnostics_are_limited_and_once_per_stuck_transport() {
        use crate::engine::telemetry_diag::{AdbSource, DiagReason};
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.set_adb_facts(AdbDiag {
            source: AdbSource::Builtin,
            version: None,
            tools: None,
            server: None,
            server_error: None,
        });
        for _ in 0..3 {
            hub.record_diagnostic(
                DiagReason::DeviceDetailsEmpty,
                Some("10.0.0.2:5555"),
                Some("10.0.0.2:5555|unauthorized"),
                Diag::default(),
            );
        }
        let events = hub.queued();
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!(e.kind, EventKind::Diagnostic);
        assert_eq!(e.error_code.as_deref(), Some("device_details_empty"));
        assert_eq!(e.action, Some(TelemetryAction::Connect));
        assert_eq!(e.ok, None);
        assert_eq!(
            e.diag.as_ref().unwrap().adb.as_ref().unwrap().source,
            AdbSource::Builtin
        );
        let text = serde_json::to_string(&events).unwrap();
        assert!(!text.contains("10.0.0.2"), "{text}");

        for _ in 0..50 {
            hub.record_diagnostic(DiagReason::ScanEmpty, None, None, Diag::default());
        }
        assert_eq!(
            hub.queued().len(),
            1 + DIAGNOSTIC_REPEATS_PER_REASON as usize
        );

        hub.set_enabled(false).unwrap();
        hub.record_diagnostic(DiagReason::DiscoverEmpty, None, None, Diag::default());
        assert!(hub.queued().is_empty());
    }

    #[test]
    fn ordinary_diagnostics_cannot_hide_auth_reports_and_opt_out_still_applies() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        for reason in [
            DiagReason::ScanEmpty,
            DiagReason::DiscoverEmpty,
            DiagReason::DeviceDetailsEmpty,
        ] {
            for _ in 0..20 {
                hub.record_diagnostic(reason, None, None, Diag::default());
            }
        }
        let count = hub.queued().len();
        hub.record_diagnostic(DiagReason::AdbAuthOffer, None, None, Diag::default());
        hub.record_diagnostic(
            DiagReason::AdbAuthReauthorization,
            None,
            None,
            Diag::default(),
        );
        assert_eq!(hub.queued().len(), count + 2);
        for _ in 0..20 {
            hub.record_diagnostic(
                DiagReason::AdbAuthResult,
                None,
                Some("routine"),
                Diag::default(),
            );
        }
        assert_eq!(hub.queued().len(), count + 3);
        hub.set_enabled(false).unwrap();
        hub.record_diagnostic(DiagReason::AdbAuthOffer, None, None, Diag::default());
        assert!(hub.queued().is_empty());
    }

    fn drain(hub: &Telemetry) -> Vec<Queued> {
        hub.lock().queue.drain(..).collect()
    }

    fn excerpts(batch: &[Queued]) -> Vec<Option<&str>> {
        batch
            .iter()
            .map(|q| q.event.log_excerpt.as_deref())
            .collect()
    }

    fn fail_connect(hub: &Telemetry, code: &str) {
        hub.record_action(TelemetryAction::Connect, None, false, Some(code), Some("x"));
    }

    /// Drain the queue and attach excerpts as one batch would.
    fn send_batch(hub: &Telemetry) -> Vec<Queued> {
        let mut batch = drain(hub);
        hub.attach_excerpt(&mut batch);
        batch
    }

    fn excerpt_hub(dir: &Path, base: &str) -> Arc<Telemetry> {
        let hub = Telemetry::new(desktop(Some(base)), dir);
        hub.set_excerpt_source(Box::new(|_: &[String]| Some("excerpt".into())));
        hub
    }

    #[test]
    fn one_log_tail_goes_with_the_newest_first_failure_in_a_batch() {
        use crate::engine::telemetry_diag::DiagReason;
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(desktop(Some("https://t.example")), dir.path());
        hub.note_transport("QWERTYUIOPAS");
        hub.set_excerpt_source(Box::new(|known: &[String]| {
            assert!(
                known.iter().any(|k| k == "QWERTYUIOPAS"),
                "known ids reach the redactor"
            );
            Some("excerpt".into())
        }));
        hub.record_action(TelemetryAction::Disable, None, true, None, None);
        fail_connect(&hub, "timeout");
        hub.record_diagnostic(DiagReason::ScanEmpty, None, None, Diag::default());
        hub.record_diagnostic(DiagReason::ScanConnectFailed, None, None, Diag::default());
        hub.record_action(TelemetryAction::Disable, None, true, None, None);
        assert_eq!(
            excerpts(&send_batch(&hub)),
            vec![None, None, None, Some("excerpt"), None]
        );
        // The older connect failure didn't take the scan's tail, so its next
        // occurrence carries its own.
        fail_connect(&hub, "timeout");
        assert_eq!(excerpts(&send_batch(&hub)), vec![Some("excerpt")]);
    }

    #[test]
    fn a_repeat_that_day_goes_without_an_excerpt_even_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = excerpt_hub(dir.path(), "https://t.example");
        fail_connect(&hub, "timeout");
        assert_eq!(excerpts(&send_batch(&hub)), vec![Some("excerpt")]);
        fail_connect(&hub, "timeout");
        let batch = send_batch(&hub);
        assert_eq!(excerpts(&batch), vec![None]);
        assert_eq!(batch[0].event.error_code.as_deref(), Some("timeout"));
        assert_eq!(batch[0].event.message.as_deref(), Some("x"));
        // Unknown failures of different commands are told apart.
        hub.record_error(
            TelemetryAction::Other,
            None,
            "unknown",
            "list_packages: boom",
        );
        assert_eq!(excerpts(&send_batch(&hub)), vec![Some("excerpt")]);
        hub.record_error(TelemetryAction::Other, None, "unknown", "read_props: boom");
        assert_eq!(excerpts(&send_batch(&hub)), vec![Some("excerpt")]);

        hub.persist_ledger();
        let again = excerpt_hub(dir.path(), "https://t.example");
        fail_connect(&again, "timeout");
        assert_eq!(excerpts(&send_batch(&again)), vec![None]);
        fail_connect(&again, "permission_denied");
        assert_eq!(excerpts(&send_batch(&again)), vec![Some("excerpt")]);
    }

    #[test]
    fn the_daily_excerpt_budget_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let hub = excerpt_hub(dir.path(), "https://t.example");
        for i in 0..(EXCERPTS_PER_DAY + 5) {
            fail_connect(&hub, &format!("code_{i}"));
            send_batch(&hub);
        }
        hub.persist_ledger();
        let again = excerpt_hub(dir.path(), "https://t.example");
        fail_connect(&again, "new");
        assert_eq!(excerpts(&send_batch(&again)), vec![None]);
    }

    #[test]
    fn an_empty_log_keeps_the_excerpt_for_the_next_occurrence() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(desktop(Some("https://t.example")), dir.path());
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = Arc::clone(&calls);
        hub.set_excerpt_source(Box::new(move |_: &[String]| {
            (seen.fetch_add(1, Ordering::SeqCst) > 0).then(|| "excerpt".to_string())
        }));
        for expected in [None, Some("excerpt")] {
            fail_connect(&hub, "timeout");
            assert_eq!(excerpts(&send_batch(&hub)), vec![expected]);
        }
    }

    #[tokio::test]
    async fn a_failed_upload_gives_the_excerpt_and_once_a_day_marks_back() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let hub = excerpt_hub(dir.path(), &base);
        hub.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        let empty_read = || {
            hub.record_error(
                TelemetryAction::Other,
                Some("10.0.0.2:5555"),
                "unknown",
                "app_usage_map: dumpsys usagestats reported no usage rows",
            )
        };
        empty_read();
        fail_connect(&hub, "timeout");
        let server = tokio::spawn(answer_one_post(
            listener,
            "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n".to_string(),
        ));
        hub.flush().await;
        let (_, body) = server.await.unwrap();
        assert!(body.contains("\"log_excerpt\":\"excerpt\""), "{body}");
        assert!(body.contains("usage_stats_empty"), "{body}");
        assert!(hub.queued().is_empty());

        // Neither was delivered, so both go again in full, and that survives
        // a restart.
        let again = excerpt_hub(dir.path(), "https://t.example");
        again.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        again.record_error(
            TelemetryAction::Other,
            Some("10.0.0.2:5555"),
            "unknown",
            "app_usage_map: dumpsys usagestats reported no usage rows",
        );
        fail_connect(&again, "timeout");
        let batch = send_batch(&again);
        let codes: Vec<_> = batch
            .iter()
            .map(|q| q.event.error_code.as_deref())
            .collect();
        assert_eq!(
            codes,
            vec![None, Some("usage_stats_empty"), Some("timeout")]
        );
        assert_eq!(excerpts(&batch), vec![None, None, Some("excerpt")]);
    }

    #[tokio::test]
    async fn a_delivered_excerpt_stays_spent() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let hub = excerpt_hub(dir.path(), &base);
        fail_connect(&hub, "timeout");
        let server = tokio::spawn(capture_one_post(listener));
        hub.flush().await;
        let (_, body) = server.await.unwrap();
        assert!(body.contains("\"log_excerpt\":\"excerpt\""), "{body}");
        let again = excerpt_hub(dir.path(), "https://t.example");
        fail_connect(&again, "timeout");
        assert_eq!(excerpts(&send_batch(&again)), vec![None]);
    }

    #[test]
    fn saving_the_ledger_never_undoes_an_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(desktop(Some("https://t.example")), dir.path());
        hub.set_enabled(false).unwrap();
        // The uploader saving the ledger after the opt-out writes the
        // current state, not one it read before.
        hub.lock().ledger_dirty = true;
        hub.persist_ledger();
        let reloaded = Telemetry::new(desktop(Some("https://t.example")), dir.path());
        assert!(!reloaded.settings().enabled);
    }

    #[test]
    fn an_empty_app_list_read_is_a_once_a_day_diagnostic_without_an_excerpt() {
        let dir = tempfile::tempdir().unwrap();
        let hub = excerpt_hub(dir.path(), "https://t.example");
        hub.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        for _ in 0..5 {
            hub.record_error(
                TelemetryAction::Other,
                Some("10.0.0.2:5555"),
                "unknown",
                "app_usage_map: dumpsys usagestats reported no usage rows",
            );
            hub.record_error(
                TelemetryAction::Other,
                Some("10.0.0.2:5555"),
                "unknown",
                "app_storage_map: dumpsys diskstats reported no per-app sizes",
            );
        }
        let batch = send_batch(&hub);
        let kinds: Vec<_> = batch
            .iter()
            .map(|q| (q.event.kind, q.event.error_code.clone().unwrap_or_default()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (EventKind::DeviceSeen, String::new()),
                (EventKind::Diagnostic, "usage_stats_empty".into()),
                (EventKind::Diagnostic, "disk_stats_empty".into()),
            ]
        );
        let usage = &batch[1].event;
        assert_eq!(usage.action, Some(TelemetryAction::Other));
        assert_eq!(usage.message, None);
        assert_eq!(usage.device.as_ref().unwrap().model, "SHIELD Android TV");
        assert_eq!(
            usage.diag.as_ref().unwrap().errors,
            vec!["usage_stats_empty".to_string()]
        );
        assert_eq!(excerpts(&batch), vec![None, None, None]);

        // Still once a day after a restart.
        hub.persist_ledger();
        let again = Telemetry::new(desktop(Some("https://t.example")), dir.path());
        again.device_profiled(&shield("10.0.0.2:5555", "1324619053514"));
        again.record_error(
            TelemetryAction::Other,
            Some("10.0.0.2:5555"),
            "unknown",
            "app_usage_map: dumpsys usagestats reported no usage rows",
        );
        let queued = again.queued();
        assert!(
            queued.iter().all(|e| e.kind == EventKind::DeviceSeen),
            "{queued:?}"
        );

        // A read that failed outright is still an error.
        again.record_error(
            TelemetryAction::Other,
            Some("10.0.0.2:5555"),
            "timeout",
            "app_usage_map: dumpsys usagestats: timed out",
        );
        assert_eq!(again.queued().last().unwrap().kind, EventKind::Error);
    }

    #[test]
    fn error_reports_have_a_daily_ceiling_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let mut sent = 0;
        // Each session is under its own limits; the day as a whole is not.
        for _ in 0..20 {
            let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
            hub.record_error(TelemetryAction::Other, None, "panic", "boom");
            hub.record_error(TelemetryAction::Other, None, "panic", "boom");
            sent += hub.queued().len();
            hub.persist_ledger();
        }
        assert_eq!(sent as u32, ERRORS_PER_DAY);
        // A new kind of error still gets through once.
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.record_error(TelemetryAction::Other, None, "uncaught_error", "x");
        hub.record_error(TelemetryAction::Other, None, "uncaught_error", "x");
        assert_eq!(hub.queued().len(), 1);
    }

    #[test]
    fn repeats_of_one_failure_never_hide_another_with_the_same_code() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        for _ in 0..8 {
            hub.record_error(
                TelemetryAction::Other,
                None,
                "unknown",
                "list_packages: boom",
            );
        }
        assert_eq!(hub.queued().len(), REPEATS_PER_CODE as usize);
        hub.record_error(TelemetryAction::Other, None, "unknown", "read_props: boom");
        let queued = hub.queued();
        assert_eq!(queued.len(), REPEATS_PER_CODE as usize + 1);
        assert!(queued
            .last()
            .unwrap()
            .message
            .as_deref()
            .unwrap()
            .starts_with("read_props"));
    }

    #[test]
    fn the_phone_app_never_sends_an_excerpt() {
        use crate::engine::telemetry_diag::DiagReason;
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.set_excerpt_source(Box::new(|_: &[String]| Some("excerpt".into())));
        hub.record_diagnostic(DiagReason::ScanConnectFailed, None, None, Diag::default());
        let mut batch = drain(&hub);
        assert_eq!(hub.attach_excerpt(&mut batch), None);
        assert_eq!(batch[0].event.log_excerpt, None);
        assert!(hub.excerpt_source.get().is_none());
    }

    #[test]
    fn tv_names_are_scrubbed_from_later_messages() {
        let dir = tempfile::tempdir().unwrap();
        let hub = Telemetry::new(config(Some("https://t.example")), dir.path());
        hub.device_profiled(&shield("10.0.0.2:5555", "1"));
        hub.record_error(
            TelemetryAction::Other,
            None,
            "x",
            "Bedroom TV stopped answering",
        );
        let text = serde_json::to_string(&hub.queued()).unwrap();
        assert!(!text.contains("Bedroom"), "{text}");
    }

    #[tokio::test]
    async fn opted_out_flush_sends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        // Port 9 (discard) on loopback: a send attempt would fail, but the
        // point is that none is made and the queue is gone.
        let hub = Telemetry::new(config(Some("http://127.0.0.1:9")), dir.path());
        hub.record_action(TelemetryAction::Scan, None, true, None, None);
        hub.set_enabled(false).unwrap();
        hub.flush().await;
        assert!(hub.queued().is_empty());
    }
}
