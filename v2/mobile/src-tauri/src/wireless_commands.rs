use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use atv_direct_adb::ConnectFailure;
use atv_optimizer_core::commands::{devices::ConnectResult, AppState};
use atv_optimizer_core::engine::cast_name::lookup_target;
use atv_optimizer_core::engine::detection::FireOsEvidence;
use atv_optimizer_core::engine::tv_companion::{
    evaluate_self_adb, is_loopback_host, SelfAdbPolicyInput, SelfAdbVerdict, SELF_ADB_DEFAULT_PORT,
    SELF_ADB_HOST,
};
use atv_optimizer_core::net::cast_display_name;
use serde::Serialize;
use tauri::State;
use tauri_plugin_atv_adb::{AdbExt, PhoneNetwork, RuntimeFormFactor};

use atv_optimizer_core::engine::telemetry_diag::{discovery_diag, error_codes, Diag, DiagReason};

use crate::wireless_adb::{
    DiscoveredAdbDevice, SharedWirelessAdb, WirelessStatus, DISCOVER_TIMEOUT_MS,
};

#[derive(Clone)]
pub struct MobileState {
    pub wireless: SharedWirelessAdb,
}

#[derive(Serialize)]
pub struct DiscoveryResult {
    pub devices: Vec<DiscoveredAdbDevice>,
    pub message: String,
}

/// Discovery that found nothing is reported (no log excerpt on the phone):
/// how long it browsed and the error code if it failed outright.
#[tauri::command]
pub async fn wireless_discover(
    app: tauri::AppHandle,
    app_state: State<'_, AppState>,
) -> Result<DiscoveryResult, String> {
    let started = std::time::Instant::now();
    let result = tokio::task::spawn_blocking(move || app.adb().discover(DISCOVER_TIMEOUT_MS))
        .await
        .map_err(|e| format!("wireless discovery task failed: {e}"))
        .and_then(|result| result.map_err(|e| e.to_string()));
    let found = result.as_ref().map_or(0, Vec::len);
    if found == 0 && app_state.telemetry.is_active() {
        app_state.telemetry.record_diagnostic(
            DiagReason::DiscoverEmpty,
            None,
            None,
            Diag {
                discovery: Some(discovery_diag(DISCOVER_TIMEOUT_MS, 0)),
                errors: result
                    .as_ref()
                    .err()
                    .map(|e| error_codes([e.as_str()]))
                    .unwrap_or_default(),
                ..Default::default()
            }
            .with_ms(started.elapsed()),
        );
    }
    let mut devices = result?;
    add_cast_names(&mut devices).await;
    let message = if devices.is_empty() {
        "No wireless-debugging pairing services found. Enter the TV's IP and pairing port manually."
            .to_string()
    } else {
        format!("Found {} wireless-debugging service(s).", devices.len())
    };
    Ok(DiscoveryResult { devices, message })
}

/// Whether the phone is on mobile data alone, for the setup screens' warning. Never
/// fails: anything unreadable is `unknown`, which warns about nothing.
#[tauri::command]
pub async fn phone_network(app: tauri::AppHandle) -> PhoneNetwork {
    tokio::task::spawn_blocking(move || app.adb().phone_network())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(PhoneNetwork::unknown)
}

/// Runtime Android TV form-factor info and local self-ADB policy verdict for
/// the Svelte frontend (`tvMode.svelte.ts` and TV onboarding).
#[derive(Debug, Clone, Serialize)]
pub struct TvRuntimeInfo {
    pub is_television: bool,
    pub has_leanback: bool,
    pub fire_os_evidence: FireOsEvidence,
    pub android_sdk: Option<u32>,
    pub distribution: &'static str,
    pub self_adb_supported: bool,
    pub self_adb_host: &'static str,
    pub self_adb_default_port: u16,
    pub self_adb_note: String,
}

fn parse_fire_os_evidence(raw: &str) -> FireOsEvidence {
    match raw.trim() {
        "fire_os" => FireOsEvidence::FireOs,
        "not_fire_os" => FireOsEvidence::NotFireOs,
        _ => FireOsEvidence::Unknown,
    }
}

fn build_tv_runtime_info(
    form: &RuntimeFormFactor,
    distribution: crate::play_billing::Distribution,
) -> TvRuntimeInfo {
    let fire_os = parse_fire_os_evidence(&form.fire_os_evidence);
    let comp_dist = distribution.to_companion_distribution();
    let verdict = evaluate_self_adb(&SelfAdbPolicyInput {
        distribution: comp_dist,
        is_television: form.is_television,
        fire_os,
        android_sdk: form.android_sdk,
        port: SELF_ADB_DEFAULT_PORT,
    });
    let (self_adb_supported, self_adb_note) = match verdict {
        SelfAdbVerdict::Allowed { note, .. } => (true, note),
        SelfAdbVerdict::Refused {
            reason, guidance, ..
        } => (false, format!("{reason} {guidance}")),
    };
    TvRuntimeInfo {
        is_television: form.is_television,
        has_leanback: form.has_leanback,
        fire_os_evidence: fire_os,
        android_sdk: form.android_sdk,
        distribution: comp_dist.as_str(),
        self_adb_supported,
        self_adb_host: SELF_ADB_HOST,
        self_adb_default_port: SELF_ADB_DEFAULT_PORT,
        self_adb_note,
    }
}

/// `tv_runtime_info` — expose runtime `UI_MODE_TYPE_TELEVISION`, build
/// distribution, and Fire OS loopback policy to the frontend. Never fails.
#[tauri::command]
pub async fn tv_runtime_info(
    app: tauri::AppHandle,
    billing: State<'_, crate::billing_commands::BillingCore>,
) -> Result<TvRuntimeInfo, String> {
    let distribution = billing.distribution();
    let form = tokio::task::spawn_blocking(move || app.adb().runtime_form_factor())
        .await
        .unwrap_or_default();
    Ok(build_tv_runtime_info(&form, distribution))
}

/// `wireless_connect_self` — connect the on-TV companion directly to this TV's
/// own local `adbd` (`127.0.0.1:5555` or Android 11+ Wireless Debugging port),
/// reusing the existing `WirelessAdb` / `atv-direct-adb` transport.
/// Explicitly refuses Fire OS where Amazon's `adbd` drops loopback connections.
#[tauri::command]
pub async fn wireless_connect_self(
    app: tauri::AppHandle,
    state: State<'_, MobileState>,
    app_state: State<'_, AppState>,
    billing: State<'_, crate::billing_commands::BillingCore>,
    request_id: u64,
    port: Option<u16>,
) -> Result<WirelessConnectResult, String> {
    let distribution = billing.distribution().to_companion_distribution();
    let form = tokio::task::spawn_blocking(move || app.adb().runtime_form_factor())
        .await
        .unwrap_or_default();
    let fire_os = parse_fire_os_evidence(&form.fire_os_evidence);
    let target_port = port.unwrap_or(SELF_ADB_DEFAULT_PORT);

    match evaluate_self_adb(&SelfAdbPolicyInput {
        distribution,
        is_television: form.is_television,
        fire_os,
        android_sdk: form.android_sdk,
        port: target_port,
    }) {
        SelfAdbVerdict::Refused {
            reason, guidance, ..
        } => Ok(WirelessConnectResult {
            ok: false,
            message: format!("{reason} {guidance}"),
            identity_mismatch: None,
            approval: None,
            host: None,
        }),
        SelfAdbVerdict::Allowed { host, port, .. } => {
            state.wireless.begin_request(request_id)?;
            app_state.drop_all_remote_sessions().await;
            let result = state
                .wireless
                .connect_saved_with_origin(
                    &host,
                    port,
                    request_id,
                    None,
                    atv_optimizer_core::engine::telemetry_diag::AuthOrigin::Connect,
                )
                .await;
            Ok(match result {
                Ok(message) => WirelessConnectResult {
                    ok: true,
                    message,
                    identity_mismatch: None,
                    approval: None,
                    host: Some(host),
                },
                Err(error) => error.into(),
            })
        }
    }
}

const CAST_NAME_TIMEOUT: Duration = Duration::from_millis(1_200);
const CAST_NAMES_BUDGET: Duration = Duration::from_millis(1_500);

/// Below Android 14 discovery skips Cast adverts (see `discoveryServiceTypes` in
/// the plugin), so a TV advertising only `adb-<serial>` has no name to show. Its
/// Cast endpoint reports the name its owner gave it. Display only: a name never
/// identifies a TV, and one already advertised is never replaced.
async fn add_cast_names(devices: &mut [DiscoveredAdbDevice]) {
    let mut hosts: Vec<Ipv4Addr> = devices
        .iter()
        .filter(|device| device.friendly_name.is_none())
        .filter_map(|device| lookup_target(&device.host))
        .collect();
    hosts.sort_unstable();
    hosts.dedup();
    if hosts.is_empty() {
        return;
    }
    let mut lookups = tokio::task::JoinSet::new();
    for ip in hosts {
        lookups.spawn(async move {
            (
                ip,
                cast_display_name(IpAddr::V4(ip), CAST_NAME_TIMEOUT).await,
            )
        });
    }
    let mut names: HashMap<Ipv4Addr, String> = HashMap::new();
    let collect = async {
        while let Some(joined) = lookups.join_next().await {
            if let Ok((ip, Some(name))) = joined {
                names.insert(ip, name);
            }
        }
    };
    // Dropping the set at the end aborts any lookup still running.
    let _ = tokio::time::timeout(CAST_NAMES_BUDGET, collect).await;
    for device in devices
        .iter_mut()
        .filter(|device| device.friendly_name.is_none())
    {
        if let Some(name) = lookup_target(&device.host).and_then(|ip| names.get(&ip)) {
            device.friendly_name = Some(name.clone());
        }
    }
}

#[tauri::command]
pub async fn wireless_pair(
    state: State<'_, MobileState>,
    host: String,
    port: u16,
    code: String,
) -> Result<ConnectResult, String> {
    match state.wireless.pair(host.trim(), port, code.trim()).await {
        Ok(message) => Ok(ConnectResult { ok: true, message }),
        Err(message) => Ok(ConnectResult { ok: false, message }),
    }
}

#[derive(serde::Serialize)]
pub struct WirelessConnectResult {
    ok: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    identity_mismatch: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approval: Option<&'static str>,
    /// The host as connected, after harmless typos were tidied
    /// (`192.168.1.8.` is `192.168.1.8`): the transport is listed under it.
    #[serde(skip_serializing_if = "Option::is_none")]
    host: Option<String>,
}

impl From<ConnectFailure> for WirelessConnectResult {
    fn from(error: ConnectFailure) -> Self {
        Self {
            ok: false,
            host: None,
            identity_mismatch: match error {
                ConnectFailure::IdentityMismatch { changed: true } => Some("changed"),
                ConnectFailure::IdentityMismatch { changed: false } => Some("unverified"),
                _ => None,
            },
            approval: match error {
                ConnectFailure::NotAllowed => Some("required"),
                ConnectFailure::NotApproved(_) => Some("requested"),
                _ => None,
            },
            message: match error {
                ConnectFailure::NotAllowed => "Unauthorized ADB connection.".into(),
                _ => error.into_message(),
            },
        }
    }
}

/// The host part of the address `normalize_connect_address` makes of
/// `host:port`, which is what the built-in engine connects to and lists.
fn connected_host(host: &str, port: u16) -> Option<String> {
    use atv_optimizer_core::commands::devices::{join_host_port, normalize_connect_address};
    let target = normalize_connect_address(&join_host_port(host, port)).ok()?;
    target.rsplit_once(':').map(|(host, _)| host.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn wireless_connect(
    app: tauri::AppHandle,
    state: State<'_, MobileState>,
    app_state: State<'_, AppState>,
    billing: State<'_, crate::billing_commands::BillingCore>,
    host: String,
    port: u16,
    request_id: u64,
    expected_hardware_id: Option<String>,
    recovery: Option<bool>,
) -> Result<WirelessConnectResult, String> {
    if is_loopback_host(&host) {
        let distribution = billing.distribution().to_companion_distribution();
        let form = tokio::task::spawn_blocking(move || app.adb().runtime_form_factor())
            .await
            .unwrap_or_default();
        let fire_os = parse_fire_os_evidence(&form.fire_os_evidence);
        if let SelfAdbVerdict::Refused {
            reason, guidance, ..
        } = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution,
            is_television: form.is_television,
            fire_os,
            android_sdk: form.android_sdk,
            port,
        }) {
            return Ok(WirelessConnectResult {
                ok: false,
                message: format!("{reason} {guidance}"),
                identity_mismatch: None,
                approval: None,
                host: None,
            });
        }
    }
    state.wireless.begin_request(request_id)?;
    app_state.drop_all_remote_sessions().await;
    let result = state
        .wireless
        .connect_saved_with_origin(
            host.trim(),
            port,
            request_id,
            expected_hardware_id.as_deref(),
            if recovery == Some(true) {
                atv_optimizer_core::engine::telemetry_diag::AuthOrigin::Recovery
            } else if expected_hardware_id.is_some() {
                atv_optimizer_core::engine::telemetry_diag::AuthOrigin::SavedConnect
            } else {
                atv_optimizer_core::engine::telemetry_diag::AuthOrigin::Connect
            },
        )
        .await;
    Ok(match result {
        Ok(message) => WirelessConnectResult {
            ok: true,
            message,
            identity_mismatch: None,
            approval: None,
            host: connected_host(&host, port),
        },
        Err(error) => error.into(),
    })
}

#[tauri::command]
pub async fn wireless_disconnect(
    state: State<'_, MobileState>,
    app_state: State<'_, AppState>,
    request_id: u64,
) -> Result<ConnectResult, String> {
    state.wireless.begin_request(request_id)?;
    app_state.drop_all_remote_sessions().await;
    match state.wireless.disconnect(request_id).await {
        Ok(message) => Ok(ConnectResult { ok: true, message }),
        Err(message) => Ok(ConnectResult { ok: false, message }),
    }
}

#[tauri::command]
pub async fn wireless_cancel_connect(
    state: State<'_, MobileState>,
    request_id: u64,
    canceled_request_id: u64,
) -> Result<(), String> {
    state
        .wireless
        .cancel_connect(request_id, canceled_request_id)
        .await
}

/// `wireless_status` — cheap liveness probe the frontend polls to detect a
/// broken connection. Runs a fast `echo` over the cached connection; if it
/// fails the cached connection is cleared and `connected: false` is returned.
#[tauri::command]
pub async fn wireless_status(
    state: State<'_, MobileState>,
    app_state: State<'_, AppState>,
) -> Result<WirelessStatus, String> {
    let status = state.wireless.status().await;
    if !status.connected {
        app_state.drop_all_remote_sessions().await;
    }
    Ok(status)
}

/// Thin wrapper so the mobile command list stays unchanged; the body lives in
/// core so desktop rings the remote the same way.
#[tauri::command]
pub async fn find_remote(
    state: State<'_, AppState>,
    serial: String,
) -> Result<ConnectResult, String> {
    atv_optimizer_core::commands::input::find_remote(state, serial).await
}

#[tauri::command]
pub async fn remote_volume_keys(
    app: tauri::AppHandle,
    enabled: bool,
    owner: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || app.adb().remote_volume_keys(enabled, owner))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{build_tv_runtime_info, connected_host, ConnectFailure, WirelessConnectResult};
    use crate::play_billing::Distribution;
    use atv_optimizer_core::engine::detection::FireOsEvidence;
    use tauri_plugin_atv_adb::RuntimeFormFactor;

    #[test]
    fn a_quiet_refusal_and_an_unanswered_request_have_distinct_retry_policies() {
        for (failure, expected) in [
            (ConnectFailure::NotAllowed, Some("required")),
            (
                ConnectFailure::NotApproved("closed".into()),
                Some("requested"),
            ),
            (ConnectFailure::Failed("timeout".into()), None),
        ] {
            let result = WirelessConnectResult::from(failure);
            assert!(!result.ok);
            assert_eq!(result.approval, expected);
            assert_eq!(result.identity_mismatch, None);
        }
    }

    #[test]
    fn tv_runtime_info_allows_stock_android_tv_and_refuses_fire_os_loopback() {
        let shield = build_tv_runtime_info(
            &RuntimeFormFactor {
                is_television: true,
                has_leanback: true,
                fire_os_evidence: "not_fire_os".into(),
                android_sdk: Some(30),
            },
            Distribution::TvSideload,
        );
        assert!(shield.is_television);
        assert!(shield.has_leanback);
        assert_eq!(shield.distribution, "tv-sideload");
        assert!(shield.self_adb_supported);
        assert_eq!(shield.self_adb_host, "127.0.0.1");
        assert_eq!(shield.self_adb_default_port, 5555);

        let fire_tv = build_tv_runtime_info(
            &RuntimeFormFactor {
                is_television: true,
                has_leanback: true,
                fire_os_evidence: "fire_os".into(),
                android_sdk: Some(30),
            },
            Distribution::TvSideload,
        );
        assert!(fire_tv.is_television);
        assert_eq!(fire_tv.fire_os_evidence, FireOsEvidence::FireOs);
        assert!(!fire_tv.self_adb_supported);
        assert!(fire_tv.self_adb_note.contains("Fire OS"));

        let phone_play = build_tv_runtime_info(&RuntimeFormFactor::default(), Distribution::Play);
        assert!(!phone_play.is_television);
        assert_eq!(phone_play.distribution, "play");
    }

    #[test]
    fn the_connected_host_is_the_tidied_one() {
        assert_eq!(
            connected_host(" 192.168.1.8. ", 5555).as_deref(),
            Some("192.168.1.8")
        );
        assert_eq!(
            connected_host("192..168.1.8", 5555).as_deref(),
            Some("192.168.1.8")
        );
        assert_eq!(
            connected_host("192.168.1.8", 41541).as_deref(),
            Some("192.168.1.8")
        );
        assert_eq!(connected_host("not a host", 5555), None);
        assert_eq!(
            connected_host("fd00::1", 5555).as_deref(),
            Some("[fd00::1]")
        );
        assert_eq!(
            connected_host("fe80::1%17", 5555).as_deref(),
            Some("[fe80::1%17]")
        );
    }
}
