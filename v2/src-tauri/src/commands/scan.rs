//! Network-scan command — matches v1's `Scan-Network` UX.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{stream, stream::BoxStream, StreamExt};
use serde::Serialize;
use tauri::State;

use crate::adb::{
    parse_device_list, parse_mdns_services, scan_subnet_hits, scan_subnet_with_stats,
    subnet_overridden, AdbDriver, MdnsService, SweepStats, ADB_NETWORK_PORT,
};
use atv_optimizer_core::adb::{
    endpoint_preference, native_mdns_services, AdbError, NativeDiscoveryReport, ScanConnectOutcome,
};
use atv_optimizer_core::engine::telemetry_diag::{
    connect_diag, error_codes, sweep_diag, DiagReason, Gateway,
};
use atv_optimizer_core::engine::types::DeviceStatus;
use atv_optimizer_core::telemetry::Telemetry;

use super::AppState;

#[derive(Serialize)]
pub struct ScanResult {
    /// First three octets of the scanned /24 (e.g. "192.168.42"), or `null`
    /// if the gateway couldn't be detected.
    pub subnet: Option<String>,
    /// IPs that answered on the ADB port.
    pub found: Vec<String>,
    /// Endpoints whose exact transport was verified ready after connection.
    pub connected: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<String>,
    /// IPs the daemon reached but that haven't authorized this computer's ADB
    /// key — the device shows a debugging authorization prompt and registers
    /// as `unauthorized` in the device list.
    pub unauthorized: Vec<String>,
    /// IPs that responded to the port probe but `adb connect` failed.
    pub failed: Vec<String>,
    /// Devices advertising only an Android 11+ *pairing* service. These cannot
    /// be connected to until the user enters the 6-digit code from the TV, so
    /// they are reported separately rather than counted as failures. Each
    /// entry is the pairing `host:port` to type into Pair PIN.
    pub needs_pairing: Vec<String>,
    /// Human-readable summary line — useful diagnostic for the UI.
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_discovery: Option<NativeDiscoveryReport>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum ConnectOutcome {
    Connected,
    /// Device reachable but this host's ADB key isn't approved yet. The
    /// device is still added to `adb devices` (as `unauthorized`), so this
    /// is "waiting on the user", not a failure — and retrying won't help.
    Unauthorized,
    Failed,
}

/// Classify `adb connect <target>` output. Detection is text-based on the
/// combined streams rather than the exit code, since `adb connect` exits 0
/// even on "failed to authenticate" / "failed to connect" with current
/// platform-tools, and exit-code conventions vary across versions.
pub(crate) fn classify_connect_output(combined: &str) -> ConnectOutcome {
    let s = combined.to_lowercase();
    if s.contains("failed to authenticate") {
        ConnectOutcome::Unauthorized
    } else if s.contains("connected to") && !s.contains("failed") && !s.contains("cannot") {
        ConnectOutcome::Connected
    } else {
        ConnectOutcome::Failed
    }
}

struct ConnectAttempt {
    outcome: ConnectOutcome,
    detail: String,
}

impl ConnectAttempt {
    fn failed(detail: impl Into<String>) -> Self {
        Self {
            outcome: ConnectOutcome::Failed,
            detail: bounded_detail(&detail.into()),
        }
    }
}

async fn verify_target(adb: &dyn AdbDriver, target: &str) -> ConnectAttempt {
    match adb.raw(&["-s", target, "get-state"]).await {
        Ok(out) if out.success() && out.stdout.trim() == "device" => ConnectAttempt {
            outcome: ConnectOutcome::Connected,
            detail: String::new(),
        },
        Ok(out) => {
            let combined = out.combined();
            if out.stdout.trim() == "unauthorized" || reports_unauthorized(&combined) {
                ConnectAttempt {
                    outcome: ConnectOutcome::Unauthorized,
                    detail: String::new(),
                }
            } else {
                let detail = if combined.trim().is_empty() {
                    "empty get-state response"
                } else {
                    combined.trim()
                };
                ConnectAttempt::failed(if out.success() {
                    format!("ADB did not confirm readiness: {detail}")
                } else {
                    format!("Readiness check exited {:?}: {detail}", out.exit_code)
                })
            }
        }
        Err(error) => {
            let detail = error.to_string();
            if reports_unauthorized(&detail) {
                ConnectAttempt {
                    outcome: ConnectOutcome::Unauthorized,
                    detail: String::new(),
                }
            } else {
                ConnectAttempt::failed(format!("Readiness check failed: {detail}"))
            }
        }
    }
}

fn reports_unauthorized(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("failed to authenticate")
        || text.contains("device unauthorized")
        || text.contains("device is unauthorized")
}

async fn adb_connect(adb: &dyn AdbDriver, target: &str) -> ConnectAttempt {
    let combined = match adb.raw(&["connect", target]).await {
        Ok(out) => out.combined(),
        Err(error) => {
            let detail = error.to_string();
            return if reports_unauthorized(&detail) {
                ConnectAttempt {
                    outcome: ConnectOutcome::Unauthorized,
                    detail: String::new(),
                }
            } else {
                ConnectAttempt::failed(detail)
            };
        }
    };
    match classify_connect_output(&combined) {
        ConnectOutcome::Connected => verify_target(adb, target).await,
        ConnectOutcome::Unauthorized => ConnectAttempt {
            outcome: ConnectOutcome::Unauthorized,
            detail: String::new(),
        },
        ConnectOutcome::Failed => ConnectAttempt::failed(if combined.trim().is_empty() {
            "ADB returned no connection result.".into()
        } else {
            combined
        }),
    }
}

const MAX_DETAIL_CHARS: usize = 240;
const MAX_FAILURE_DETAILS: usize = 6;

fn bounded_detail(text: &str) -> String {
    let mut detail: String = text
        .chars()
        .take(MAX_DETAIL_CHARS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.chars().nth(MAX_DETAIL_CHARS).is_some() {
        detail.push('…');
    }
    detail.trim().to_string()
}

fn record_failure(
    failed: &mut Vec<String>,
    details: &mut Vec<String>,
    target: String,
    reason: &str,
) {
    if details.len() < MAX_FAILURE_DETAILS {
        details.push(bounded_detail(&format!("{target}: {reason}")));
    }
    failed.push(target);
}

fn append_failures(
    message: &mut String,
    failed: &[String],
    details: &[String],
    startup_error: Option<&str>,
) {
    if let Some(error) = startup_error {
        message.push_str(&format!(
            " ADB startup was not confirmed: {}.",
            bounded_detail(error)
        ));
    }
    if !failed.is_empty() {
        message.push_str(&format!(
            " {} failed readiness or connection.",
            failed.len()
        ));
        for detail in details.iter().take(MAX_FAILURE_DETAILS) {
            message.push_str(&format!(" {}", bounded_detail(detail)));
        }
        if failed.len() > MAX_FAILURE_DETAILS {
            message.push_str(&format!(
                " {} more failed endpoints; use Add by IP for their current result.",
                failed.len() - MAX_FAILURE_DETAILS
            ));
        }
    }
}

/// Where the scan will try to connect, and what still needs pairing first.
struct ScanTargets {
    /// `host:port` endpoints to hand to `adb connect`, in a stable order.
    connect: Vec<String>,
    /// Advertised endpoints not dialled because adb already holds a ready
    /// transport for that service. They were found and are connected; they
    /// just need no second key.
    already_attached: Vec<String>,
    /// Pairing `host:port` for devices that advertise no connectable service.
    needs_pairing: Vec<String>,
}

/// Would dialling this service hand adb a *second* key for a device it already
/// holds?
///
/// adb auto-connects an already-paired mDNS device by itself and keys that
/// transport by the *service name*, e.g.
/// `adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp`. The advertisement gives
/// us the instance, `adb-58040DLCH005YV-jBeCEe`, so the attached serial is the
/// instance plus a dot-prefixed service suffix. Connecting the same device
/// again by `host:port` registers a second transport under a different key,
/// which puts one device in two rows.
///
/// Deliberately *not* checked here: a device already attached under the very
/// endpoint we would dial. That reconnect is a no-op adb answers with "already
/// connected to …", it cannot produce a second transport, and skipping it
/// would drop the device out of the scan's connected count — telling a user
/// their TV was not found when it is sitting right there.
fn would_duplicate_transport(service: &MdnsService, attached: &[String]) -> bool {
    let instance_prefix = format!("{}.", service.instance);
    let endpoint = service.endpoint();
    attached
        .iter()
        .filter(|serial| *serial != &endpoint)
        .any(|serial| serial == &service.instance || serial.starts_with(&instance_prefix))
}

/// Merge mDNS advertisements with the raw `:5555` port sweep.
///
/// Android 11+ wireless debugging listens on a random port that changes every
/// time it is toggled, so a `:5555` sweep cannot see it at all — which is what
/// "device not supported" actually meant in GitHub #88. mDNS knows the real
/// port, so when a host advertises one we use it and drop the swept `:5555`
/// guess for that same host. Legacy devices (Shield with Network debugging)
/// advertise `_adb._tcp` on 5555 or nothing at all, and keep working either way.
fn merge_scan_targets(
    swept_ips: &[String],
    services: &[MdnsService],
    attached: &[String],
) -> ScanTargets {
    let mut connect: Vec<String> = Vec::new();
    let mut already_attached: Vec<String> = Vec::new();
    let mut advertised_hosts: Vec<&str> = Vec::new();

    for service in services.iter().filter(|s| s.is_connectable()) {
        // The host still counts as spoken-for either way, so the `:5555` sweep
        // below does not guess at a device that told us its real port.
        if !advertised_hosts.contains(&service.host.as_str()) {
            advertised_hosts.push(&service.host);
        }
        // Reconnecting under a second key gains nothing and costs a duplicate
        // row.
        let endpoint = service.endpoint();
        if would_duplicate_transport(service, attached) {
            if !already_attached.contains(&endpoint) {
                already_attached.push(endpoint);
            }
            continue;
        }
        if !connect.contains(&endpoint) {
            connect.push(endpoint);
        }
    }

    for ip in swept_ips {
        // A host that told us its port is not worth guessing at.
        if advertised_hosts.contains(&ip.as_str()) {
            continue;
        }
        let endpoint = format!("{ip}:{ADB_NETWORK_PORT}");
        if !connect.contains(&endpoint) {
            connect.push(endpoint);
        }
    }

    // Only report pairing for a device we have no way to reach otherwise;
    // an already-paired TV advertises both services and needs no code.
    let mut needs_pairing: Vec<String> = Vec::new();
    let mut pairing_instances: Vec<String> = Vec::new();
    let mut pairing: Vec<&MdnsService> = services.iter().filter(|s| s.is_pairing()).collect();
    // One row per pairing advertisement, at its most preferred address.
    pairing.sort_by_key(|service| endpoint_preference(&service.endpoint()));
    for service in pairing {
        if advertised_hosts.contains(&service.host.as_str()) {
            continue;
        }
        let instance = service.instance.to_ascii_lowercase();
        if pairing_instances.contains(&instance) {
            continue;
        }
        pairing_instances.push(instance);
        let endpoint = service.endpoint();
        if !needs_pairing.contains(&endpoint) {
            needs_pairing.push(endpoint);
        }
    }

    ScanTargets {
        connect,
        already_attached,
        needs_pairing,
    }
}

/// Transports adb currently holds, with their state, minus offline ones. Used
/// to avoid handing adb a second key for a device it is already attached to.
///
/// Offline is left out: it is the stale state a scan should recover from by
/// dialling again. Unauthorized stays in: a second key would be a second
/// unauthorized row that can't be merged (neither exposes `ro.serialno`), and
/// dialling again can't answer the prompt on the TV.
async fn attached_serials(adb: &dyn AdbDriver) -> Vec<(String, DeviceStatus)> {
    match adb.raw(&["devices"]).await {
        Ok(out) => parse_device_list(&out.stdout)
            .into_iter()
            .filter(|entry| entry.status != DeviceStatus::Offline)
            .map(|entry| (entry.serial, entry.status))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Offline transport keys adb holds for the service advertising `target`.
///
/// Redialling an advertised endpoint whose mDNS transport has gone offline
/// gives adb a second key for the same device. The offline one reports no
/// `ro.serialno`, so identity-based collapsing can't merge them and the TV
/// shows up twice. These are the keys to drop before dialling.
fn stale_aliases_for(target: &str, services: &[MdnsService], offline: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for service in services.iter().filter(|s| s.endpoint() == target) {
        let prefix = format!("{}.", service.instance);
        for key in offline {
            if (key == &service.instance || key.starts_with(&prefix)) && !out.contains(key) {
                out.push(key.clone());
            }
        }
    }
    out
}

/// `None` when adb could not be asked: an unread list proves nothing about
/// whether a stale alias is gone.
async fn offline_serials(adb: &dyn AdbDriver) -> Option<Vec<String>> {
    match adb.raw(&["devices"]).await {
        Ok(out) => Some(
            parse_device_list(&out.stdout)
                .into_iter()
                .filter(|entry| entry.status == DeviceStatus::Offline)
                .map(|entry| entry.serial)
                .collect(),
        ),
        Err(_) => None,
    }
}

fn held_unauthorized_endpoint(target: &str, attached: &[(String, DeviceStatus)]) -> bool {
    attached
        .iter()
        .any(|(key, status)| key == target && *status == DeviceStatus::Unauthorized)
}

/// Of the advertised endpoints skipped because adb already holds them, which
/// are ready and which are waiting for the user to authorize this computer.
fn split_already_attached(
    already_attached: &[String],
    services: &[MdnsService],
    attached: &[(String, DeviceStatus)],
) -> (Vec<String>, Vec<String>) {
    let mut ready = Vec::new();
    let mut unauthorized = Vec::new();
    for endpoint in already_attached {
        let status = held_transport_for(endpoint, services, attached).map(|(_, status)| *status);
        if status == Some(DeviceStatus::Unauthorized) {
            unauthorized.push(endpoint.clone());
        } else {
            ready.push(endpoint.clone());
        }
    }
    (ready, unauthorized)
}

fn held_transport_for<'a>(
    endpoint: &str,
    services: &[MdnsService],
    attached: &'a [(String, DeviceStatus)],
) -> Option<&'a (String, DeviceStatus)> {
    services
        .iter()
        .filter(|service| service.endpoint() == endpoint)
        .find_map(|service| {
            let prefix = format!("{}.", service.instance);
            attached.iter().find(|(key, _)| {
                key != endpoint && (key == &service.instance || key.starts_with(&prefix))
            })
        })
}

/// Why `adb mdns services` gave no list. A failed enumeration is not a
/// successful one that saw no advertisements.
struct MdnsFailure {
    detail: String,
    /// adb older than platform-tools 30 has no `mdns` command, so trying
    /// again can't help.
    adb_too_old: bool,
}

impl MdnsFailure {
    fn sentence(&self) -> String {
        if self.adb_too_old {
            "This adb is too old to look for TVs that announce themselves on the network. \
             Choose Download platform-tools in Settings › ADB, or use Add by IP."
                .into()
        } else {
            format!(
                "Looking for TVs that announce themselves on the network failed ({}). Try Scan \
                 LAN again, or use Add by IP.",
                self.detail
            )
        }
    }
}

/// Ask the adb daemon what it has seen advertised over mDNS.
async fn discover_mdns_services(adb: &dyn AdbDriver) -> Result<Vec<MdnsService>, MdnsFailure> {
    let failure = match adb.raw(&["mdns", "services"]).await {
        Ok(out) if out.success() => return Ok(parse_mdns_services(&out.stdout)),
        Ok(out) => out.combined(),
        Err(AdbError::NonZeroExit { stderr, .. }) => stderr,
        Err(error) => error.to_string(),
    };
    let detail = bounded_detail(&failure);
    Err(MdnsFailure {
        adb_too_old: failure.contains("unknown command")
            || failure.contains("Android Debug Bridge version"),
        detail: if detail.is_empty() {
            "adb exited with an error".into()
        } else {
            detail
        },
    })
}

async fn native_connect_attempt(
    adb: &dyn AdbDriver,
    target: &str,
    attached: &[(String, DeviceStatus)],
    snapshot: Option<&(NativeDiscoveryReport, Instant)>,
    swept: &[String],
) -> Result<ScanConnectOutcome, String> {
    let known_target = swept
        .iter()
        .any(|host| target == format!("{host}:{ADB_NETWORK_PORT}"))
        || attached.iter().any(|(serial, _)| serial == target);
    let valid_for = if known_target {
        Duration::from_secs(45)
    } else if let Some((report, received)) = snapshot {
        let elapsed = received.elapsed();
        if !native_mdns_services(report, elapsed)
            .iter()
            .any(|service| service.endpoint() == target)
        {
            return Err(
                "Advertisement expired before connection; scan again or use Add by IP.".into(),
            );
        }
        report
            .advertisements
            .iter()
            .filter(|row| !row.cached && row.connect_address.as_deref() == Some(target))
            .map(|row| {
                Duration::from_millis(
                    report
                        .observation_max_age_ms
                        .saturating_sub(row.observed_age_ms),
                )
                .saturating_sub(elapsed)
            })
            .max()
            .unwrap_or(Duration::ZERO)
    } else {
        return Err(
            "No current advertisement for this endpoint; scan again or use Add by IP.".into(),
        );
    };
    adb.scan_connect(target, valid_for)
        .await
        .map_err(|error| bounded_detail(&error.to_string()))
}

async fn native_discovery(
    adb: &dyn AdbDriver,
) -> Result<(NativeDiscoveryReport, Instant), AdbError> {
    adb.discover_network()
        .await
        .map(|report| (report, Instant::now()))
}

type NativeAttempts = std::collections::BTreeMap<String, Result<ScanConnectOutcome, String>>;

fn native_route_group(target: &str, services: &[MdnsService]) -> (String, String) {
    services
        .iter()
        .find(|service| service.is_connectable() && service.endpoint() == target)
        .map(|service| {
            (
                service.instance.to_ascii_lowercase(),
                service.service.clone(),
            )
        })
        .unwrap_or_else(|| (target.to_string(), String::new()))
}

/// The routes of one advertisement are one TV. A route that failed is
/// forgotten when another route answered or is still connecting; when every
/// route failed, only the most preferred keeps its row. Answered and pending
/// routes are always kept: a pending one may be waiting for a scan slot, and
/// forgetting it would cancel the IPv4 attempt the order exists to favor.
/// Returns the kept attempts and the failed routes to forget.
fn settle_route_group(
    attempts: Vec<(String, Result<ScanConnectOutcome, String>)>,
) -> (NativeAttempts, Vec<String>) {
    let any_live = attempts.iter().any(|(_, attempt)| attempt.is_ok());
    let failed_row = if any_live {
        None
    } else {
        attempts
            .iter()
            .min_by_key(|(target, _)| endpoint_preference(target))
            .map(|(target, _)| target.clone())
    };
    let mut kept = NativeAttempts::new();
    let mut forgotten = Vec::new();
    for (target, attempt) in attempts {
        if attempt.is_ok() || failed_row.as_ref() == Some(&target) {
            kept.insert(target, attempt);
        } else {
            forgotten.push(target);
        }
    }
    (kept, forgotten)
}

async fn native_route_in_use(
    adb: &dyn AdbDriver,
    target: &str,
    services: &[MdnsService],
    confirmed: &[String],
) -> bool {
    let group = native_route_group(target, services);
    let progress = adb.scan_connection_progress().await;
    progress
        .awaiting_authorization
        .iter()
        .chain(&progress.not_allowed)
        .chain(confirmed)
        .any(|address| address != target && native_route_group(address, services) == group)
}

/// One port-5555 sweep of the subnet, recording how it went in `stats`.
trait Sweeper: Send + Sync {
    fn sweep<'s>(&self, stats: &'s mut SweepStats) -> BoxStream<'s, String>;
}

struct SubnetSweeper(Vec<[u8; 3]>);

impl Sweeper for SubnetSweeper {
    fn sweep<'s>(&self, stats: &'s mut SweepStats) -> BoxStream<'s, String> {
        scan_subnet_hits(&self.0, stats).map(|hit| hit.ip).boxed()
    }
}

/// The swept subnets as messages name them, before their final `.x`:
/// `192.168.15`, or `192.168.15.x and 192.168.100`.
fn sweep_label(networks: &[crate::adb::ScanNetwork]) -> String {
    let subnets: Vec<&str> = networks.iter().map(|n| n.subnet.as_str()).collect();
    match subnets.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{}.x and {last}", rest.join(".x, ")),
        None => String::new(),
    }
}

/// `Ethernet 2 192.168.15.0/24, Wi-Fi 192.168.100.0/24`
fn swept_networks_detail(networks: &[crate::adb::ScanNetwork]) -> String {
    let list: Vec<String> = networks
        .iter()
        .map(|n| format!("{} {}.0/24", n.interface, n.subnet))
        .collect();
    format!("Scanned for port 5555: {}.", list.join(", "))
}

/// Every network Scan LAN can sweep on this computer, for Settings.
#[derive(Debug, Clone, Serialize)]
pub struct ScanNetworks {
    pub networks: Vec<crate::adb::ScanNetwork>,
    /// `ATV_OPTIMIZER_SUBNET` chose the network for this launch.
    pub overridden: bool,
    /// Why "All networks" sweeps nothing: `not_local_lan` (the default route
    /// leads off the LAN) or `not_detected`.
    pub skipped: Option<&'static str>,
}

#[tauri::command]
pub async fn list_scan_networks() -> Result<ScanNetworks, String> {
    let survey = crate::adb::scan_networks().await;
    Ok(ScanNetworks {
        skipped: survey.skip().map(|skip| match skip {
            crate::adb::SubnetSkip::NotLocalLan => "not_local_lan",
            crate::adb::SubnetSkip::NotDetected => "not_detected",
        }),
        networks: survey.networks,
        overridden: subnet_overridden(),
    })
}

/// The gateway as telemetry reports it: whether one was read, not whether a
/// network was swept.
fn gateway_diag(place: crate::adb::GatewayPlace) -> Gateway {
    if subnet_overridden() {
        Gateway::Override
    } else if place == crate::adb::GatewayPlace::NotDetected {
        Gateway::NotDetected
    } else {
        Gateway::Detected
    }
}

/// Every probe failed at once with an error other than a refusal or a
/// timeout. That is a host that cannot reach its network yet, not a quiet
/// subnet: macOS refuses a new app's LAN connections with "No route to host"
/// until Local Network access is granted, and sometimes for about a second
/// after it is. A subnet without TVs refuses or times out instead.
fn sweep_was_blocked(stats: &SweepStats) -> bool {
    stats.probed > 0 && stats.open == 0 && stats.refused == 0 && stats.timeouts == 0
}

/// Sweep, starting a quiet connection to each responder as it answers.
async fn admit_sweep(
    adb: &dyn AdbDriver,
    sweep: BoxStream<'_, String>,
    started: Instant,
    swept: &mut Vec<String>,
) -> NativeAttempts {
    sweep
        .map(|host| {
            if swept.is_empty() {
                tracing::debug!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "native scan first subnet responder"
                );
            }
            swept.push(host.clone());
            async move {
                let target = format!("{host}:{ADB_NETWORK_PORT}");
                let result = adb
                    .scan_connect(&target, Duration::from_secs(45))
                    .await
                    .map_err(|error| bounded_detail(&error.to_string()));
                (target, result)
            }
        })
        .buffer_unordered(4)
        .collect::<NativeAttempts>()
        .await
}

async fn progressive_native_scan_with_facts(
    adb: &dyn AdbDriver,
    subnet_label: &str,
    sweeper: &dyn Sweeper,
) -> Result<(ScanResult, StageFacts, SweepStats), String> {
    let started = Instant::now();
    let mut stats = SweepStats::default();
    let mut swept = Vec::new();
    let first_sweep = async {
        let attempts = admit_sweep(adb, sweeper.sweep(&mut stats), started, &mut swept).await;
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            responders = swept.len(),
            "native scan subnet admission complete"
        );
        attempts
    };
    let discovery = async {
        let result = native_discovery(adb).await;
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            ok = result.is_ok(),
            "native scan mDNS complete"
        );
        result
    };
    let (mut attempts, discovery) = tokio::join!(first_sweep, discovery);
    // The browse gave the network time to open up; one more sweep then
    // finds the TVs that do not advertise. It never repeats on a quiet subnet.
    if swept.is_empty() && sweep_was_blocked(&stats) {
        tracing::info!(
            probed = stats.probed,
            "native scan: every subnet probe failed at once; sweeping again after discovery"
        );
        stats = SweepStats::default();
        attempts = admit_sweep(adb, sweeper.sweep(&mut stats), started, &mut swept).await;
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            responders = swept.len(),
            "native scan second subnet admission complete"
        );
    }
    let (result, facts) =
        scan_command_stage_with_attempts(adb, subnet_label, &swept, Some(discovery), attempts)
            .await?;
    Ok((result, facts, stats))
}

/// `scan_network` — sweep the local /24 for ADB-listening devices and try
/// `adb connect` against each responder. Returns a structured summary so the
/// UI can render counts and any per-IP failures.
/// `network` is a subnet from [`list_scan_networks`] chosen in Settings, or
/// `None` to sweep every network.
#[tauri::command]
pub async fn scan_network(
    state: State<'_, AppState>,
    network: Option<String>,
) -> Result<ScanResult, String> {
    let adb = state.adb_snapshot().await;
    let started = Instant::now();
    let (survey, plan) = crate::adb::sweep_plan(network.as_deref()).await;
    let gateway = gateway_diag(survey.gateway);
    let skipped_because = match plan {
        Err(crate::adb::SubnetSkip::NotLocalLan) => {
            "The default route leads off the local network (a VPN, for example), so the port 5555 subnet scan was skipped. Use Add by IP for TVs that do not advertise."
        }
        _ => "Could not detect a local network; the port 5555 subnet scan was skipped. Use Add by IP for TVs that do not advertise.",
    };
    let plan = plan.ok();
    let prefixes: Vec<[u8; 3]> = plan
        .iter()
        .flat_map(|plan| plan.networks.iter().filter_map(|n| n.prefix()))
        .collect();
    tracing::debug!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        networks = prefixes.len(),
        "scan subnet detection complete"
    );
    let mut sweep = SweepStats::default();
    let (result, stage) = if let Some(plan) = plan.as_ref().filter(|_| !prefixes.is_empty()) {
        let subnet_label = sweep_label(&plan.networks);
        tracing::info!(networks = %swept_networks_detail(&plan.networks), "scan sweeping");
        let (mut result, stage) = if !adb.uses_host_server() {
            let (result, stage, stats) = progressive_native_scan_with_facts(
                adb.as_ref(),
                &subnet_label,
                &SubnetSweeper(prefixes.clone()),
            )
            .await?;
            sweep = stats;
            (result, stage)
        } else {
            let (hits, stats) = scan_subnet_with_stats(&prefixes).await;
            sweep = stats;
            let swept: Vec<String> = hits.into_iter().map(|hit| hit.ip).collect();
            scan_command_stage_with_attempts(
                adb.as_ref(),
                &subnet_label,
                &swept,
                None,
                NativeAttempts::new(),
            )
            .await?
        };
        if plan.networks.len() > 1 || plan.note.is_some() {
            result
                .details
                .insert(0, swept_networks_detail(&plan.networks));
        }
        if let Some(note) = &plan.note {
            result.details.insert(0, note.clone());
        }
        (result, stage)
    } else if !adb.uses_host_server() {
        let (mut result, stage) = scan_command_stage_with_attempts(
            adb.as_ref(),
            "local network",
            &[],
            None,
            NativeAttempts::new(),
        )
        .await?;
        result.subnet = None;
        result.message = result
            .message
            .replace("local network.x", "the local network");
        result.details.push(skipped_because.into());
        (result, stage)
    } else {
        (
            ScanResult {
                subnet: None,
                found: vec![],
                connected: vec![],
                pending: vec![],
                unauthorized: vec![],
                failed: vec![],
                needs_pairing: vec![],
                message: "Could not detect the local subnet. Use Add by IP to connect to your TV."
                    .into(),
                details: vec![skipped_because.into()],
                native_discovery: None,
            },
            StageFacts::default(),
        )
    };
    drop(adb);
    let swept = prefixes.first().copied();
    if let Some(reason) = scan_report_reason(&result) {
        report_scan(
            state.inner(),
            ScanReport {
                reason,
                gateway,
                swept,
                networks: prefixes.len(),
                sweep: swept.map(|_| sweep),
                stage: Some(stage),
                result: Some(&result),
                started,
            },
        )
        .await;
    }
    Ok(result)
}

fn scan_report_reason(result: &ScanResult) -> Option<DiagReason> {
    if result.found.is_empty() {
        Some(DiagReason::ScanEmpty)
    } else if result.connected.is_empty()
        && result.unauthorized.is_empty()
        && result.pending.is_empty()
        && !result.failed.is_empty()
    {
        Some(DiagReason::ScanConnectFailed)
    } else {
        None
    }
}

/// What the connect stage saw, for the report. Raw text: only codes and
/// counts derived from it are ever sent.
#[derive(Default)]
struct StageFacts {
    startup_error: Option<String>,
    attempted: usize,
    failure_details: Vec<String>,
}

struct ScanReport<'a> {
    reason: DiagReason,
    gateway: Gateway,
    swept: Option<[u8; 3]>,
    /// How many /24s were swept.
    networks: usize,
    sweep: Option<SweepStats>,
    stage: Option<StageFacts>,
    result: Option<&'a ScanResult>,
    started: Instant,
}

/// Record a scan that found nothing usable. The counts are taken now; the
/// host facts (adb, mDNS, interfaces) are gathered in the background so the
/// user's result isn't held up by the extra adb calls.
async fn report_scan(state: &AppState, report: ScanReport<'_>) {
    if !state.telemetry.is_active() {
        return;
    }
    let gateway = report.gateway;
    let sweep = report.sweep.map(|s| {
        sweep_diag(
            s.probed,
            s.open,
            s.timeouts,
            s.refused,
            s.elapsed,
            report.networks,
        )
    });
    let stage = report.stage.unwrap_or_default();
    let connect = report.result.map(|r| {
        let details: Vec<&str> = stage.failure_details.iter().map(String::as_str).collect();
        connect_diag(
            stage.attempted,
            r.connected.len(),
            r.unauthorized.len(),
            r.failed.len(),
            r.needs_pairing.len(),
            &details,
        )
    });
    let errors = error_codes(stage.startup_error.as_deref());
    let elapsed = report.started.elapsed();
    let telemetry: Arc<Telemetry> = state.telemetry.clone();
    let adb = state.adb_snapshot().await;
    let reason = report.reason;
    let swept = report.swept;
    tauri::async_runtime::spawn(async move {
        let mut diag = crate::commands::diagnostics::host_diag(&*adb, swept, Some(gateway)).await;
        drop(adb);
        if let Some(facts) = diag.adb.clone() {
            telemetry.set_adb_facts(facts);
        }
        diag.sweep = sweep;
        diag.connect = connect;
        diag.errors = errors;
        telemetry.record_diagnostic(reason, None, None, diag.with_ms(elapsed));
    });
}

#[cfg(test)]
async fn scan_command_stage(
    adb: &dyn AdbDriver,
    subnet_label: &str,
    swept: &[String],
) -> Result<ScanResult, String> {
    scan_command_stage_with_discovery(adb, subnet_label, swept, None).await
}

#[cfg(test)]
async fn scan_command_stage_with_discovery(
    adb: &dyn AdbDriver,
    subnet_label: &str,
    swept: &[String],
    discovery: Option<Result<(NativeDiscoveryReport, Instant), AdbError>>,
) -> Result<ScanResult, String> {
    scan_command_stage_with_attempts(adb, subnet_label, swept, discovery, NativeAttempts::new())
        .await
        .map(|(result, _)| result)
}

async fn scan_command_stage_with_attempts(
    adb: &dyn AdbDriver,
    subnet_label: &str,
    swept: &[String],
    discovery: Option<Result<(NativeDiscoveryReport, Instant), AdbError>>,
    mut early_attempts: NativeAttempts,
) -> Result<(ScanResult, StageFacts), String> {
    // Warm the adb daemon before connecting. The port sweep just opened and
    // dropped raw TCP sockets against each device's adbd; firing `adb connect`
    // immediately afterward — especially against a cold daemon — tends to get
    // a transient refusal, which is why a manual "Restart ADB" (which starts
    // the daemon) makes the same devices connect. Starting the server here, plus
    // a single retry below, makes the scan connect on its own.
    let host_server = adb.uses_host_server();
    let startup_error = if host_server {
        match adb.raw(&["start-server"]).await {
            Ok(out) if out.success() => None,
            Ok(out) => Some(bounded_detail(&out.combined())),
            Err(error) => Some(bounded_detail(&error.to_string())),
        }
    } else {
        None
    };

    // The daemon has to be up before it can report what it has browsed --
    // and starting it is also what makes adb auto-connect the mDNS devices it
    // already trusts, so read the attached list only after this point.
    let mut discovery_warnings = Vec::new();
    let native_snapshot = if host_server {
        None
    } else {
        match match discovery {
            Some(result) => result,
            None => native_discovery(adb).await,
        } {
            Ok((report, received)) => {
                discovery_warnings
                    .extend(report.warnings.iter().take(6).map(|s| bounded_detail(s)));
                Some((report, received))
            }
            Err(error @ AdbError::Initialization(_)) => return Err(error.to_string()),
            Err(error) => {
                discovery_warnings.push(format!("Network advertisements unavailable: {}. Port 5555 scan results are still included.", bounded_detail(&error.to_string())));
                None
            }
        }
    };
    let mut mdns_error = None;
    let services = if host_server {
        discover_mdns_services(adb).await.unwrap_or_else(|error| {
            mdns_error = Some(error);
            Vec::new()
        })
    } else {
        native_snapshot
            .as_ref()
            .map(|(report, received)| native_mdns_services(report, received.elapsed()))
            .unwrap_or_default()
    };
    let attached_with_status = if host_server {
        attached_serials(adb).await
    } else {
        // Native jobs validate/reuse owned sessions behind the short scan grace.
        // A preflight device probe would wait on those same busy sockets again.
        Vec::new()
    };
    let attached: Vec<String> = attached_with_status
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    let mut targets = merge_scan_targets(swept, &services, &attached);
    if !host_server {
        // These endpoints were actually attempted before advertisements arrived.
        // Keep their results even if mDNS later advertises a different port.
        for target in early_attempts.keys() {
            if !targets.connect.contains(target) {
                targets.connect.push(target.clone());
            }
        }
        targets
            .connect
            .sort_by_key(|target| endpoint_preference(target));
    }
    let (held_ready, held_unauthorized) =
        split_already_attached(&targets.already_attached, &services, &attached_with_status);

    let mut connected = Vec::new();
    let mut pending_connections = Vec::new();
    let mut unauthorized = held_unauthorized;
    let mut failed = Vec::new();
    let mut failure_details = Vec::new();
    for endpoint in held_ready {
        if !host_server {
            match held_transport_for(&endpoint, &services, &attached_with_status) {
                Some((transport, _)) => {
                    match adb.scan_connect(transport, Duration::from_secs(45)).await {
                        Ok(ScanConnectOutcome::Ready) => connected.push(endpoint),
                        Ok(ScanConnectOutcome::Pending) => pending_connections.push(endpoint),
                        Ok(ScanConnectOutcome::NotAllowed) => unauthorized.push(endpoint),
                        Err(error) => record_failure(
                            &mut failed,
                            &mut failure_details,
                            endpoint,
                            &error.to_string(),
                        ),
                    }
                }
                None => record_failure(
                    &mut failed,
                    &mut failure_details,
                    endpoint,
                    "The existing advertised transport could not be verified.",
                ),
            }
            continue;
        }
        let attempt = match held_transport_for(&endpoint, &services, &attached_with_status) {
            Some((transport, _)) => verify_target(adb, transport).await,
            None => {
                ConnectAttempt::failed("The existing advertised transport could not be verified.")
            }
        };
        match attempt.outcome {
            ConnectOutcome::Connected => connected.push(endpoint),
            ConnectOutcome::Unauthorized => unauthorized.push(endpoint),
            ConnectOutcome::Failed => {
                record_failure(&mut failed, &mut failure_details, endpoint, &attempt.detail);
            }
        }
    }
    let offline = if host_server {
        offline_serials(adb).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut forgotten_routes = 0;
    let mut native_attempts = if host_server {
        NativeAttempts::new()
    } else {
        let new_targets: Vec<_> = targets
            .connect
            .iter()
            .filter(|target| !early_attempts.contains_key(*target))
            .cloned()
            .collect();
        // Addresses on one advertisement are alternative routes, not new TVs.
        // Keep fallback routes for an unreachable address, but stop once that
        // service answered: ready, or not allowed yet (another route would
        // only list the same TV twice).
        let mut route_groups = std::collections::BTreeMap::<_, Vec<String>>::new();
        for target in new_targets {
            route_groups
                .entry(native_route_group(&target, &services))
                .or_default()
                .push(target);
        }
        let confirmed: Vec<_> = early_attempts
            .iter()
            .filter(|(_, attempt)| {
                matches!(
                    attempt,
                    Ok(ScanConnectOutcome::Ready | ScanConnectOutcome::NotAllowed)
                )
            })
            .map(|(target, _)| target.clone())
            .collect();
        let progress = adb.scan_connection_progress().await;
        let new_attempts = stream::iter(route_groups.into_values().map(|mut routes| {
            // A previous success is only a preference: verify that route again
            // before it can suppress a fallback after sleep or a network change.
            routes.sort_by_key(|target| !progress.ready.contains(target));
            let attached = &attached_with_status;
            let snapshot = native_snapshot.as_ref();
            let services = &services;
            let confirmed = &confirmed;
            async move {
                let mut attempts = Vec::new();
                for target in routes {
                    if native_route_in_use(adb, &target, services, confirmed).await {
                        continue;
                    }
                    let attempt =
                        native_connect_attempt(adb, &target, attached, snapshot, swept).await;
                    let answered = matches!(
                        attempt,
                        Ok(ScanConnectOutcome::Ready | ScanConnectOutcome::NotAllowed)
                    );
                    attempts.push((target, attempt));
                    if answered {
                        break;
                    }
                }
                let (kept, forgotten) = settle_route_group(attempts);
                // A failed fallback route is not another TV. Forget only the
                // failed attempt so it leaves no row; sessions stay as they are.
                for target in &forgotten {
                    adb.forget_failed_scan_connect(target).await;
                }
                (kept, forgotten.len())
            }
        }))
        .buffer_unordered(4)
        .collect::<Vec<_>>()
        .await;
        let new_attempts = new_attempts
            .into_iter()
            .flat_map(|(kept, forgotten)| {
                forgotten_routes += forgotten;
                kept
            })
            .collect::<NativeAttempts>();
        if !early_attempts.is_empty() {
            let progress = adb.scan_connection_progress().await;
            for (target, attempt) in &mut early_attempts {
                if attempt.is_err() {
                    continue;
                }
                *attempt = if let Some(failure) = progress
                    .failed
                    .iter()
                    .find(|failure| failure.address == *target)
                {
                    Err(bounded_detail(&failure.message))
                } else if progress.pending.contains(target) {
                    Ok(ScanConnectOutcome::Pending)
                } else if progress.ready.contains(target) {
                    Ok(ScanConnectOutcome::Ready)
                } else if progress.not_allowed.contains(target)
                    || progress.awaiting_authorization.contains(target)
                {
                    Ok(ScanConnectOutcome::NotAllowed)
                } else {
                    Err(
                        "Connection attempt was canceled or removed; use Add by IP to try again."
                            .into(),
                    )
                };
            }
        }
        early_attempts.extend(new_attempts);
        targets
            .connect
            .retain(|target| early_attempts.contains_key(target));
        early_attempts
    };
    let found: Vec<String> = targets
        .connect
        .iter()
        .chain(targets.already_attached.iter())
        .chain(targets.needs_pairing.iter())
        .cloned()
        .collect();
    for target in &targets.connect {
        if let Some(attempt) = native_attempts.remove(target) {
            match attempt {
                Ok(ScanConnectOutcome::Ready) => connected.push(target.clone()),
                Ok(ScanConnectOutcome::Pending) => pending_connections.push(target.clone()),
                Ok(ScanConnectOutcome::NotAllowed) => unauthorized.push(target.clone()),
                Err(detail) => {
                    record_failure(&mut failed, &mut failure_details, target.clone(), &detail)
                }
            }
            continue;
        }
        // Redialling an endpoint adb already holds unauthorized answers
        // "already connected" and never re-prompts, so it would be counted as
        // connected. Asking again is the row's own action, one TV at a time.
        if held_unauthorized_endpoint(target, &attached_with_status) {
            unauthorized.push(target.clone());
            continue;
        }
        let stale = stale_aliases_for(target, &services, &offline);
        if !stale.is_empty() {
            for key in &stale {
                let _ = adb.raw(&["disconnect", key]).await;
            }
            // Only redial once the offline key is really gone; otherwise the
            // redial is exactly the duplicate this cleanup exists to prevent.
            let gone = match offline_serials(adb).await {
                Some(still_offline) => !stale.iter().any(|key| still_offline.contains(key)),
                None => false,
            };
            if !gone {
                record_failure(
                    &mut failed,
                    &mut failure_details,
                    target.clone(),
                    "Could not confirm stale transport removal; reconnect was not attempted.",
                );
                continue;
            }
        }
        let mut attempt = adb_connect(adb, target).await;
        // Only a hard failure is worth retrying — "unauthorized" means the
        // device is waiting for the user to approve the prompt on-screen.
        if host_server && attempt.outcome == ConnectOutcome::Failed {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let first_detail = bounded_detail(&attempt.detail);
            attempt = adb_connect(adb, target).await;
            if attempt.outcome == ConnectOutcome::Failed
                && bounded_detail(&attempt.detail) != first_detail
            {
                attempt.detail = format!(
                    "{} (first attempt: {})",
                    bounded_detail(&attempt.detail),
                    first_detail
                );
            }
        }
        match attempt.outcome {
            ConnectOutcome::Connected => connected.push(target.clone()),
            ConnectOutcome::Unauthorized => unauthorized.push(target.clone()),
            ConnectOutcome::Failed => {
                record_failure(
                    &mut failed,
                    &mut failure_details,
                    target.clone(),
                    &attempt.detail,
                );
            }
        }
    }

    if let Some((report, received)) = &native_snapshot {
        let fresh = native_mdns_services(report, received.elapsed());
        targets.needs_pairing.retain(|target| {
            fresh
                .iter()
                .any(|service| service.is_pairing() && service.endpoint() == *target)
        });
    }

    let facts = StageFacts {
        startup_error: startup_error.clone(),
        attempted: targets.connect.len() + forgotten_routes,
        failure_details: failure_details.clone(),
    };
    let (message, details) = if host_server {
        // With discovery failed, finding nothing on port 5555 doesn't mean
        // there is nothing to find: lead with the failure instead.
        let mut message = match &mdns_error {
            Some(failure) if found.is_empty() => format!(
                "No device on {subnet_label}.x answered on the ADB port, and {}",
                lowercase_first(&failure.sentence())
            ),
            _ => summary_message(
                subnet_label,
                found.len(),
                &connected,
                &unauthorized,
                &targets.needs_pairing,
            ),
        };
        append_failures(
            &mut message,
            &failed,
            &failure_details,
            startup_error.as_deref(),
        );
        if let Some(failure) = mdns_error.as_ref().filter(|_| !found.is_empty()) {
            if !message.ends_with('.') {
                message.push('.');
            }
            message.push(' ');
            message.push_str(&failure.sentence());
        }
        (message, Vec::new())
    } else {
        let mut details = failure_details;
        if failed.len() > MAX_FAILURE_DETAILS {
            details.push(format!(
                "{} more endpoints could not connect; use Add by IP for their current result.",
                failed.len() - MAX_FAILURE_DETAILS
            ));
        }
        details.extend(
            discovery_warnings
                .iter()
                .map(|warning| bounded_detail(warning)),
        );
        let message = native_summary_message(
            found.len(),
            connected.len(),
            unauthorized.len(),
            targets.needs_pairing.len(),
            failed.len(),
            pending_connections.len(),
        );
        (message, details)
    };
    tracing::info!(
        subnet = %subnet_label,
        found = found.len(),
        connected = connected.len(),
        unauthorized = unauthorized.len(),
        failed = failed.len(),
        needs_pairing = targets.needs_pairing.len(),
        "scan finished"
    );

    let native_discovery = native_snapshot.map(|(mut report, received)| {
        let elapsed = u64::try_from(received.elapsed().as_millis()).unwrap_or(u64::MAX);
        for advertisement in &mut report.advertisements {
            advertisement.observed_age_ms = advertisement.observed_age_ms.saturating_add(elapsed);
        }
        report
    });

    Ok((
        ScanResult {
            subnet: Some(subnet_label.to_string()),
            found,
            connected,
            pending: pending_connections,
            unauthorized,
            failed,
            needs_pairing: targets.needs_pairing,
            message,
            details,
            native_discovery,
        },
        facts,
    ))
}

fn native_summary_message(
    found: usize,
    connected: usize,
    unauthorized: usize,
    pairing: usize,
    failed: usize,
    pending: usize,
) -> String {
    if found == 0 {
        return "No network ADB endpoints found. Make sure Network debugging or Wireless debugging is on, or use Add by IP.".into();
    }
    let mut message = format!("Connected {connected} of {found} network endpoints.");
    if pending > 0 {
        message.push_str(&format!(
            " {pending} still connecting; connected TVs appear automatically."
        ));
    }
    if unauthorized > 0 {
        message.push_str(&if unauthorized == 1 {
            " 1 TV hasn't allowed this computer yet; use Request approval on its row.".to_string()
        } else {
            format!(" {unauthorized} TVs haven't allowed this computer yet; use Request approval on their rows.")
        });
    }
    if pairing > 0 {
        message.push_str(&format!(
            " {pairing} need pairing; use Pair PIN with the TV's pairing code."
        ));
    }
    if failed > 0 {
        message.push_str(&format!(" {failed} could not connect; see Details."));
    }
    if connected > 0 {
        message.push_str(" Open your TV below.");
    }
    message
}

fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn summary_message(
    subnet_label: &str,
    found: usize,
    connected: &[String],
    unauthorized: &[String],
    needs_pairing: &[String],
) -> String {
    if found == 0 {
        return format!(
            "No devices on {subnet_label}.x responded on the ADB port. Make sure Network \
             debugging or Wireless debugging is on. A device that only offers Wireless \
             debugging may need Pair PIN first."
        );
    }
    let mut message = format!(
        "Scanned {subnet_label}.x — found {found} device{}, connected {}.",
        if found == 1 { "" } else { "s" },
        connected.len()
    );
    if !unauthorized.is_empty() {
        message.push_str(&format!(
            " {} need{} authorization — accept the debugging prompt on the TV, or use Request \
             approval on its row if the prompt is gone.",
            unauthorized.len(),
            if unauthorized.len() == 1 { "s" } else { "" }
        ));
    }
    if !needs_pairing.is_empty() {
        message.push_str(&format!(
            " {} waiting to be paired — on the TV open Wireless debugging → Pair device \
             with pairing code, then use Pair PIN with {}.",
            needs_pairing.len(),
            needs_pairing.join(", ")
        ));
    }
    message
}

/// `local_address_for` — the local IPv4 address this computer would use to
/// reach `host`, for the Pair PIN "typo?" hint. Asks the OS routing table by
/// connecting an unbound UDP socket, which sends nothing. `None` for anything
/// that is not an IPv4 literal, or when there is no route.
#[tauri::command]
pub async fn local_address_for(host: String) -> Result<Option<String>, String> {
    let Ok(ip) = host.trim().parse::<std::net::Ipv4Addr>() else {
        return Ok(None);
    };
    let local = std::net::UdpSocket::bind(("0.0.0.0", 0))
        .and_then(|socket| {
            socket.connect((ip, 9))?;
            socket.local_addr()
        })
        .ok()
        .map(|addr| addr.ip())
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback());
    Ok(local.map(|ip| ip.to_string()))
}

// Live, against a real Wireless debugging device that is already paired and
// attached. Ignored in CI; run by hand:
//   SHIELD_TEST_PAIR_ADDRESS=192.168.42.211:45439 SHIELD_TEST_HARDWARE_ID=58040DLCH005YV \
//   SHIELD_TEST_MDNS_INSTANCE=adb-58040DLCH005YV-jBeCEe \
//     cargo test -p atv-optimizer live_forget_then_auto_connect -- --ignored --nocapture
// Forgets every transport of that hardware id, checks none is left, then does
// what the Pair PIN flow does after a pair: polls mDNS for the connect port
// and dials it. Disconnect and reconnect only; nothing on the device changes.
#[cfg(test)]
mod live {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use atv_optimizer_core::commands::devices::{
        connect_paired_impl, forget_device_impl, list_devices_impl, probe_paired_connect_impl,
        PairedConnectProbe,
    };
    use atv_optimizer_core::engine::AppListBundle;

    use super::AppState;
    use crate::adb::{parse_device_list, AdbDriver, SubprocessAdb};

    async fn serials_with_id(adb: &dyn AdbDriver, id: &str) -> Vec<String> {
        let out = adb.raw(&["devices"]).await.expect("adb devices");
        let mut hits = Vec::new();
        for entry in parse_device_list(&out.stdout) {
            if let Ok(p) = adb.shell(&entry.serial, "getprop ro.serialno").await {
                if p.stdout.trim() == id {
                    hits.push(entry.serial);
                }
            }
        }
        hits
    }

    #[tokio::test]
    #[ignore = "live: needs a real paired TV named by the environment variables it reads"]
    async fn live_forget_then_auto_connect() {
        let (Ok(pair_address), Ok(id), Ok(instance)) = (
            std::env::var("SHIELD_TEST_PAIR_ADDRESS"),
            std::env::var("SHIELD_TEST_HARDWARE_ID"),
            std::env::var("SHIELD_TEST_MDNS_INSTANCE"),
        ) else {
            eprintln!(
                "set SHIELD_TEST_PAIR_ADDRESS, SHIELD_TEST_HARDWARE_ID and \
                 SHIELD_TEST_MDNS_INSTANCE to run"
            );
            return;
        };
        let adb: Arc<dyn AdbDriver> = Arc::new(SubprocessAdb::discover().expect("adb binary"));
        let state = AppState::new(adb.clone(), AppListBundle::default(), std::env::temp_dir());

        let before = serials_with_id(adb.as_ref(), &id).await;
        eprintln!("transports before: {before:?}");
        let first = before
            .first()
            .expect("the device must be attached to start");

        let forgot = forget_device_impl(&state, first).await.expect("forget");
        eprintln!("forget: {forgot:?}");
        assert!(forgot.ok);
        let after = serials_with_id(adb.as_ref(), &id).await;
        eprintln!("transports right after forget: {after:?}");
        assert!(
            after.is_empty(),
            "every alias must be gone on the first click"
        );

        let started = Instant::now();
        let serial = loop {
            let probe = probe_paired_connect_impl(&state, &pair_address, Some(&instance))
                .await
                .expect("probe");
            eprintln!("{:>5.1}s probe: {probe:?}", started.elapsed().as_secs_f32());
            match probe {
                PairedConnectProbe::Attached { serial } => break serial,
                PairedConnectProbe::Endpoint { address } => {
                    let r = connect_paired_impl(&state, &address, &instance)
                        .await
                        .expect("connect");
                    eprintln!("connect_paired {address}: {r:?}");
                    assert!(!r.not_the_paired_device, "{}", r.message);
                    if r.ok {
                        break address;
                    }
                }
                PairedConnectProbe::Ambiguous { addresses } => panic!("ambiguous: {addresses:?}"),
                PairedConnectProbe::Unidentified => panic!("no instance"),
                PairedConnectProbe::NotThePairedDevice { message } => panic!("{message}"),
                PairedConnectProbe::Waiting => {}
            }
            assert!(started.elapsed() < Duration::from_secs(45), "timed out");
            tokio::time::sleep(Duration::from_millis(1500)).await;
        };

        let devices = list_devices_impl(&state).await.expect("list");
        let row = devices
            .iter()
            .find(|d| d.serial == serial)
            .expect("the connected transport is a listed row");
        eprintln!("row: {} {} ({:?})", row.serial, row.name, row.status);
        assert_eq!(
            row.properties.as_ref().map(|p| p.serial_number.as_str()),
            Some(id.as_str())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn service(instance: &str, kind: &str, host: &str, port: u16) -> MdnsService {
        MdnsService {
            instance: instance.into(),
            service: kind.into(),
            host: host.into(),
            port,
        }
    }

    #[test]
    fn a_redial_drops_the_offline_alias_of_the_same_service_only() {
        let services = vec![
            service(
                "adb-SERIALA-abc",
                "_adb-tls-connect._tcp",
                "192.168.1.9",
                41541,
            ),
            service(
                "adb-SERIALB-def",
                "_adb-tls-connect._tcp",
                "192.168.1.10",
                40000,
            ),
        ];
        let offline = vec![
            "adb-SERIALA-abc._adb-tls-connect._tcp".to_string(),
            "adb-SERIALB-def._adb-tls-connect._tcp".to_string(),
            "192.168.1.20:5555".to_string(),
        ];
        assert_eq!(
            stale_aliases_for("192.168.1.9:41541", &services, &offline),
            vec!["adb-SERIALA-abc._adb-tls-connect._tcp".to_string()]
        );
        assert!(stale_aliases_for("192.168.1.30:5555", &services, &offline).is_empty());
    }

    #[test]
    fn the_scan_message_names_every_swept_network() {
        let network = |interface: &str, subnet: &str| crate::adb::ScanNetwork {
            interface: interface.into(),
            subnet: subnet.into(),
            gateway: false,
            automatic: true,
        };
        let one = [network("Ethernet", "192.168.15")];
        let two = [
            network("Wi-Fi", "192.168.100"),
            network("Ethernet", "192.168.15"),
        ];
        let three = [
            two[0].clone(),
            two[1].clone(),
            network("Ethernet 3", "10.0.5"),
        ];
        assert_eq!(sweep_label(&one), "192.168.15");
        assert_eq!(sweep_label(&two), "192.168.100.x and 192.168.15");
        assert_eq!(
            sweep_label(&three),
            "192.168.100.x, 192.168.15.x and 10.0.5"
        );
        assert_eq!(
            summary_message(&sweep_label(&two), 1, &["192.168.15.139".into()], &[], &[]),
            "Scanned 192.168.100.x and 192.168.15.x — found 1 device, connected 1."
        );
        assert_eq!(
            swept_networks_detail(&two),
            "Scanned for port 5555: Wi-Fi 192.168.100.0/24, Ethernet 192.168.15.0/24."
        );
    }

    #[test]
    fn an_advertised_port_is_used_instead_of_guessing_5555() {
        // The #88 device: Android 14, wireless debugging on a random port.
        // A :5555 sweep never sees it, and connecting to :5555 never works.
        let services = vec![service(
            "adb-58040DLCH005YV-jBeCEe",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            41541,
        )];

        let targets = merge_scan_targets(&[], &services, &[]);

        assert_eq!(targets.connect, vec!["192.168.42.211:41541"]);
        assert!(targets.needs_pairing.is_empty());
    }

    #[test]
    fn an_advertised_host_is_not_also_probed_on_5555() {
        // The sweep can still see the host (some devices listen on both), but
        // the advertised port is the one that is actually current.
        let services = vec![service(
            "adb-tv",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            41541,
        )];
        let swept = vec!["192.168.42.211".to_string(), "192.168.42.71".to_string()];

        let targets = merge_scan_targets(&swept, &services, &[]);

        assert_eq!(
            targets.connect,
            vec!["192.168.42.211:41541", "192.168.42.71:5555"]
        );
        assert!(!targets.connect.iter().any(|t| t == "192.168.42.211:5555"));
    }

    #[test]
    fn legacy_devices_still_reach_5555_when_nothing_is_advertised() {
        // The Shield path, unchanged: no mDNS, swept on the standard port.
        let targets = merge_scan_targets(&["192.168.42.71".to_string()], &[], &[]);

        assert_eq!(targets.connect, vec!["192.168.42.71:5555"]);
        assert!(targets.needs_pairing.is_empty());
    }

    #[test]
    fn a_pairing_only_device_is_reported_rather_than_connected_to() {
        // Connecting to the pairing port always fails, and reporting it as a
        // failure tells the user nothing. It needs a code from the TV.
        let services = vec![service(
            "adb-tcl",
            crate::adb::MDNS_SERVICE_PAIRING,
            "192.168.42.211",
            37199,
        )];

        let targets = merge_scan_targets(&[], &services, &[]);

        assert!(targets.connect.is_empty());
        assert_eq!(targets.needs_pairing, vec!["192.168.42.211:37199"]);
    }

    #[test]
    fn an_already_paired_device_is_not_asked_to_pair_again() {
        // A paired TV advertises both services; only the connect one matters.
        let services = vec![
            service(
                "adb-tcl-pair",
                crate::adb::MDNS_SERVICE_PAIRING,
                "192.168.42.211",
                37199,
            ),
            service(
                "adb-tcl-connect",
                crate::adb::MDNS_SERVICE_CONNECT,
                "192.168.42.211",
                41541,
            ),
        ];

        let targets = merge_scan_targets(&[], &services, &[]);

        assert_eq!(targets.connect, vec!["192.168.42.211:41541"]);
        assert!(targets.needs_pairing.is_empty());
    }

    #[test]
    fn repeated_advertisements_produce_one_target_each() {
        let services = vec![
            service("a", crate::adb::MDNS_SERVICE_LEGACY, "192.168.42.71", 5555),
            service("a", crate::adb::MDNS_SERVICE_LEGACY, "192.168.42.71", 5555),
        ];

        let targets = merge_scan_targets(&["192.168.42.71".to_string()], &services, &[]);

        assert_eq!(targets.connect, vec!["192.168.42.71:5555"]);
    }

    /// The regression this whole layer exists for. adb auto-connects a paired
    /// mDNS device under its service name; connecting the same device again by
    /// host:port makes adb register a second transport, and the device list
    /// faithfully renders both.
    #[test]
    fn a_device_adb_already_holds_is_not_connected_a_second_time() {
        let services = vec![service(
            "adb-58040DLCH005YV-jBeCEe",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let attached = vec!["adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp".to_string()];

        let targets = merge_scan_targets(&[], &services, &attached);

        assert!(
            targets.connect.is_empty(),
            "reconnecting by host:port is what creates the duplicate: {:?}",
            targets.connect
        );
        assert!(targets.needs_pairing.is_empty());
        // #128: not dialling it must not also drop it from the
        // scan's found/connected counts.
        assert_eq!(targets.already_attached, vec!["192.168.42.211:34083"]);
    }

    #[tokio::test]
    async fn an_offline_transport_does_not_stop_the_scan_redialling() {
        // #128: a stale offline mDNS transport must not count as attached,
        // or the advertised endpoint is never dialled again.
        use atv_optimizer_core::commands::test_support::MockAdb;
        let mock = MockAdb::default().on_raw(
            "devices",
            "List of devices attached\n\
             adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp\toffline\n\
             192.168.42.71:5555\tdevice\n",
        );
        let attached = attached_serials(&mock).await;
        assert_eq!(
            attached,
            vec![("192.168.42.71:5555".to_string(), DeviceStatus::Device)]
        );
        let keys: Vec<String> = attached.iter().map(|(k, _)| k.clone()).collect();

        let services = vec![service(
            "adb-58040DLCH005YV-jBeCEe",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let targets = merge_scan_targets(&[], &services, &keys);
        assert_eq!(targets.connect, vec!["192.168.42.211:34083"]);
        assert!(targets.already_attached.is_empty());
    }

    #[tokio::test]
    async fn an_unauthorized_transport_is_not_dialled_again_and_reports_unauthorized() {
        // #128: redialling an unauthorized mDNS key by host:port
        // makes a second unauthorized row that can never be merged, and
        // cannot answer the prompt on the TV anyway.
        use atv_optimizer_core::commands::test_support::MockAdb;
        let mock = MockAdb::default().on_raw(
            "devices",
            "List of devices attached\n\
             adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp\tunauthorized\n\
             adb-1324619053514-aB1._adb-tls-connect._tcp\tdevice\n",
        );
        let attached = attached_serials(&mock).await;
        let keys: Vec<String> = attached.iter().map(|(k, _)| k.clone()).collect();
        let services = vec![
            service(
                "adb-58040DLCH005YV-jBeCEe",
                crate::adb::MDNS_SERVICE_CONNECT,
                "192.168.42.211",
                34083,
            ),
            service(
                "adb-1324619053514-aB1",
                crate::adb::MDNS_SERVICE_CONNECT,
                "192.168.42.196",
                40001,
            ),
        ];
        let targets = merge_scan_targets(&[], &services, &keys);
        assert!(targets.connect.is_empty(), "{:?}", targets.connect);

        let (ready, unauthorized) =
            split_already_attached(&targets.already_attached, &services, &attached);
        assert_eq!(ready, vec!["192.168.42.196:40001"]);
        assert_eq!(unauthorized, vec!["192.168.42.211:34083"]);
    }

    #[test]
    fn a_held_unauthorized_5555_endpoint_is_reported_unauthorized_not_redialled() {
        // A Shield on Network debugging is held as `ip:5555`. Redialling it
        // answers "already connected" and never re-prompts, which used to
        // count an unauthorized TV as connected.
        let attached = vec![
            (
                "192.168.42.143:5555".to_string(),
                DeviceStatus::Unauthorized,
            ),
            ("192.168.42.71:5555".to_string(), DeviceStatus::Device),
        ];
        assert!(held_unauthorized_endpoint("192.168.42.143:5555", &attached));
        assert!(!held_unauthorized_endpoint("192.168.42.71:5555", &attached));
        assert!(!held_unauthorized_endpoint("192.168.42.25:5555", &attached));
    }

    #[test]
    fn an_advertised_host_adb_already_holds_is_still_not_probed_on_5555() {
        // Skipping the connect must not also forfeit the knowledge that this
        // host told us its real port -- otherwise the sweep guesses :5555 for
        // a device we already know is somewhere else.
        let services = vec![service(
            "adb-tv",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let attached = vec!["adb-tv._adb-tls-connect._tcp".to_string()];

        let targets = merge_scan_targets(&["192.168.42.211".to_string()], &services, &attached);

        assert!(targets.connect.is_empty(), "{:?}", targets.connect);
    }

    #[test]
    fn a_device_attached_at_the_very_endpoint_we_would_dial_is_still_dialled() {
        // Redialling the same key cannot duplicate anything — adb just says
        // "already connected". Skipping it would drop the device from the
        // scan's connected count and read as "your TV wasn't found".
        let services = vec![service(
            "adb-tv",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let attached = vec!["192.168.42.211:34083".to_string()];

        let targets = merge_scan_targets(&[], &services, &attached);

        assert_eq!(targets.connect, vec!["192.168.42.211:34083"]);
    }

    #[test]
    fn a_device_adb_does_not_hold_is_still_connected() {
        // The #88 fix has to survive this layer: an advertised device adb has
        // never seen must still be dialled at its real port.
        let services = vec![service(
            "adb-new-tv",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let attached = vec!["adb-some-other-device._adb-tls-connect._tcp".to_string()];

        let targets = merge_scan_targets(&[], &services, &attached);

        assert_eq!(targets.connect, vec!["192.168.42.211:34083"]);
    }

    #[test]
    fn a_similar_instance_name_is_not_treated_as_the_same_device() {
        // Prefix matching must stop at the dot. `adb-tv-2` is not `adb-tv`.
        let services = vec![service(
            "adb-tv",
            crate::adb::MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            34083,
        )];
        let attached = vec!["adb-tv-2._adb-tls-connect._tcp".to_string()];

        let targets = merge_scan_targets(&[], &services, &attached);

        assert_eq!(targets.connect, vec!["192.168.42.211:34083"]);
    }

    #[test]
    fn legacy_sweep_targets_are_unaffected_by_the_attached_list() {
        // A Shield on Network debugging advertises nothing and is swept. Being
        // attached under its own ip:port key is the normal steady state and
        // must not stop the scan reporting it.
        let targets = merge_scan_targets(
            &["192.168.42.196".to_string()],
            &[],
            &["192.168.42.196:5555".to_string()],
        );

        assert_eq!(targets.connect, vec!["192.168.42.196:5555"]);
    }

    /// End-to-end over output captured verbatim from a real LAN while the
    /// duplicate was reproducing: a phone adb had auto-connected over mDNS,
    /// a Shield on legacy network debugging, and three unauthorized hosts.
    #[test]
    fn real_world_scan_output_connects_the_shield_and_leaves_the_phone_alone() {
        let services = parse_mdns_services(
            "List of discovered mdns services\n\
             adb-58040DLCH005YV-jBeCEe\t_adb-tls-connect._tcp\t192.168.42.211:34083\n\
             adb-1324619053514\t_adb._tcp\t192.168.42.196:5555\n\
             adb-1321920044953\t_adb._tcp\t192.168.42.143:5555\n",
        );
        let attached: Vec<String> = parse_device_list(
            "List of devices attached\n\
             192.168.42.143:5555\tunauthorized\n\
             192.168.42.196:5555\tdevice\n\
             adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp\tdevice\n",
        )
        .into_iter()
        .map(|e| e.serial)
        .collect();
        let swept = vec![
            "192.168.42.143".to_string(),
            "192.168.42.196".to_string(),
            "192.168.42.25".to_string(),
        ];

        let targets = merge_scan_targets(&swept, &services, &attached);

        assert!(
            !targets
                .connect
                .iter()
                .any(|t| t.starts_with("192.168.42.211")),
            "the phone is already attached under its mDNS name: {:?}",
            targets.connect
        );
        // Everything else still gets dialled, including a host adb already
        // holds under the same ip:port key -- reconnecting that is a no-op for
        // adb and keeps the scan's "connected" count honest.
        assert!(targets.connect.contains(&"192.168.42.196:5555".to_string()));
        assert!(targets.connect.contains(&"192.168.42.143:5555".to_string()));
        assert!(targets.connect.contains(&"192.168.42.25:5555".to_string()));
        assert!(targets.needs_pairing.is_empty());
    }

    #[test]
    fn summary_tells_the_user_how_to_pair_a_waiting_device() {
        let message = summary_message(
            "192.168.42",
            1,
            &[],
            &[],
            &["192.168.42.211:37199".to_string()],
        );

        assert!(message.contains("1 waiting to be paired"));
        assert!(message.contains("192.168.42.211:37199"));
        assert!(message.contains("Pair PIN"));
    }

    #[test]
    fn summary_says_nothing_about_pairing_when_nothing_is_waiting() {
        let message = summary_message(
            "192.168.42",
            1,
            &["192.168.42.71:5555".to_string()],
            &[],
            &[],
        );

        assert!(!message.contains("paired"));
    }

    #[test]
    fn classifies_fresh_and_already_connected() {
        assert_eq!(
            classify_connect_output("connected to 192.168.42.71:5555"),
            ConnectOutcome::Connected
        );
        assert_eq!(
            classify_connect_output("already connected to 192.168.42.71:5555"),
            ConnectOutcome::Connected
        );
    }

    #[test]
    fn classifies_connected_despite_daemon_startup_noise() {
        let out = "* daemon not running; starting now at tcp:5037\n\
                   * daemon started successfully\nconnected to 192.168.42.71:5555";
        assert_eq!(classify_connect_output(out), ConnectOutcome::Connected);
    }

    #[test]
    fn classifies_unauthorized() {
        // Real output from platform-tools 37.0.0 against a TV that hasn't
        // approved this host's key — exits 0, device lands in `adb devices`
        // as `unauthorized`.
        assert_eq!(
            classify_connect_output("failed to authenticate to 192.168.42.143:5555"),
            ConnectOutcome::Unauthorized
        );
    }

    #[test]
    fn classifies_failures() {
        assert_eq!(
            classify_connect_output("failed to connect to '192.168.42.9:5555': Connection refused"),
            ConnectOutcome::Failed
        );
        assert_eq!(
            classify_connect_output("cannot connect to 192.168.42.9:5555: timeout"),
            ConnectOutcome::Failed
        );
        assert_eq!(classify_connect_output(""), ConnectOutcome::Failed);
    }

    #[test]
    fn summary_mentions_unauthorized_devices() {
        let msg = summary_message(
            "192.168.42",
            4,
            &[],
            &["192.168.42.143".into(), "192.168.42.25".into()],
            &[],
        );
        assert_eq!(
            msg,
            "Scanned 192.168.42.x — found 4 devices, connected 0. 2 need authorization — \
             accept the debugging prompt on the TV, or use Request approval on its row if the \
             prompt is gone."
        );
    }

    #[test]
    fn summary_plain_when_all_connected() {
        let msg = summary_message("10.0.0", 1, &["10.0.0.5".into()], &[], &[]);
        assert_eq!(msg, "Scanned 10.0.0.x — found 1 device, connected 1.");
    }

    #[test]
    fn a_tv_reached_on_one_route_leaves_no_failed_row_for_its_other_routes() {
        let ula = "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:5555".to_string();
        let link = "[fe80::1309:97cb:80f6:19b7%17]:5555".to_string();
        let (kept, superseded) = settle_route_group(vec![
            (ula.clone(), Err("os error 10049".into())),
            (link.clone(), Ok(ScanConnectOutcome::Ready)),
        ]);
        assert_eq!(
            kept.into_iter().collect::<Vec<_>>(),
            [(link, Ok(ScanConnectOutcome::Ready))]
        );
        assert_eq!(superseded, [ula]);
    }

    #[test]
    fn a_tv_no_route_reached_is_one_failed_row_at_its_preferred_route() {
        let v4 = "192.168.15.139:5555".to_string();
        let ula = "[fdbc::710]:5555".to_string();
        let (kept, superseded) = settle_route_group(vec![
            (v4.clone(), Err("timed out".into())),
            (ula.clone(), Err("refused".into())),
        ]);
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&v4]);
        assert_eq!(superseded, std::slice::from_ref(&ula));
        let (kept, superseded) = settle_route_group(vec![
            (v4.clone(), Err("timed out".into())),
            (ula.clone(), Ok(ScanConnectOutcome::Pending)),
        ]);
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&ula]);
        assert_eq!(superseded, [v4]);
    }

    #[test]
    fn a_pending_route_is_kept_beside_the_route_that_answered() {
        let v4 = "192.168.15.139:5555".to_string();
        let link = "[fe80::1%17]:5555".to_string();
        let (kept, forgotten) = settle_route_group(vec![
            (v4.clone(), Ok(ScanConnectOutcome::Pending)),
            (link.clone(), Ok(ScanConnectOutcome::Ready)),
        ]);
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&v4, &link]);
        assert!(forgotten.is_empty());
    }

    #[test]
    fn when_every_route_failed_the_most_preferred_keeps_the_row() {
        // A previous success on link-local is tried first, but the failed row
        // belongs at the IPv4 route.
        let v4 = "192.168.15.139:5555".to_string();
        let link = "[fe80::1%17]:5555".to_string();
        let (kept, forgotten) = settle_route_group(vec![
            (link.clone(), Err("gone".into())),
            (v4.clone(), Err("timed out".into())),
        ]);
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&v4]);
        assert_eq!(forgotten, [link]);
    }

    #[test]
    fn a_pairing_advertisement_on_several_addresses_is_one_row_at_ipv4() {
        let services = vec![
            service(
                "adb-TV1-p",
                crate::adb::MDNS_SERVICE_PAIRING,
                "[fe80::1%17]",
                37000,
            ),
            service(
                "adb-TV1-p",
                crate::adb::MDNS_SERVICE_PAIRING,
                "[fdbc::1]",
                37000,
            ),
            service(
                "adb-TV1-p",
                crate::adb::MDNS_SERVICE_PAIRING,
                "192.168.15.139",
                37000,
            ),
            service(
                "adb-TV2-p",
                crate::adb::MDNS_SERVICE_PAIRING,
                "[fdbc::2]",
                37001,
            ),
        ];
        let targets = merge_scan_targets(&[], &services, &[]);
        assert_eq!(
            targets.needs_pairing,
            ["192.168.15.139:37000", "[fdbc::2]:37001"]
        );
    }
}

#[cfg(test)]
mod command_stage_tests {
    use super::*;
    use atv_optimizer_core::adb::{AdbError, AdbOutput, AdbResult, NativeServiceKind};
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::Mutex;

    #[derive(Clone)]
    enum Reply {
        Text(String),
        Error(String),
        Nonzero(String),
    }

    struct ScanFake {
        replies: Mutex<BTreeMap<String, VecDeque<Reply>>>,
        calls: Mutex<Vec<String>>,
    }

    impl Default for ScanFake {
        fn default() -> Self {
            Self {
                replies: Mutex::new(BTreeMap::new()),
                calls: Mutex::new(Vec::new()),
            }
            .on(&["start-server"], &[Ok("")])
            .on(&["mdns", "services"], &[Ok("")])
            .on(&["devices"], &[Ok("List of devices attached\n")])
        }
    }

    impl ScanFake {
        fn on(self, args: &[&str], replies: &[Result<&str, &str>]) -> Self {
            self.replies.lock().unwrap().insert(
                args.join(" "),
                replies
                    .iter()
                    .map(|reply| match reply {
                        Ok(text) => Reply::Text((*text).into()),
                        Err(text) => Reply::Error((*text).into()),
                    })
                    .collect(),
            );
            self
        }
        fn nonzero(self, args: &[&str], stdout: &str) -> Self {
            self.replies.lock().unwrap().insert(
                args.join(" "),
                VecDeque::from([Reply::Nonzero(stdout.into())]),
            );
            self
        }
        fn emit_fixture(name: &str, result: &ScanResult) {
            if let Ok(dir) = std::env::var("SHIELD_SCAN_FIXTURE_DIR") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(
                    dir.join(format!("{name}.json")),
                    serde_json::to_vec_pretty(result).unwrap(),
                )
                .unwrap();
            }
        }
        fn count(&self, command: &str) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|call| *call == command)
                .count()
        }
    }

    #[async_trait::async_trait]
    impl AdbDriver for ScanFake {
        async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
            let command = args.join(" ");
            self.calls.lock().unwrap().push(command.clone());
            let mut routes = self.replies.lock().unwrap();
            let route = routes
                .get_mut(&command)
                .unwrap_or_else(|| panic!("Unexpected mock command: {command}"));
            let reply = if route.len() > 1 {
                route.pop_front().unwrap()
            } else {
                route.front().unwrap().clone()
            };
            match reply {
                Reply::Text(stdout) => Ok(AdbOutput {
                    stdout,
                    stderr: String::new(),
                    exit_code: Some(0),
                }),
                Reply::Error(message) => Err(AdbError::Transport(message)),
                Reply::Nonzero(stdout) => Ok(AdbOutput {
                    stdout,
                    stderr: String::new(),
                    exit_code: Some(1),
                }),
            }
        }
        async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
            panic!("Scan command stage must not query a TV profile")
        }
    }

    #[tokio::test(start_paused = true)]
    async fn mdns_failure_preserves_sweep_results_and_is_not_empty_discovery() {
        const FAILED: &str = "Looking for TVs that announce themselves on the network failed";
        for nonzero in [false, true] {
            let fake = ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]);
            let fake = if nonzero {
                fake.nonzero(&["mdns", "services"], "enumeration unavailable")
            } else {
                fake.on(&["mdns", "services"], &[Err("enumeration unavailable")])
            };
            let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
                .await
                .unwrap();
            assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
            assert!(result.failed.is_empty());
            assert!(result.message.starts_with("Scanned 192.0.2.x"));
            assert!(result.message.contains(FAILED));
            assert!(result.message.contains("enumeration unavailable"));
            assert_eq!(fake.count("mdns services"), 1);
        }
        // A clean scan that saw no advertisements is not a failure.
        let fake = ScanFake::default();
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert!(result.found.is_empty());
        assert!(!result.message.contains("announce themselves"));
        assert_eq!(fake.count("mdns services"), 1);
        // Nothing on port 5555 with discovery failed leads with the failure,
        // not with "nothing found" advice.
        let fake = ScanFake::default().on(&["mdns", "services"], &[Err("enumeration unavailable")]);
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert!(result.found.is_empty());
        assert_eq!(
            result.message,
            "No device on 192.0.2.x answered on the ADB port, and looking for TVs that announce \
             themselves on the network failed (transport error: enumeration unavailable). Try \
             Scan LAN again, or use Add by IP."
        );
    }

    #[tokio::test(start_paused = true)]
    async fn mdns_failure_after_a_failed_endpoint_starts_a_new_sentence() {
        let fake = ScanFake::default()
            .on(&["connect", "192.0.2.1:5555"], &[Ok("failed to connect")])
            .on(&["mdns", "services"], &[Err("enumeration unavailable")]);
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.failed, vec!["192.0.2.1:5555"]);
        assert!(
            result
                .message
                .contains(". Looking for TVs that announce themselves on the network failed"),
            "{}",
            result.message
        );
        assert!(!result.message.contains(".. "), "{}", result.message);
    }

    #[tokio::test(start_paused = true)]
    async fn adb_without_mdns_says_it_is_too_old_instead_of_try_again() {
        for reply in [
            "adb: unknown command mdns",
            "Android Debug Bridge version 1.0.39\nglobal options:",
        ] {
            let fake = ScanFake::default().nonzero(&["mdns", "services"], reply);
            let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
            assert!(
                result.message.contains("this adb is too old"),
                "{}",
                result.message
            );
            assert!(result.message.contains("Download platform-tools"));
            assert!(!result.message.contains("Try Scan LAN again"));
            assert!(!result.message.contains("global options"));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn positive_connect_text_requires_exact_target_readiness() {
        for state in ["offline", "unauthorized"] {
            let fake = ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("already connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok(state)]);
            let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
                .await
                .unwrap();
            ScanFake::emit_fixture(&format!("after-{state}"), &result);
            assert!(result.connected.is_empty(), "{state} is not ready");
            if state == "unauthorized" {
                assert_eq!(result.unauthorized, vec!["192.0.2.1:5555"]);
            } else {
                assert_eq!(result.failed, vec!["192.0.2.1:5555"]);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_healthy_tv_does_not_confirm_a_missing_target() {
        let fake = ScanFake::default()
            .on(&["devices"], &[Ok("192.0.2.2:5555\tdevice\n")])
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("connected to 192.0.2.1:5555")],
            )
            .on(
                &["-s", "192.0.2.1:5555", "get-state"],
                &[Err("device '192.0.2.1:5555' not found")],
            );
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert!(result.connected.is_empty());
        assert!(result.message.contains("not found"));
        assert_eq!(fake.count("-s 192.0.2.2:5555 get-state"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn startup_and_target_errors_are_retained_in_scan_feedback() {
        let fake = ScanFake::default()
            .on(&["start-server"], &[Err("server startup reply lost")])
            .on(&["connect", "192.0.2.1:5555"], &[Err("No route to host")]);
        let (result, facts) = scan_command_stage_with_attempts(
            &fake,
            "192.0.2",
            &["192.0.2.1".into()],
            None,
            NativeAttempts::new(),
        )
        .await
        .unwrap();
        assert_eq!(facts.attempted, 1);
        assert!(facts
            .startup_error
            .as_deref()
            .unwrap()
            .contains("server startup reply lost"));
        assert!(facts
            .failure_details
            .iter()
            .any(|detail| detail.contains("No route to host")));
        assert_eq!(
            scan_report_reason(&result),
            Some(DiagReason::ScanConnectFailed)
        );
        ScanFake::emit_fixture("after-startup-failure", &result);
        assert!(result.message.contains("server startup reply lost"));
        assert!(result.message.contains("192.0.2.1:5555"));
        assert!(result.message.contains("No route to host"));
    }
    #[tokio::test(start_paused = true)]
    async fn fresh_and_already_connected_targets_must_both_be_ready() {
        for output in [
            "connected to 192.0.2.1:5555",
            "already connected to 192.0.2.1:5555",
        ] {
            let fake = ScanFake::default()
                .on(&["connect", "192.0.2.1:5555"], &[Ok(output)])
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok(" device\n")]);
            let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
                .await
                .unwrap();
            assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
            assert!(result.failed.is_empty());
            assert_eq!(fake.count("connect 192.0.2.1:5555"), 1);
            assert_eq!(fake.count("-s 192.0.2.1:5555 get-state"), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn bounded_retry_can_observe_readiness_after_an_offline_result() {
        let fake = ScanFake::default()
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("connected to 192.0.2.1:5555")],
            )
            .on(
                &["-s", "192.0.2.1:5555", "get-state"],
                &[Ok("offline"), Ok("device")],
            );
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
        assert!(result.failed.is_empty());
        assert_eq!(fake.count("connect 192.0.2.1:5555"), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn authorization_pending_waits_for_a_later_user_scan_without_retrying() {
        let fake = ScanFake::default()
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("already connected to 192.0.2.1:5555")],
            )
            .on(
                &["-s", "192.0.2.1:5555", "get-state"],
                &[Ok("unauthorized"), Ok("device")],
            );
        let first = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(first.unauthorized, vec!["192.0.2.1:5555"]);
        assert!(first.connected.is_empty());
        assert!(first.failed.is_empty());
        assert!(first.message.contains("Request approval"));
        assert_eq!(fake.count("connect 192.0.2.1:5555"), 1);
        let next = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(next.connected, vec!["192.0.2.1:5555"]);
        assert!(next.unauthorized.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn held_and_failed_authentication_results_are_not_redialled() {
        let held = ScanFake::default().on(&["devices"], &[Ok("192.0.2.1:5555\tunauthorized\n")]);
        let result = scan_command_stage(&held, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.unauthorized, vec!["192.0.2.1:5555"]);
        assert_eq!(held.count("connect 192.0.2.1:5555"), 0);
        let auth_error = ScanFake::default().on(
            &["connect", "192.0.2.1:5555"],
            &[Err("failed to authenticate to 192.0.2.1:5555")],
        );
        let result = scan_command_stage(&auth_error, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.unauthorized, vec!["192.0.2.1:5555"]);
        assert_eq!(auth_error.count("connect 192.0.2.1:5555"), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_existing_advertised_transport_is_probed_by_its_exact_key() {
        for status in ["device", "offline"] {
            let fake = ScanFake::default()
                .on(
                    &["mdns", "services"],
                    &[Ok("adb-fixture\t_adb-tls-connect._tcp\t192.0.2.1:40000\n")],
                )
                .on(
                    &["devices"],
                    &[Ok("adb-fixture._adb-tls-connect._tcp\tdevice\n")],
                )
                .on(
                    &["-s", "adb-fixture._adb-tls-connect._tcp", "get-state"],
                    &[Ok(status)],
                );
            let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
            assert_eq!(result.found, vec!["192.0.2.1:40000"]);
            if status == "device" {
                assert_eq!(result.connected, vec!["192.0.2.1:40000"]);
            } else {
                assert!(result.connected.is_empty());
                assert_eq!(result.failed, vec!["192.0.2.1:40000"]);
            }
            assert_eq!(fake.count("connect 192.0.2.1:40000"), 0);
            assert_eq!(fake.count("-s 192.0.2.1:40000 get-state"), 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn startup_uncertainty_remains_visible_even_when_the_target_is_ready() {
        let fake = ScanFake::default()
            .on(&["start-server"], &[Err("startup response lost")])
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("connected to 192.0.2.1:5555")],
            )
            .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]);
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
        assert!(result.message.contains("startup was not confirmed"));
        assert!(result.message.contains("startup response lost"));
    }

    #[tokio::test(start_paused = true)]
    async fn empty_and_nonzero_probes_cannot_confirm_readiness() {
        let empty = ScanFake::default()
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("connected to 192.0.2.1:5555")],
            )
            .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("")]);
        assert!(scan_command_stage(&empty, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap()
            .connected
            .is_empty());
        let nonzero = ScanFake::default()
            .on(
                &["connect", "192.0.2.1:5555"],
                &[Ok("connected to 192.0.2.1:5555")],
            )
            .nonzero(&["-s", "192.0.2.1:5555", "get-state"], "device");
        let result = scan_command_stage(&nonzero, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert!(result.connected.is_empty());
        assert!(result.message.contains("exited Some(1)"));
    }

    #[tokio::test(start_paused = true)]
    async fn failure_details_are_bounded_while_endpoint_lists_stay_complete() {
        let long = format!("No route to host \u{001b}{}", "界".repeat(2000));
        let mut fake = ScanFake::default().on(&["start-server"], &[Err(&long)]);
        let swept: Vec<String> = (1..=9).map(|n| format!("192.0.2.{n}")).collect();
        for host in &swept {
            fake = fake.on(&["connect", &format!("{host}:5555")], &[Err(&long)]);
        }
        let result = scan_command_stage(&fake, "192.0.2", &swept).await.unwrap();
        assert_eq!(result.found.len(), 9);
        assert_eq!(result.failed.len(), 9);
        assert!(result.message.contains("9 failed"));
        assert!(result.message.contains("3 more failed endpoints"));
        assert!(result.message.chars().count() < 1900);
        assert!(!result.message.chars().any(char::is_control));
        assert!(result.message.contains('…'));
        assert!(result.details.is_empty());
        assert!(serde_json::to_value(&result)
            .unwrap()
            .get("details")
            .is_none());
    }

    struct NativeScanFake {
        adb: ScanFake,
        report: Result<NativeDiscoveryReport, String>,
        progress: atv_optimizer_core::adb::ScanConnectionProgress,
        delay: Duration,
        active: std::sync::atomic::AtomicUsize,
        peak: std::sync::atomic::AtomicUsize,
        /// Routes still connecting when the scan asks.
        pending_routes: Vec<String>,
    }

    impl NativeScanFake {
        fn new(adb: ScanFake) -> Self {
            Self {
                adb,
                report: Ok(NativeDiscoveryReport {
                    advertisements: Vec::new(),
                    warnings: Vec::new(),
                    observation_max_age_ms: 30_000,
                }),
                progress: Default::default(),
                delay: Duration::ZERO,
                pending_routes: Vec::new(),
                active: std::sync::atomic::AtomicUsize::new(0),
                peak: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    struct ActiveConnect<'a>(&'a std::sync::atomic::AtomicUsize);

    impl Drop for ActiveConnect<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[async_trait::async_trait]
    impl AdbDriver for NativeScanFake {
        fn uses_host_server(&self) -> bool {
            false
        }

        async fn discover_network(&self) -> AdbResult<NativeDiscoveryReport> {
            self.report.clone().map_err(AdbError::Transport)
        }

        async fn scan_connection_progress(
            &self,
        ) -> atv_optimizer_core::adb::ScanConnectionProgress {
            self.progress.clone()
        }

        async fn forget_failed_scan_connect(&self, address: &str) {
            self.adb
                .calls
                .lock()
                .unwrap()
                .push(format!("forget {address}"));
        }

        async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
            assert!(
                !matches!(args, ["start-server"] | ["kill-server"] | ["mdns", ..]),
                "native scan must not use host server commands"
            );
            self.adb.raw(args).await
        }

        async fn scan_connect(
            &self,
            address: &str,
            valid_for: Duration,
        ) -> AdbResult<ScanConnectOutcome> {
            assert!(!valid_for.is_zero());
            if self.pending_routes.iter().any(|route| route == address) {
                return Ok(ScanConnectOutcome::Pending);
            }
            if !self.delay.is_zero() {
                let active = self
                    .active
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                    + 1;
                self.peak
                    .fetch_max(active, std::sync::atomic::Ordering::SeqCst);
                let _active = ActiveConnect(&self.active);
                tokio::time::sleep(self.delay.min(Duration::from_millis(250))).await;
                return Ok(ScanConnectOutcome::Pending);
            }
            if attached_serials(self)
                .await
                .iter()
                .any(|(serial, status)| serial == address && *status == DeviceStatus::Device)
            {
                return match verify_target(self, address).await.outcome {
                    ConnectOutcome::Connected => Ok(ScanConnectOutcome::Ready),
                    _ => Err(AdbError::Transport("fixture readiness failed".into())),
                };
            }
            let result = adb_connect(self, address).await;
            match result.outcome {
                ConnectOutcome::Connected => Ok(ScanConnectOutcome::Ready),
                ConnectOutcome::Unauthorized => Ok(ScanConnectOutcome::NotAllowed),
                ConnectOutcome::Failed => Err(AdbError::Transport(result.detail)),
            }
        }

        async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
            panic!("scan must not run a device mutation or profile query")
        }
    }

    fn native_advertisement(
        endpoint: &str,
        kind: NativeServiceKind,
    ) -> atv_optimizer_core::adb::NativeAdvertisement {
        let socket: std::net::SocketAddr = endpoint.parse().unwrap();
        atv_optimizer_core::adb::NativeAdvertisement {
            service_kind: kind,
            instance: "fixture._adb._tcp.local.".into(),
            address: socket.ip().to_string(),
            port: socket.port(),
            interface_name: Some("fixture".into()),
            interface_index: Some(7),
            scope_id: match socket {
                std::net::SocketAddr::V6(socket) => Some(socket.scope_id()),
                _ => None,
            },
            connect_address: Some(endpoint.into()),
            observed_age_ms: 0,
            cached: false,
            warning: None,
        }
    }

    /// Sweeps in order: each call records its stats and yields its hosts.
    struct ScriptedSweeper {
        sweeps: Mutex<std::collections::VecDeque<(SweepStats, BoxStream<'static, String>)>>,
        calls: std::sync::atomic::AtomicUsize,
    }

    impl ScriptedSweeper {
        fn new(sweeps: Vec<(SweepStats, BoxStream<'static, String>)>) -> Self {
            Self {
                sweeps: Mutex::new(sweeps.into()),
                calls: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    impl Sweeper for ScriptedSweeper {
        fn sweep<'s>(&self, stats: &'s mut SweepStats) -> BoxStream<'s, String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (recorded, hosts) = self
                .sweeps
                .lock()
                .unwrap()
                .pop_front()
                .expect("an unexpected extra sweep");
            *stats = recorded;
            hosts
        }
    }

    fn sweep_stats(probed: usize, open: usize, refused: usize, timeouts: usize) -> SweepStats {
        SweepStats {
            probed,
            open,
            refused,
            timeouts,
            elapsed: Duration::from_millis(13),
        }
    }

    #[tokio::test]
    async fn a_sweep_the_network_refused_outright_runs_once_more_after_discovery() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]),
        );
        fake.report.as_mut().unwrap().advertisements = vec![native_advertisement(
            "192.0.2.2:40000",
            NativeServiceKind::TlsPairing,
        )];
        // What the driver reports for a finished scan job.
        fake.progress.ready.push("192.0.2.1:5555".into());
        // First launch: every probe failed at once (no route yet).
        let sweeper = ScriptedSweeper::new(vec![
            (sweep_stats(254, 0, 0, 0), stream::empty().boxed()),
            (
                sweep_stats(254, 1, 3, 250),
                stream::iter(["192.0.2.1".to_string()]).boxed(),
            ),
        ]);
        let (result, _, stats) = progressive_native_scan_with_facts(&fake, "192.0.2", &sweeper)
            .await
            .unwrap();
        assert_eq!(sweeper.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(result.connected, ["192.0.2.1:5555"]);
        assert_eq!(stats.open, 1, "the report describes the sweep that counted");
    }

    #[tokio::test]
    async fn a_quiet_subnet_is_swept_once() {
        let fake = NativeScanFake::new(ScanFake::default());
        for stats in [sweep_stats(254, 0, 4, 250), sweep_stats(254, 0, 0, 254)] {
            let sweeper = ScriptedSweeper::new(vec![(stats, stream::empty().boxed())]);
            let (result, _, _) = progressive_native_scan_with_facts(&fake, "192.0.2", &sweeper)
                .await
                .unwrap();
            assert_eq!(sweeper.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
            assert!(result.found.is_empty());
        }
    }

    #[tokio::test]
    async fn a_tv_that_has_not_allowed_this_computer_is_unauthorized_on_one_route_only() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("failed to authenticate to 192.0.2.1:5555: this TV has not allowed this computer yet")],
                )
                .on(&["connect", "[fe80::1%7]:5555"], &[Ok("connected to [fe80::1%7]:5555")]),
        );
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert_eq!(result.unauthorized, ["192.0.2.1:5555"]);
        assert!(result.failed.is_empty() && result.connected.is_empty());
        assert_eq!(
            fake.adb.count("connect [fe80::1%7]:5555"),
            0,
            "one row per TV route"
        );
        assert!(result.message.contains("hasn't allowed this computer yet"));
        assert!(result.message.contains("Request approval"));
        assert!(!result.message.contains("approve the prompt"));
        assert_eq!(scan_report_reason(&result), None);
    }

    #[tokio::test]
    async fn only_a_recent_refusal_on_a_sibling_route_skips_the_other_route() {
        // The driver reports a refusal in `not_allowed` only while it is
        // recent; an older one is left out, and must not hide a working route.
        for recent in [true, false] {
            let mut fake = NativeScanFake::new(
                ScanFake::default()
                    .on(&["connect", "192.0.2.1:5555"], &[Err("route unavailable")])
                    .on(
                        &["connect", "[fe80::1%7]:5555"],
                        &[Ok("connected to [fe80::1%7]:5555")],
                    )
                    .on(&["-s", "[fe80::1%7]:5555", "get-state"], &[Ok("device")]),
            );
            if recent {
                fake.progress.not_allowed.push("192.0.2.1:5555".into());
            }
            fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
                .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
                .to_vec();
            let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
            assert_eq!(
                fake.adb.count("connect [fe80::1%7]:5555"),
                usize::from(!recent),
                "recent: {recent}"
            );
            if !recent {
                assert_eq!(result.connected, ["[fe80::1%7]:5555"]);
            }
        }
    }

    #[tokio::test]
    async fn a_swept_tv_that_was_not_allowed_keeps_that_result_in_the_summary() {
        let mut fake = NativeScanFake::new(ScanFake::default());
        fake.progress.not_allowed.push("192.0.2.1:5555".into());
        let result = scan_command_stage_with_attempts(
            &fake,
            "192.0.2",
            &["192.0.2.1".into()],
            None,
            NativeAttempts::from([("192.0.2.1:5555".into(), Ok(ScanConnectOutcome::NotAllowed))]),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(result.unauthorized, ["192.0.2.1:5555"]);
        assert!(result.failed.is_empty());
    }

    #[tokio::test]
    async fn native_sweep_admits_before_sweep_and_discovery_finish_without_redial() {
        use atv_optimizer_core::adb::{ScanConnectionFailure, ScanConnectionProgress};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        use tokio::sync::Notify;

        struct ProgressiveFake {
            discovery_started: Notify,
            release_discovery: Notify,
            admitted: Notify,
            calls: AtomicUsize,
            reject_admission: bool,
            progress: Mutex<ScanConnectionProgress>,
        }
        #[async_trait::async_trait]
        impl AdbDriver for ProgressiveFake {
            fn uses_host_server(&self) -> bool {
                false
            }
            async fn discover_network(&self) -> AdbResult<NativeDiscoveryReport> {
                self.discovery_started.notify_one();
                self.release_discovery.notified().await;
                Ok(NativeDiscoveryReport {
                    advertisements: vec![native_advertisement(
                        "192.0.2.1:5555",
                        NativeServiceKind::LegacyAdb,
                    )],
                    warnings: Vec::new(),
                    observation_max_age_ms: 30_000,
                })
            }
            async fn scan_connect(
                &self,
                address: &str,
                _: Duration,
            ) -> AdbResult<ScanConnectOutcome> {
                assert_eq!(address, "192.0.2.1:5555");
                assert_eq!(
                    self.calls.fetch_add(1, Ordering::SeqCst),
                    0,
                    "final scan must not retry the early attempt"
                );
                self.progress.lock().unwrap().pending.push(address.into());
                self.admitted.notify_one();
                if self.reject_admission {
                    Err(AdbError::Transport("fixture admission rejected".into()))
                } else {
                    Ok(ScanConnectOutcome::Pending)
                }
            }
            async fn scan_connection_progress(&self) -> ScanConnectionProgress {
                self.progress.lock().unwrap().clone()
            }
            async fn raw(&self, _: &[&str]) -> AdbResult<AdbOutput> {
                panic!("progressive native scan must not probe sockets to summarize its jobs")
            }
            async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
                panic!("scan must not query device properties")
            }
        }

        for outcome in ["ready", "pending", "failed", "removed", "rejected"] {
            let fake = Arc::new(ProgressiveFake {
                discovery_started: Notify::new(),
                release_discovery: Notify::new(),
                admitted: Notify::new(),
                calls: AtomicUsize::new(0),
                reject_admission: outcome == "rejected",
                progress: Mutex::new(ScanConnectionProgress::default()),
            });
            let worker = fake.clone();
            let release_sweep = Arc::new(Notify::new());
            let sweep_gate = release_sweep.clone();
            let scan = tokio::spawn(async move {
                let sweep = stream::unfold((false, sweep_gate), |(emitted, gate)| async move {
                    if emitted {
                        gate.notified().await;
                        None
                    } else {
                        Some(("192.0.2.1".into(), (true, gate)))
                    }
                });
                let sweeper = ScriptedSweeper::new(vec![(SweepStats::default(), sweep.boxed())]);
                progressive_native_scan_with_facts(worker.as_ref(), "192.0.2", &sweeper)
                    .await
                    .map(|(result, facts, _)| (result, facts))
            });
            tokio::time::timeout(Duration::from_secs(1), fake.discovery_started.notified())
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(1), fake.admitted.notified())
                .await
                .unwrap();
            assert!(!scan.is_finished(), "discovery is still blocked");
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
            let target = "192.0.2.1:5555".to_string();
            let mut progress = ScanConnectionProgress::default();
            match outcome {
                "ready" => progress.ready.push(target.clone()),
                "pending" => progress.pending.push(target.clone()),
                "failed" => progress.failed.push(ScanConnectionFailure {
                    address: target.clone(),
                    message: "fixture handshake failed".into(),
                }),
                _ => {}
            }
            *fake.progress.lock().unwrap() = progress;
            fake.release_discovery.notify_one();
            tokio::task::yield_now().await;
            assert!(
                !scan.is_finished(),
                "remaining subnet probes are still blocked"
            );
            release_sweep.notify_one();
            let (result, facts) = tokio::time::timeout(Duration::from_secs(1), scan)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
            assert_eq!(facts.attempted, 1);
            assert_eq!(result.found, vec![target.clone()]);
            assert!(result.unauthorized.is_empty());
            assert_eq!(
                scan_report_reason(&result),
                if matches!(outcome, "ready" | "pending") {
                    None
                } else {
                    Some(DiagReason::ScanConnectFailed)
                }
            );
            match outcome {
                "ready" => assert_eq!(result.connected, vec![target]),
                "pending" => assert_eq!(result.pending, vec![target]),
                _ => {
                    assert_eq!(result.failed, vec![target]);
                    let expected = match outcome {
                        "failed" => "fixture handshake failed",
                        "rejected" => "fixture admission rejected",
                        _ => "canceled or removed",
                    };
                    assert!(result
                        .details
                        .iter()
                        .any(|detail| detail.contains(expected)));
                }
            }
        }
    }

    #[tokio::test]
    async fn native_scan_connects_nonadvertising_shield_without_host_commands() {
        let fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]),
        );
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
        assert_eq!(fake.adb.count("connect 192.0.2.1:5555"), 1);
    }

    #[tokio::test]
    async fn native_mdns_failure_keeps_legacy_scan_and_diagnostic() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]),
        );
        fake.report = Err("multicast unavailable".into());
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
        assert!(result
            .details
            .iter()
            .any(|detail| detail.contains("multicast unavailable")));
    }

    #[tokio::test]
    async fn native_scan_does_not_reauthenticate_an_already_ready_tv() {
        let fake = NativeScanFake::new(
            ScanFake::default()
                .on(&["devices"], &[Ok("192.0.2.1:5555\tdevice\n")])
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]),
        );
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:5555"]);
        assert_eq!(fake.adb.count("connect 192.0.2.1:5555"), 0);
    }

    #[tokio::test]
    async fn native_authorization_timeout_is_not_retried_or_reported_ready() {
        let fake = NativeScanFake::new(ScanFake::default().on(
            &["connect", "192.0.2.1:5555"],
            &[Err("The TV closed the connection before authorization finished. Try again and choose Allow on the TV prompt within 30 seconds.")],
        ));
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert!(result.connected.is_empty());
        assert_eq!(result.failed, vec!["192.0.2.1:5555"]);
        assert!(result
            .details
            .iter()
            .any(|detail| detail.contains("Allow on the TV prompt")));
        assert_eq!(fake.adb.count("connect 192.0.2.1:5555"), 1);
    }

    #[tokio::test]
    async fn native_discovery_uses_fresh_connect_port_and_keeps_pairing_separate() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "192.0.2.1:40000"],
                    &[Ok("connected to 192.0.2.1:40000")],
                )
                .on(&["-s", "192.0.2.1:40000", "get-state"], &[Ok("device")]),
        );
        let report = fake.report.as_mut().unwrap();
        report.advertisements.push(native_advertisement(
            "192.0.2.1:40000",
            NativeServiceKind::TlsConnect,
        ));
        report.advertisements.push(native_advertisement(
            "192.0.2.2:41000",
            NativeServiceKind::TlsPairing,
        ));
        let mut cached = native_advertisement("192.0.2.3:5555", NativeServiceKind::LegacyAdb);
        cached.cached = true;
        report.advertisements.push(cached);
        let mut expired = native_advertisement("192.0.2.4:5555", NativeServiceKind::LegacyAdb);
        expired.observed_age_ms = 30_000;
        report.advertisements.push(expired);
        let result = scan_command_stage(&fake, "192.0.2", &["192.0.2.1".into()])
            .await
            .unwrap();
        assert_eq!(result.connected, vec!["192.0.2.1:40000"]);
        assert_eq!(result.needs_pairing, vec!["192.0.2.2:41000"]);
        assert_eq!(result.found.len(), 2);
        let choices = result.native_discovery.as_ref().unwrap();
        assert_eq!(choices.advertisements.len(), 4);
        assert!(choices.advertisements[2].cached);
        assert!(choices.advertisements[3].observed_age_ms >= choices.observation_max_age_ms);
        assert_eq!(fake.adb.count("connect 192.0.2.1:5555"), 0);
        assert_eq!(fake.adb.count("connect 192.0.2.2:41000"), 0);
    }

    #[test]
    fn native_discovery_preserves_ipv6_scope_and_rechecks_age() {
        let report = NativeDiscoveryReport {
            advertisements: vec![native_advertisement(
                "[fe80::1234%7]:5555",
                NativeServiceKind::LegacyAdb,
            )],
            warnings: Vec::new(),
            observation_max_age_ms: 30_000,
        };
        assert_eq!(
            native_mdns_services(&report, Duration::ZERO)[0].endpoint(),
            "[fe80::1234%7]:5555"
        );
        assert!(native_mdns_services(&report, Duration::from_secs(30)).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn native_scan_returns_pending_without_waiting_for_authorization() {
        let swept: Vec<String> = (1..=8).map(|n| format!("192.0.2.{n}")).collect();
        let mut adb = ScanFake::default();
        for host in &swept {
            let target = format!("{host}:5555");
            adb = adb
                .on(
                    &["connect", &target],
                    &[Ok(&format!("connected to {target}"))],
                )
                .on(&["-s", &target, "get-state"], &[Ok("device")]);
        }
        let mut fake = NativeScanFake::new(adb);
        fake.delay = Duration::from_secs(30);
        let started = tokio::time::Instant::now();
        let result = scan_command_stage(&fake, "192.0.2", &swept).await.unwrap();
        assert_eq!(fake.peak.load(std::sync::atomic::Ordering::SeqCst), 4);
        assert_eq!(fake.active.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(started.elapsed(), Duration::from_millis(500));
        assert!(result.connected.is_empty());
        assert!(result.unauthorized.is_empty());
        assert!(result.failed.is_empty());
        assert_eq!(result.pending.len(), 8);
        assert_eq!(fake.adb.count("devices"), 0);
        assert!(result.message.contains("8 still connecting"));
        assert!(result.message.contains("appear automatically"));
        assert_eq!(
            serde_json::to_value(&result).unwrap()["pending"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
    }

    #[tokio::test]
    async fn native_scan_does_not_refresh_an_old_discovery_timestamp() {
        let fake = NativeScanFake::new(ScanFake::default());
        let report = NativeDiscoveryReport {
            advertisements: vec![native_advertisement(
                "192.0.2.9:40000",
                NativeServiceKind::TlsConnect,
            )],
            warnings: Vec::new(),
            observation_max_age_ms: 30_000,
        };
        let result = scan_command_stage_with_discovery(
            &fake,
            "192.0.2",
            &[],
            Some(Ok((report, Instant::now() - Duration::from_secs(31)))),
        )
        .await
        .unwrap();
        assert!(result.found.is_empty());
        assert!(result.pending.is_empty());
        assert_eq!(fake.adb.count("connect 192.0.2.9:40000"), 0);
        let choices = result.native_discovery.unwrap();
        assert!(choices.advertisements[0].observed_age_ms >= 31_000);
    }

    #[tokio::test]
    async fn native_scan_stops_after_one_ready_route_for_an_advertisement() {
        let endpoints = [
            "[2001:db8::1]:5555",
            "[2001:db8::2]:5555",
            "[2001:db8::3]:5555",
            "[2001:db8::4]:5555",
            "192.0.2.1:5555",
        ];
        let mut adb = ScanFake::default();
        for endpoint in endpoints {
            adb = if endpoint == endpoints[0] || endpoint == endpoints[4] {
                adb.on(
                    &["connect", endpoint],
                    &[Ok(&format!("connected to {endpoint}"))],
                )
                .on(&["-s", endpoint, "get-state"], &[Ok("device")])
            } else {
                adb.on(&["connect", endpoint], &[Err("fixture route unavailable")])
            };
        }
        let mut fake = NativeScanFake::new(adb);
        let report = fake.report.as_mut().unwrap();
        report.advertisements = endpoints
            .iter()
            .map(|endpoint| native_advertisement(endpoint, NativeServiceKind::LegacyAdb))
            .collect();
        report.warnings.push("fixture multicast warning".into());
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        let calls = fake.adb.calls.lock().unwrap();
        let connect_calls: Vec<_> = calls
            .iter()
            .filter(|call| call.starts_with("connect "))
            .collect();
        assert_eq!(connect_calls[0], "connect 192.0.2.1:5555");
        assert_eq!(connect_calls.len(), 1);
        assert_eq!(result.found, ["192.0.2.1:5555"]);
        assert_eq!(result.connected, ["192.0.2.1:5555"]);
        assert!(result.failed.is_empty());
        assert!(!result.message.contains("device"));
        assert!(!result.message.contains("fixture"));
        assert_eq!(result.details.len(), 1);
        assert!(result
            .details
            .iter()
            .any(|detail| detail == "fixture multicast warning"));
        assert_eq!(
            serde_json::to_value(&result).unwrap()["details"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn native_scan_tries_ipv6_if_the_ipv4_route_fails() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(&["connect", "192.0.2.1:5555"], &[Err("route unavailable")])
                .on(
                    &["connect", "[fe80::1%7]:5555"],
                    &[Ok("connected to [fe80::1%7]:5555")],
                )
                .on(&["-s", "[fe80::1%7]:5555", "get-state"], &[Ok("device")]),
        );
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert_eq!(result.connected, ["[fe80::1%7]:5555"]);
        // The failed IPv4 route is the same TV, not a second failed row.
        assert!(result.failed.is_empty());
        assert_eq!(result.found, ["[fe80::1%7]:5555"]);
        assert_eq!(fake.adb.count("connect [fe80::1%7]:5555"), 1);
        assert_eq!(fake.adb.count("forget 192.0.2.1:5555"), 1);
        assert_eq!(fake.adb.count("disconnect 192.0.2.1:5555"), 0);
    }

    #[tokio::test]
    async fn a_pending_ipv4_route_is_kept_when_another_route_answers() {
        // The IPv4 attempt may only be waiting for a scan slot; forgetting it
        // would cancel the route the scan prefers.
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "[fe80::1%7]:5555"],
                    &[Ok("connected to [fe80::1%7]:5555")],
                )
                .on(&["-s", "[fe80::1%7]:5555", "get-state"], &[Ok("device")]),
        );
        fake.pending_routes.push("192.0.2.1:5555".into());
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let (result, facts) =
            scan_command_stage_with_attempts(&fake, "192.0.2", &[], None, NativeAttempts::new())
                .await
                .unwrap();
        assert_eq!(result.connected, ["[fe80::1%7]:5555"]);
        assert_eq!(result.pending, ["192.0.2.1:5555"]);
        assert_eq!(fake.adb.count("forget 192.0.2.1:5555"), 0);
        assert_eq!(fake.adb.count("disconnect 192.0.2.1:5555"), 0);
        assert_eq!(facts.attempted, 2);
    }

    #[tokio::test]
    async fn a_forgotten_route_still_counts_as_attempted() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(&["connect", "192.0.2.1:5555"], &[Err("route unavailable")])
                .on(
                    &["connect", "[fe80::1%7]:5555"],
                    &[Ok("connected to [fe80::1%7]:5555")],
                )
                .on(&["-s", "[fe80::1%7]:5555", "get-state"], &[Ok("device")]),
        );
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let (result, facts) =
            scan_command_stage_with_attempts(&fake, "192.0.2", &[], None, NativeAttempts::new())
                .await
                .unwrap();
        assert_eq!(result.connected, ["[fe80::1%7]:5555"]);
        assert_eq!(fake.adb.count("forget 192.0.2.1:5555"), 1);
        assert_eq!(facts.attempted, 2);
    }

    #[tokio::test]
    async fn native_scan_rechecks_a_previous_success_before_skipping_fallbacks() {
        let mut fake = NativeScanFake::new(
            ScanFake::default()
                .on(
                    &["connect", "[fe80::1%7]:5555"],
                    &[Err("old route is gone")],
                )
                .on(
                    &["connect", "192.0.2.1:5555"],
                    &[Ok("connected to 192.0.2.1:5555")],
                )
                .on(&["-s", "192.0.2.1:5555", "get-state"], &[Ok("device")]),
        );
        fake.progress.ready.push("[fe80::1%7]:5555".into());
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert_eq!(result.connected, ["192.0.2.1:5555"]);
        assert!(result.failed.is_empty());
        assert_eq!(fake.adb.count("connect 192.0.2.1:5555"), 1);
        assert_eq!(fake.adb.count("forget [fe80::1%7]:5555"), 1);
        assert_eq!(fake.adb.count("disconnect [fe80::1%7]:5555"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn native_scan_does_not_duplicate_an_observed_approval_request() {
        let mut fake = NativeScanFake::new(ScanFake::default());
        fake.delay = Duration::from_secs(30);
        fake.progress.pending.push("192.0.2.1:5555".into());
        fake.progress
            .awaiting_authorization
            .push("192.0.2.1:5555".into());
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert_eq!(result.pending, ["192.0.2.1:5555"]);
        assert_eq!(result.found, ["192.0.2.1:5555"]);
        assert_eq!(fake.peak.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn native_scan_reuses_a_sweep_route_without_dialing_its_advertised_aliases() {
        let mut fake = NativeScanFake::new(ScanFake::default());
        fake.progress.ready.push("192.0.2.1:5555".into());
        fake.report.as_mut().unwrap().advertisements = ["192.0.2.1:5555", "[fe80::1%7]:5555"]
            .map(|address| native_advertisement(address, NativeServiceKind::LegacyAdb))
            .to_vec();
        let result = scan_command_stage_with_attempts(
            &fake,
            "192.0.2",
            &["192.0.2.1".into()],
            None,
            NativeAttempts::from([("192.0.2.1:5555".into(), Ok(ScanConnectOutcome::Ready))]),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(result.connected, ["192.0.2.1:5555"]);
        assert_eq!(result.found, ["192.0.2.1:5555"]);
        assert_eq!(fake.adb.count("connect [fe80::1%7]:5555"), 0);
    }

    #[tokio::test]
    async fn native_scan_keeps_distinct_services_separate() {
        let mut adb = ScanFake::default();
        let mut advertisements = Vec::new();
        for (n, endpoint) in ["192.0.2.1:5555", "192.0.2.2:5555"].into_iter().enumerate() {
            adb = adb
                .on(
                    &["connect", endpoint],
                    &[Ok(&format!("connected to {endpoint}"))],
                )
                .on(&["-s", endpoint, "get-state"], &[Ok("device")]);
            let mut advertisement = native_advertisement(endpoint, NativeServiceKind::LegacyAdb);
            advertisement.instance = format!("fixture{n}._adb._tcp.local.");
            advertisements.push(advertisement);
        }
        let mut fake = NativeScanFake::new(adb);
        fake.report.as_mut().unwrap().advertisements = advertisements;
        let result = scan_command_stage(&fake, "192.0.2", &[]).await.unwrap();
        assert_eq!(result.connected.len(), 2);
        assert_eq!(result.found.len(), 2);
    }
}
