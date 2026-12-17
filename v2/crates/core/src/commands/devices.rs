//! Device-list and profile commands.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use serde::Serialize;
use tauri::State;

use crate::adb::{
    instance_serial, pair_output_guid, parse_device_list, parse_mdns_services, split_batch,
    AdbDriver, MdnsService, MDNS_SERVICE_CONNECT,
};
use crate::engine::cast_name::serial_lookup_target;
use crate::engine::telemetry_diag::{device_diag, lacks_details, Diag, DiagReason};
use crate::engine::{
    classify_support, detect_device_type, tv_evidence,
    types::{ConnectionType, Device, DeviceProperties, DeviceStatus},
    DeviceType, SupportInfo, TvEvidence,
};

use super::AppState;

/// `list_devices` — invoke `adb devices`, parse, look up properties for each
/// authorized device, classify type, return structured list.
#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> Result<Vec<Device>, String> {
    list_devices_impl(state.inner()).await
}

/// Reusable implementation — callable from inside other commands without
/// the `State<'_, T>` lifetime constraint getting in the way.
pub async fn list_devices_impl(state: &AppState) -> Result<Vec<Device>, String> {
    Ok(renumber(collapse_duplicate_transports(
        list_transports(state, None).await?.rows,
    )))
}

/// The direct-ADB transport's prefix for a socket that died mid-call
/// (`direct_adb::CONNECTION_LOST_PREFIX`). The mobile app turns it into its
/// lost-connection flow, so it is never folded into a device row.
const CONNECTION_LOST: &str = "Connection to the TV was lost";

/// Every adb transport as a row, plus the property reads that failed. A
/// failed read leaves its own row with no properties (unknown, never merged
/// with another) rather than failing the whole list.
struct Transports {
    rows: Vec<Device>,
    failures: Vec<(String, String)>,
}

/// One row per adb transport, before duplicates of one device are collapsed.
/// `named_only` limits the Cast name lookups for unauthorized TVs to that
/// serial; `None` looks up every one, as the device list does.
async fn list_transports(state: &AppState, named_only: Option<&str>) -> Result<Transports, String> {
    let adb = state.adb_snapshot().await;
    let raw = adb
        .raw(&["devices"])
        .await
        .map_err(|e| format!("adb devices: {e}"))?;
    let entries = parse_device_list(&raw.stdout);

    // Every serial first, so one that a failed read stops us reaching is
    // still scrubbed from what is reported about the failure.
    for e in &entries {
        state.telemetry.note_transport(&e.serial);
    }
    let current = current_unauthorized(&*adb).await;
    let cast_names = unqueried_names(state, &entries, current.as_ref(), named_only).await;
    let mut out: Vec<Device> = Vec::with_capacity(entries.len());
    let mut failures = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        let id = (idx + 1) as u32;
        // For non-authorized devices we can't query properties — we still
        // surface them, an unauthorized one named by the TV at that address
        // when it says, else by the serial.
        // Unauthorized and offline transports are states the device list
        // already shows; they aren't reported.
        if e.status != DeviceStatus::Device {
            let name = (e.status == DeviceStatus::Unauthorized)
                .then(|| serial_lookup_target(&e.serial))
                .flatten()
                .and_then(|ip| cast_names.get(&ip).cloned())
                .unwrap_or_else(|| e.serial.clone());
            out.push(Device {
                id,
                serial: e.serial.clone(),
                name,
                model: String::new(),
                device_type: DeviceType::Unknown,
                // Nothing was readable, so it told us nothing. The UI says
                // nothing about it in turn.
                tv_evidence: TvEvidence::Unknown,
                status: e.status,
                connection: e.connection,
                properties: None,
                support: SupportInfo::default(),
            });
            continue;
        }

        let props = match harvest_properties(&*adb, &e.serial).await {
            Ok(props) => props,
            Err(error) => {
                report_no_details(
                    state,
                    &e.serial,
                    Some(e.status),
                    e.connection,
                    None,
                    Some(&error),
                );
                if error.contains(CONNECTION_LOST) {
                    return Err(error);
                }
                tracing::warn!(serial = %e.serial, error = %error, "device list: no properties");
                out.push(Device {
                    id,
                    serial: e.serial.clone(),
                    name: e.serial.clone(),
                    model: String::new(),
                    device_type: DeviceType::Unknown,
                    tv_evidence: TvEvidence::Unknown,
                    status: e.status,
                    connection: e.connection,
                    properties: None,
                    support: SupportInfo::default(),
                });
                failures.push((e.serial.clone(), error));
                continue;
            }
        };
        if lacks_details(&props) {
            report_no_details(
                state,
                &e.serial,
                Some(e.status),
                e.connection,
                Some(&props),
                None,
            );
        }
        let device_type = detect_device_type(&props);

        // Friendly name: custom device_name if set, else brand-based.
        let name = if !props
            .friendly_name
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            props.friendly_name.clone().unwrap_or_default()
        } else if !props.brand.is_empty() {
            format!("{} Device", props.brand)
        } else {
            "Android TV".to_string()
        };

        let model = friendly_model_for(device_type, &props);
        let support = classify_support(Some(&props), &state.support_rules());

        let device = Device {
            id,
            serial: e.serial.clone(),
            name,
            model,
            device_type,
            tv_evidence: tv_evidence(&props),
            status: e.status,
            connection: e.connection,
            properties: Some(props),
            support,
        };
        state.telemetry.device_profiled(&device);
        out.push(device);
    }

    Ok(Transports {
        rows: out,
        failures,
    })
}

/// Unauthorized endpoints the built-in engine has current evidence for: a
/// recent quiet refusal, or a request whose key reached the TV. `None` under
/// platform-tools, whose server holds a live connection to every one.
async fn current_unauthorized(adb: &dyn AdbDriver) -> Option<Vec<String>> {
    if adb.uses_host_server() {
        return None;
    }
    let progress = adb.scan_connection_progress().await;
    let mut current = progress.not_allowed;
    current.extend(progress.awaiting_authorization);
    Some(current)
}

/// Cast names for unauthorized network transports, when the app has lookups
/// enabled. Only unauthorized with current evidence: adb holds a live
/// connection to that address (platform-tools), or the built-in engine was
/// refused there recently (`current`), so the answer comes from the same TV.
/// An offline transport's address, or an old refusal's, may since belong to
/// another device. Display only: rows still match on hardware id.
async fn unqueried_names(
    state: &AppState,
    entries: &[crate::adb::parse::DeviceListEntry],
    current: Option<&Vec<String>>,
    named_only: Option<&str>,
) -> HashMap<Ipv4Addr, String> {
    let Some(cast_names) = state.cast_names() else {
        return HashMap::new();
    };
    let hosts: Vec<Ipv4Addr> = entries
        .iter()
        .filter(|e| {
            e.status == DeviceStatus::Unauthorized && e.connection == ConnectionType::Network
        })
        .filter(|e| current.map_or(true, |current| current.contains(&e.serial)))
        .filter(|e| named_only.map_or(true, |serial| serial == e.serial))
        .filter_map(|e| serial_lookup_target(&e.serial))
        .collect();
    if hosts.is_empty() {
        return HashMap::new();
    }
    cast_names.names(&hosts).await
}

/// Report a connected device that told us nothing usable: a `getprop` that
/// failed, or blank make and model. Unauthorized and offline transports are
/// expected states, not reported. Once per transport and state per session;
/// the serial only keys that in memory.
fn report_no_details(
    state: &AppState,
    serial: &str,
    status: Option<DeviceStatus>,
    connection: ConnectionType,
    props: Option<&DeviceProperties>,
    error: Option<&str>,
) {
    if status != Some(DeviceStatus::Device) || !state.telemetry.is_active() {
        return;
    }
    let device = device_diag(status, connection, props, error);
    let once_key = format!(
        "{serial}|{}|{}",
        device.state,
        device.error.as_deref().unwrap_or("blank")
    );
    state.telemetry.record_diagnostic(
        DiagReason::DeviceDetailsEmpty,
        None,
        Some(&once_key),
        Diag {
            device: Some(device),
            ..Default::default()
        },
    );
}

/// `ro.serialno`, or `None` when the device gave us nothing to identify it by.
///
/// Empty and the literal `"unknown"` are both "no evidence" — some builds
/// report the latter rather than leaving the prop unset, and treating it as an
/// identity would merge every such device into one row.
fn hardware_id(device: &Device) -> Option<&str> {
    verified_hardware_id(&device.properties.as_ref()?.serial_number)
}

/// Accepts only hardware identity evidence used by transport deduplication.
pub fn verified_hardware_id(raw: &str) -> Option<&str> {
    let id = raw.trim();
    if id.is_empty() || id.eq_ignore_ascii_case("unknown") {
        return None;
    }
    Some(id)
}

/// Collapse rows that are the same physical device reached two ways.
///
/// adb happily holds two transports for one device — it auto-connects a paired
/// mDNS device under its service name, and anything that also dials the same
/// device by `host:port` gets a second transport under a different key. Both
/// are real and both work; they are simply not two devices.
///
/// Identity is the verified hardware id and nothing else. Two rows are never
/// merged because their addresses look related — that is the repo-wide rule
/// the mobile app states as "matched on verified hardware id and never on IP
/// address alone", and it is why an unauthorized device (which cannot be
/// queried, so has no id) always keeps its own row.
///
/// The surviving row keeps the `ip:port` serial when one of the pair has it:
/// it is readable, it is what a user would type into Connect IP, and `adb -s`
/// accepts it just as well as the service name.
fn collapse_duplicate_transports(devices: Vec<Device>) -> Vec<Device> {
    let mut out: Vec<Device> = Vec::with_capacity(devices.len());

    for device in devices {
        let Some(id) = hardware_id(&device) else {
            // No evidence of identity: it stands alone.
            out.push(device);
            continue;
        };
        let existing = out
            .iter_mut()
            .find(|kept| hardware_id(kept) == Some(id) && kept.status == device.status);
        match existing {
            Some(kept) => {
                // Prefer the address a person can act on. `is_ip_port` rather
                // than "not ._tcp" so a USB serial never displaces one.
                if !is_ip_port(&kept.serial) && is_ip_port(&device.serial) {
                    kept.serial = device.serial;
                    kept.connection = device.connection;
                }
            }
            None => out.push(device),
        }
    }

    out
}

fn is_ip_port(serial: &str) -> bool {
    crate::adb::is_network_endpoint(serial)
}

/// `id` is a 1-based menu index, so it has to stay contiguous after a merge.
fn renumber(mut devices: Vec<Device>) -> Vec<Device> {
    for (idx, device) in devices.iter_mut().enumerate() {
        device.id = (idx + 1) as u32;
    }
    devices
}

/// `device_profile` — return the same payload `list_devices` would for a single
/// device, freshly refetched. Used by the Profile view to force a refresh.
#[tauri::command]
pub async fn device_profile(state: State<'_, AppState>, serial: String) -> Result<Device, String> {
    device_profile_impl(state.inner(), &serial).await
}

pub async fn device_profile_impl(state: &AppState, serial: &str) -> Result<Device, String> {
    // Names are display only, and another TV that doesn't answer its Cast
    // port would hold up every profile refresh, snapshot preview and apply.
    let Transports { rows, failures } = list_transports(state, Some(serial)).await?;
    // Another TV's failed read leaves this one's profile intact; this one's
    // own failure is still an error, not an empty profile.
    if let Some((_, error)) = failures.into_iter().find(|(s, _)| s == serial) {
        return Err(error);
    }
    let devices = renumber(collapse_duplicate_transports(rows.clone()));
    resolve_profile(&rows, devices, serial).ok_or_else(|| format!("device {serial} not found"))
}

/// The collapsed row for `serial`, which may be a transport alias the list
/// folded into another row. An alias resolves only through the verified
/// hardware id its own transport reported, never through its address, so a
/// key with no id (unauthorized, offline, or a placeholder serial) resolves to
/// nothing but its own row.
fn resolve_profile(transports: &[Device], devices: Vec<Device>, serial: &str) -> Option<Device> {
    if let Some(found) = devices.iter().position(|d| d.serial == serial) {
        return devices.into_iter().nth(found);
    }
    let alias = transports.iter().find(|t| t.serial == serial)?;
    let id = hardware_id(alias)?;
    devices
        .into_iter()
        .find(|d| hardware_id(d) == Some(id) && d.status == alias.status)
}

/// `connect_device` — `adb connect <ip>:<port>`. Returns ADB's stdout/stderr
/// so the UI can surface the actual response.
#[tauri::command]
pub async fn connect_device(
    state: State<'_, AppState>,
    address: String,
) -> Result<AddressConnectResult, String> {
    let result = connect_device_impl(state.inner(), &address).await;
    match &result {
        Ok(r) => tracing::info!(%address, ok = r.ok, "connect finished"),
        Err(e) => tracing::info!(%address, ok = false, error = %e, "connect finished"),
    }
    result.map(|result| AddressConnectResult {
        result,
        target: normalize_connect_address(&address).ok(),
    })
}

/// `connect_device`'s answer plus the address it dialled, after harmless
/// typos were tidied (`192.168.1.8.` is `192.168.1.8:5555`): the TV's row is
/// listed under that, not under what was typed.
#[derive(Serialize)]
pub struct AddressConnectResult {
    #[serde(flatten)]
    pub result: ConnectResult,
    pub target: Option<String>,
}

/// What Add by IP says when the built-in engine reached a TV that has not
/// allowed this computer. It connected without offering a key, so nothing is
/// on the TV's screen; the row's own button asks.
pub fn native_not_allowed_message(target: &str) -> String {
    format!("{target} hasn't allowed this computer yet. Use Request approval on its row.")
}

pub async fn connect_device_impl(state: &AppState, address: &str) -> Result<ConnectResult, String> {
    let target = normalize_connect_address(address)?;
    let adb = state.adb_snapshot().await;
    let out = match adb.raw(&["connect", &target]).await {
        Ok(out) => out,
        Err(error) => {
            let message = error.to_string();
            if classify_connect_output(&message) == ConnectOutcome::Unauthorized {
                return Ok(ConnectResult {
                    ok: true,
                    message: if adb.uses_host_server() {
                        format!("{message} — approve this computer on the TV, then refresh.")
                    } else {
                        native_not_allowed_message(&target)
                    },
                });
            }
            return Err(format!("adb connect: {message}"));
        }
    };
    let mut result = connect_result_from(&out);
    if !adb.uses_host_server()
        && classify_connect_output(&result.message) == ConnectOutcome::Unauthorized
    {
        result.message = native_not_allowed_message(&target);
        return Ok(result);
    }
    if classify_connect_output(&result.message) == ConnectOutcome::Connected {
        match verify_connected_transport(&*adb, &target).await {
            Ok(TransportReadiness::Ready) => {}
            Ok(TransportReadiness::Unauthorized) => {
                result.message = format!(
                    "{target} is awaiting authorization — approve this computer on the TV, then refresh."
                );
            }
            Err(reason) => {
                result.ok = false;
                result.message = format!("{} — {reason}", result.message);
            }
        }
    }
    Ok(result)
}

#[derive(Debug, PartialEq, Eq)]
pub enum TransportReadiness {
    Ready,
    Unauthorized,
}

pub async fn verify_connected_transport(
    adb: &dyn AdbDriver,
    target: &str,
) -> Result<TransportReadiness, String> {
    let (ready, detail) = match adb.raw(&["-s", target, "get-state"]).await {
        Ok(out) => (
            out.success() && out.stdout.trim() == "device",
            out.combined(),
        ),
        Err(error) => (false, error.to_string()),
    };
    if ready {
        return Ok(TransportReadiness::Ready);
    }
    let detail = detail.trim();
    let lower = detail.to_lowercase();
    if lower == "unauthorized"
        || lower.contains("device unauthorized")
        || lower.contains("device is unauthorized")
        || lower.contains("failed to authenticate")
    {
        return Ok(TransportReadiness::Unauthorized);
    }
    Err(format!(
        "ADB did not confirm {target} in device state: {}",
        if detail.is_empty() {
            "empty response"
        } else {
            detail
        }
    ))
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum ConnectOutcome {
    Connected,
    Unauthorized,
    Failed,
}

fn classify_connect_output(combined: &str) -> ConnectOutcome {
    let s = combined.to_lowercase();
    if s.contains("failed to authenticate") {
        ConnectOutcome::Unauthorized
    } else if s.contains("connected to") && !s.contains("failed") && !s.contains("cannot") {
        ConnectOutcome::Connected
    } else {
        ConnectOutcome::Failed
    }
}

/// `adb connect` exits 0 even on "failed to connect", so classify by output
/// text (same rule as scan_network). Unauthorized counts as ok — the device
/// is connected and waiting for the user to approve this computer on the TV.
fn connect_result_from(out: &crate::adb::AdbOutput) -> ConnectResult {
    let combined = format!("{}\n{}", out.stdout, out.stderr).trim().to_string();
    let outcome = classify_connect_output(&combined);
    ConnectResult {
        ok: outcome != ConnectOutcome::Failed,
        message: if outcome == ConnectOutcome::Unauthorized {
            format!("{combined} — approve this computer on the TV, then refresh.")
        } else {
            combined
        },
    }
}

/// `disconnect_device` — `adb disconnect <serial>`.
#[tauri::command]
pub async fn disconnect_device(
    state: State<'_, AppState>,
    serial: String,
) -> Result<ConnectResult, String> {
    disconnect_device_impl(state.inner(), &serial).await
}

pub async fn disconnect_device_impl(
    state: &AppState,
    serial: &str,
) -> Result<ConnectResult, String> {
    // A live remote-input session holds an open socket + forward to this
    // device — tear it down before dropping the connection.
    state.drop_remote_session(serial).await;
    let adb = state.adb_snapshot().await;
    // adb's answer when the TV already went away: what was asked for is true.
    let already_gone = ConnectResult {
        ok: true,
        message: "Already disconnected.".to_string(),
    };
    let out = match adb.raw(&["disconnect", serial]).await {
        Ok(out) => out,
        Err(e) if no_such_device(&e.to_string(), serial) => {
            tracing::info!(%serial, ok = true, "disconnect finished: already gone");
            return Ok(already_gone);
        }
        Err(e) => {
            tracing::info!(%serial, ok = false, error = %e, "disconnect finished");
            return Err(format!("adb disconnect: {e}"));
        }
    };
    if no_such_device(&out.combined(), serial) {
        tracing::info!(%serial, ok = true, "disconnect finished: already gone");
        return Ok(already_gone);
    }
    tracing::info!(%serial, ok = out.success(), "disconnect finished");
    Ok(ConnectResult {
        ok: out.success(),
        message: if out.stdout.is_empty() {
            out.stderr
        } else {
            out.stdout
        },
    })
}

/// adb's "no such device '<serial>'" about exactly this serial. adb rewrites
/// a serial it doesn't read as an address (a USB `ABC123` becomes
/// `ABC123:5555`), so a quote naming anything else is a real failure.
fn no_such_device(text: &str, serial: &str) -> bool {
    text.lines().any(|line| {
        line.split_once("no such device '")
            .and_then(|(_, rest)| rest.rsplit_once('\''))
            .is_some_and(|(quoted, _)| quoted == serial)
    })
}

#[derive(Serialize, Debug)]
pub struct ForgetResult {
    pub ok: bool,
    /// Every transport key that was dropped, the requested one first.
    pub disconnected: Vec<String>,
    /// Is the device still advertising a Wireless debugging connect service?
    /// adb re-attaches a paired device by itself while it does, so the row is
    /// expected to come back within seconds.
    pub still_advertised: bool,
    pub message: String,
}

/// `forget_device` — drop every transport adb holds for this device.
///
/// adb keeps one transport per key, and a Wireless debugging device is often
/// held under two: the mDNS service name adb auto-connected, and an `ip:port`
/// someone dialled. The device list shows one row for both, so disconnecting
/// only the key that row displays would leave the other behind and the row
/// would stay.
/// Aliases are matched on verified `ro.serialno` only; a transport whose id
/// cannot be read is never assumed to be the same device.
#[tauri::command]
pub async fn forget_device(
    state: State<'_, AppState>,
    serial: String,
) -> Result<ForgetResult, String> {
    let result = forget_device_impl(state.inner(), &serial).await;
    match &result {
        Ok(r) => tracing::info!(
            %serial,
            ok = r.ok,
            disconnected = r.disconnected.len(),
            still_advertised = r.still_advertised,
            "forget finished"
        ),
        Err(e) => tracing::info!(%serial, ok = false, error = %e, "forget finished"),
    }
    result
}

pub async fn forget_device_impl(state: &AppState, serial: &str) -> Result<ForgetResult, String> {
    let adb = state.adb_snapshot().await;
    if native_scan_has_endpoint(&*adb, serial).await {
        adb.raw(&["disconnect", serial])
            .await
            .map_err(|e| format!("disconnect: {e}"))?;
        return Ok(ForgetResult {
            ok: true,
            disconnected: vec![serial.to_string()],
            still_advertised: false,
            message: format!("Disconnected {serial}."),
        });
    }
    let raw = adb
        .raw(&["devices"])
        .await
        .map_err(|e| format!("adb devices: {e}"))?;
    let entries = parse_device_list(&raw.stdout);

    let mut targets = vec![serial.to_string()];
    let target_ready = entries
        .iter()
        .any(|e| e.serial == serial && e.status == DeviceStatus::Device);
    if target_ready {
        if let Some(id) = read_hardware_id(&*adb, serial).await {
            for entry in &entries {
                if entry.serial == serial
                    || entry.status != DeviceStatus::Device
                    || entry.connection != ConnectionType::Network
                {
                    continue;
                }
                if read_hardware_id(&*adb, &entry.serial).await.as_deref() == Some(id.as_str()) {
                    targets.push(entry.serial.clone());
                }
            }
        }
    }

    let mut disconnected = Vec::new();
    let mut failures = Vec::new();
    for target in &targets {
        state.drop_remote_session(target).await;
        match adb.raw(&["disconnect", target]).await {
            Ok(out) if out.success() && !out.combined().to_lowercase().contains("error") => {
                disconnected.push(target.clone())
            }
            Ok(out) => failures.push(format!("{target}: {}", out.combined().trim())),
            Err(e) => failures.push(format!("{target}: {e}")),
        }
    }

    // Only a host server re-attaches advertised devices by itself. The
    // built-in engine never dials on its own, and its mDNS read is a
    // multi-second browse.
    let services = if adb.uses_host_server() {
        read_mdns_services(&*adb).await
    } else {
        Vec::new()
    };
    let still_advertised = still_advertised(&services, &disconnected);

    let ok = failures.is_empty();
    let message = if !ok {
        format!("Could not disconnect {}", failures.join("; "))
    } else if still_advertised {
        READVERTISE_MESSAGE.to_string()
    } else if disconnected.len() > 1 {
        format!(
            "Disconnected {} connections to the same device.",
            disconnected.len()
        )
    } else {
        format!("Disconnected {serial}.")
    };

    Ok(ForgetResult {
        ok,
        disconnected,
        still_advertised,
        message,
    })
}

pub const READVERTISE_MESSAGE: &str = "Disconnected, but the device is still advertising \
    Wireless debugging, so ADB will reconnect it by itself within a few seconds. To keep it off \
    this list, turn off Wireless debugging on the device, or remove this computer under Wireless \
    debugging \u{2192} Paired devices there.";

#[derive(Serialize, Debug)]
pub struct RepromptResult {
    pub ok: bool,
    /// What adb holds afterwards: `unauthorized` (approval still needed),
    /// `device` (approved), or `none`.
    pub status: String,
    pub message: String,
}

/// `reprompt_device` — reconnect one endpoint to retry authorization.
///
/// Redialling an existing unauthorized transport can be a no-op ("already
/// connected"). Drop only this transport to send a fresh request; the device
/// controls whether it displays a dialog.
#[tauri::command]
pub async fn reprompt_device(
    state: State<'_, AppState>,
    serial: String,
) -> Result<RepromptResult, String> {
    let result = reprompt_device_impl(state.inner(), &serial).await;
    match &result {
        Ok(r) => tracing::info!(%serial, ok = r.ok, status = %r.status, "reprompt finished"),
        Err(e) => tracing::info!(%serial, ok = false, error = %e, "reprompt finished"),
    }
    result
}

pub async fn reprompt_device_impl(
    state: &AppState,
    serial: &str,
) -> Result<RepromptResult, String> {
    let adb = state.adb_snapshot().await;
    let native_attempt = native_scan_has_endpoint(&*adb, serial).await;
    let entry = if native_attempt {
        None
    } else {
        transport_entry(&*adb, serial).await?
    };
    let native_offline = !adb.uses_host_server()
        && crate::adb::is_network_endpoint(serial)
        && entry.as_ref().is_some_and(|entry| {
            entry.status == DeviceStatus::Offline && entry.connection == ConnectionType::Network
        });
    if native_attempt || native_offline {
        adb.raw(&["disconnect", serial])
            .await
            .map_err(|e| format!("disconnect: {e}"))?;
        // The built-in engine retries quietly; only Request approval asks the TV.
        let outcome = adb
            .scan_connect(serial, std::time::Duration::from_secs(45))
            .await
            .map_err(|e| format!("connect: {e}"))?;
        return Ok(match outcome {
            crate::adb::ScanConnectOutcome::Ready => RepromptResult {
                ok: true,
                status: "device".into(),
                message: "Connected and authorized.".into(),
            },
            crate::adb::ScanConnectOutcome::NotAllowed => RepromptResult {
                ok: true,
                status: "unauthorized".into(),
                message: native_not_allowed_message(serial),
            },
            crate::adb::ScanConnectOutcome::Pending => RepromptResult {
                ok: true,
                status: "none".into(),
                message: "Reconnecting to this address; this row updates automatically.".into(),
            },
        });
    }
    let Some(entry) = entry else {
        return Ok(RepromptResult {
            ok: false,
            status: "none".into(),
            message: format!("{serial} is no longer connected. Add it again to get the prompt."),
        });
    };
    if entry.status != DeviceStatus::Unauthorized {
        return Ok(RepromptResult {
            ok: true,
            status: status_name(Some(entry.status)).into(),
            message: "This device is already authorized.".into(),
        });
    }
    if entry.connection != ConnectionType::Network {
        return Ok(RepromptResult {
            ok: false,
            status: "unauthorized".into(),
            message: "Unplug the USB cable and plug it back in; the prompt reappears.".into(),
        });
    }

    adb.raw(&["disconnect", serial])
        .await
        .map_err(|e| format!("adb disconnect: {e}"))?;

    // A Wireless debugging transport is keyed by its mDNS name, which cannot
    // be dialled; adb re-attaches it by itself, and that new connection is
    // what prompts.
    if !crate::adb::is_network_endpoint(serial) {
        return Ok(RepromptResult {
            ok: true,
            status: "none".into(),
            message: "Reconnecting. ADB reconnects it within a few seconds and the device asks \
                      again then."
                .into(),
        });
    }

    let out = adb
        .raw(&["connect", serial])
        .await
        .map_err(|e| format!("adb connect: {e}"))?;
    // `adb connect` wording varies by version; what adb now holds is the answer.
    let after = transport_entry(&*adb, serial).await?.map(|e| e.status);
    let status = status_name(after);
    let (ok, message) = match after {
        Some(DeviceStatus::Unauthorized) => (
            true,
            "Approval requested again. Check the device for the debugging prompt, select \
             \"Always allow from this computer\" if offered, and choose Allow."
                .to_string(),
        ),
        Some(DeviceStatus::Device) => (true, "Connected and authorized.".to_string()),
        _ => (
            false,
            format!(
                "Could not reconnect: {}",
                format!("{}\n{}", out.stdout, out.stderr).trim()
            ),
        ),
    };
    Ok(RepromptResult {
        ok,
        status: status.into(),
        message,
    })
}

async fn transport_entry(
    adb: &dyn AdbDriver,
    serial: &str,
) -> Result<Option<crate::adb::parse::DeviceListEntry>, String> {
    let raw = adb
        .raw(&["devices"])
        .await
        .map_err(|e| format!("adb devices: {e}"))?;
    Ok(parse_device_list(&raw.stdout)
        .into_iter()
        .find(|e| e.serial == serial))
}

async fn native_scan_has_endpoint(adb: &dyn AdbDriver, serial: &str) -> bool {
    if adb.uses_host_server() {
        return false;
    }
    let progress = adb.scan_connection_progress().await;
    progress
        .pending
        .iter()
        .chain(&progress.not_allowed)
        .chain(&progress.awaiting_authorization)
        .any(|address| address == serial)
        || progress
            .failed
            .iter()
            .any(|failure| failure.address == serial)
}

#[derive(Serialize, Debug)]
pub struct ApprovalResult {
    pub ok: bool,
    /// `waiting` (the TV may be showing its prompt), `device` (it already
    /// allowed this computer), `not_allowed` (the TV ended it) or `canceled`
    /// (stopped here before the TV was asked).
    pub status: String,
    pub message: String,
}

/// `request_device_approval` — built-in engine: ask one TV to allow this
/// computer. This is the only action that shows the TV's prompt; scans,
/// Add by IP and refreshes connect without offering a key.
#[tauri::command]
pub async fn request_device_approval(
    state: State<'_, AppState>,
    serial: String,
) -> Result<ApprovalResult, String> {
    let result = request_device_approval_impl(state.inner(), &serial).await;
    match &result {
        Ok(r) => tracing::info!(%serial, status = %r.status, "approval request started"),
        Err(e) => tracing::info!(%serial, error = %e, "approval request failed"),
    }
    result
}

pub async fn request_device_approval_impl(
    state: &AppState,
    serial: &str,
) -> Result<ApprovalResult, String> {
    let adb = state.adb_snapshot().await;
    let outcome = adb
        .request_approval(serial)
        .await
        .map_err(|error| error.to_string())?;
    Ok(match outcome {
        crate::adb::ApprovalRequestOutcome::Waiting => ApprovalResult {
            ok: true,
            status: "waiting".into(),
            message: "Choose Allow on the TV.".into(),
        },
        crate::adb::ApprovalRequestOutcome::Ready => ApprovalResult {
            ok: true,
            status: "device".into(),
            message: "Connected. This TV already allows this computer.".into(),
        },
        crate::adb::ApprovalRequestOutcome::NotApproved => ApprovalResult {
            ok: false,
            status: "not_allowed".into(),
            message: "The TV ended the request without allowing this computer. Try again.".into(),
        },
        crate::adb::ApprovalRequestOutcome::Canceled => ApprovalResult {
            ok: true,
            status: "canceled".into(),
            message: String::new(),
        },
    })
}

/// `transport_state` — one transport's state from `adb devices` alone, with
/// no property reads or name lookups, so it is cheap enough to poll while a
/// TV decides. `None` when adb doesn't list that key.
#[tauri::command]
pub async fn transport_state(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Option<DeviceStatus>, String> {
    transport_state_impl(state.inner(), &serial).await
}

pub async fn transport_state_impl(
    state: &AppState,
    serial: &str,
) -> Result<Option<DeviceStatus>, String> {
    let adb = state.adb_snapshot().await;
    let raw = adb
        .raw(&["devices"])
        .await
        .map_err(|e| format!("adb devices: {e}"))?;
    Ok(parse_device_list(&raw.stdout)
        .into_iter()
        .find(|entry| entry.serial == serial)
        .map(|entry| entry.status))
}

/// `cancel_device_approval` — stop waiting for one TV's answer.
#[tauri::command]
pub async fn cancel_device_approval(
    state: State<'_, AppState>,
    serial: String,
) -> Result<(), String> {
    let adb = state.adb_snapshot().await;
    let result = adb
        .cancel_approval(&serial)
        .await
        .map_err(|error| error.to_string());
    tracing::info!(%serial, ok = result.is_ok(), "approval request canceled");
    result
}

fn status_name(status: Option<DeviceStatus>) -> &'static str {
    match status {
        Some(DeviceStatus::Device) => "device",
        Some(DeviceStatus::Unauthorized) => "unauthorized",
        Some(DeviceStatus::Offline) => "offline",
        None => "none",
    }
}

async fn read_hardware_id(adb: &dyn AdbDriver, serial: &str) -> Option<String> {
    let out = adb.shell(serial, "getprop ro.serialno").await.ok()?;
    verified_hardware_id(&out.stdout).map(str::to_string)
}

/// Would adb re-attach one of these transports by itself? It auto-connects
/// `_adb-tls-connect._tcp` services it holds a pairing for, keyed by
/// `<instance>._adb-tls-connect._tcp`. This compares adb's own transport keys,
/// not device identity.
fn still_advertised(services: &[MdnsService], disconnected: &[String]) -> bool {
    services
        .iter()
        .filter(|s| s.service == MDNS_SERVICE_CONNECT)
        .any(|s| {
            let prefix = format!("{}.", s.instance);
            let endpoint = s.endpoint();
            disconnected
                .iter()
                .any(|t| t.starts_with(&prefix) || *t == endpoint)
        })
}

/// What one look for a just-paired device's connect endpoint found.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairedConnectProbe {
    /// Nothing advertised for that device yet; keep waiting.
    Waiting,
    /// We never learned which mDNS service the paired device is, so nothing
    /// advertised can be tied to it. The UI falls back to a typed address.
    Unidentified,
    /// adb already attached it under this key, so there is nothing to dial.
    Attached { serial: String },
    /// The single connect endpoint the paired device advertises.
    Endpoint { address: String },
    /// That device advertises more than one connect endpoint. Not guessing.
    Ambiguous { addresses: Vec<String> },
    /// The matching transport answered with a different `ro.serialno`, or
    /// none. Not accepted; the UI falls back to a typed address.
    NotThePairedDevice { message: String },
}

/// `probe_paired_connect` — one read of `adb mdns services` for the connect
/// endpoint a just-paired device advertises. The UI polls it: Android often
/// does not advertise, or accept, the connect service while its pairing dialog
/// is still open.
///
/// The device is identified by `instance`, the mDNS service instance its
/// pairing service carried when it was paired (see `pair_device`). The
/// pairing and connect instances differ in their random suffix but embed the
/// same `ro.serialno` (`adb-<serial>-<suffix>`), so connect services are
/// matched on that serial. An address is never enough: a different device
/// that held the same DHCP address earlier can still be in adb's mDNS view.
/// Without a parseable serial the answer is `Unidentified`, and
/// `connect_paired` re-checks `ro.serialno` on whatever it dials.
///
/// `pair_address` is what the user paired against. Its port is the pairing
/// port and is never reused; only an advertised `_adb-tls-connect._tcp` port is
/// ever returned.
#[tauri::command]
pub async fn probe_paired_connect(
    state: State<'_, AppState>,
    pair_address: String,
    instance: Option<String>,
) -> Result<PairedConnectProbe, String> {
    probe_paired_connect_impl(state.inner(), &pair_address, instance.as_deref()).await
}

pub async fn probe_paired_connect_impl(
    state: &AppState,
    pair_address: &str,
    instance: Option<&str>,
) -> Result<PairedConnectProbe, String> {
    let target = normalize_pairing_address(pair_address)?;
    let Some(instance) = instance.filter(|i| !i.trim().is_empty()) else {
        return Ok(PairedConnectProbe::Unidentified);
    };
    let adb = state.adb_snapshot().await;
    let services = read_mdns_services(&*adb).await;
    let attached: Vec<String> = match adb.raw(&["devices"]).await {
        Ok(out) => parse_device_list(&out.stdout)
            .into_iter()
            .filter(|e| e.status == DeviceStatus::Device)
            .map(|e| e.serial)
            .collect(),
        Err(_) => Vec::new(),
    };
    let probe = paired_connect_probe(&target, instance, &services, &attached);
    // A transport key is only a name. Before calling it the paired device,
    // ask it: a stale advertisement can point at an attached transport that
    // belongs to someone else.
    if let PairedConnectProbe::Attached { serial } = &probe {
        let expected = instance_serial(instance);
        let actual = read_hardware_id(&*adb, serial).await;
        if expected.is_none() || actual.as_deref() != expected {
            return Ok(PairedConnectProbe::NotThePairedDevice {
                message: format!(
                    "{serial} is attached, but it isn't the device that was just paired, so it \
                     wasn't picked."
                ),
            });
        }
    }
    Ok(probe)
}

async fn read_mdns_services(adb: &dyn AdbDriver) -> Vec<MdnsService> {
    match adb.raw(&["mdns", "services"]).await {
        Ok(out) => parse_mdns_services(&out.stdout),
        Err(_) => Vec::new(),
    }
}

fn same_host(advertised: &str, paired: &str) -> bool {
    let bare = |h: &str| {
        h.trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase()
    };
    bare(advertised) == bare(paired)
}

fn split_target(target: &str) -> Option<(&str, u16)> {
    let (host, port) = target.rsplit_once(':')?;
    Some((host, port.parse().ok()?))
}

/// The mDNS instance of the device being paired at `pair_target`: the one
/// `_adb-tls-pairing._tcp` service advertised on exactly that host *and*
/// pairing port. The pairing port is random per dialog, so this is the device
/// whose dialog the user is reading, not whoever else used the address. More
/// than one candidate, or none, is `None`.
fn pairing_instance(pair_target: &str, services: &[MdnsService]) -> Option<String> {
    let (host, port) = split_target(pair_target)?;
    if let Some((instance, _)) = host.split_once("._") {
        return Some(instance.to_string());
    }
    let mut found: Vec<&str> = services
        .iter()
        .filter(|s| s.is_pairing() && s.port == port && same_host(&s.host, host))
        .map(|s| s.instance.as_str())
        .collect();
    found.dedup();
    match found.as_slice() {
        [one] => Some((*one).to_string()),
        _ => None,
    }
}

fn paired_connect_probe(
    pair_target: &str,
    instance: &str,
    services: &[MdnsService],
    attached: &[String],
) -> PairedConnectProbe {
    let Some((_, pair_port)) = split_target(pair_target) else {
        return PairedConnectProbe::Waiting;
    };
    // Pairing and connect services carry different random suffixes; the
    // hardware serial between them is what they share.
    let Some(serial) = instance_serial(instance) else {
        return PairedConnectProbe::Unidentified;
    };

    let mut matches: Vec<&MdnsService> = Vec::new();
    for s in services
        .iter()
        .filter(|s| s.service == MDNS_SERVICE_CONNECT && s.instance_serial() == Some(serial))
        .filter(|s| s.port != pair_port)
    {
        if !matches.iter().any(|m| m.endpoint() == s.endpoint()) {
            matches.push(s);
        }
    }

    match matches.as_slice() {
        [] => PairedConnectProbe::Waiting,
        [service] => {
            let prefix = format!("{}.", service.instance);
            let endpoint = service.endpoint();
            match attached
                .iter()
                .find(|serial| serial.starts_with(&prefix) || **serial == endpoint)
            {
                Some(serial) => PairedConnectProbe::Attached {
                    serial: serial.clone(),
                },
                None => PairedConnectProbe::Endpoint { address: endpoint },
            }
        }
        many => PairedConnectProbe::Ambiguous {
            addresses: many.iter().map(|s| s.endpoint()).collect(),
        },
    }
}

#[derive(Serialize, Debug)]
pub struct PairedConnectResult {
    pub ok: bool,
    /// The endpoint answered but is not the device that was paired (or could
    /// not be confirmed as it). It has been disconnected; retrying the same
    /// advertisement will not help, so the UI stops and asks.
    pub not_the_paired_device: bool,
    pub message: String,
}

/// `connect_paired` — `adb connect` to the endpoint `probe_paired_connect`
/// found, then confirm it is the device that was paired: its `ro.serialno`
/// must equal the serial in the pairing `instance`. Anything else is
/// disconnected again and reported, so the UI falls back to the typed address
/// instead of showing a different device as the new one.
#[tauri::command]
pub async fn connect_paired(
    state: State<'_, AppState>,
    address: String,
    instance: String,
) -> Result<PairedConnectResult, String> {
    let result = connect_paired_impl(state.inner(), &address, &instance).await;
    match &result {
        Ok(r) => tracing::info!(
            %address,
            ok = r.ok,
            not_the_paired_device = r.not_the_paired_device,
            "paired connect finished"
        ),
        Err(e) => tracing::info!(%address, ok = false, error = %e, "paired connect finished"),
    }
    result
}

pub async fn connect_paired_impl(
    state: &AppState,
    address: &str,
    instance: &str,
) -> Result<PairedConnectResult, String> {
    let Some(expected) = instance_serial(instance) else {
        return Ok(PairedConnectResult {
            ok: false,
            not_the_paired_device: true,
            message: "The paired device's identity is unknown, so it wasn't connected \
                      automatically."
                .to_string(),
        });
    };
    let connected = connect_device_impl(state, address).await?;
    if !connected.ok {
        return Ok(PairedConnectResult {
            ok: false,
            not_the_paired_device: false,
            message: connected.message,
        });
    }
    let target = normalize_connect_address(address)?;
    let adb = state.adb_snapshot().await;
    let actual = read_hardware_id(&*adb, &target).await;
    if actual.as_deref() == Some(expected) {
        return Ok(PairedConnectResult {
            ok: true,
            not_the_paired_device: false,
            message: connected.message,
        });
    }
    let _ = adb.raw(&["disconnect", &target]).await;
    Ok(PairedConnectResult {
        ok: false,
        not_the_paired_device: true,
        message: match actual {
            Some(other) => format!(
                "{target} is a different device (serial {other}, expected {expected}), so it \
                 was disconnected."
            ),
            None => format!(
                "Couldn't confirm {target} is the device that was just paired, so it was \
                 disconnected."
            ),
        },
    })
}

#[derive(Serialize)]
pub struct ConnectResult {
    pub ok: bool,
    pub message: String,
}

/// `pair_device` — Android 11+ pairing flow. Establishes trust over the
/// one-shot pairing port the TV displays alongside a 6-digit PIN. Connecting
/// is a separate step using the IP and port on the main Wireless debugging
/// screen; modern Android devices do not necessarily listen on port 5555.
///
/// `pair_address` is the IP:port shown on the TV's pairing screen.
/// `pin` is the 6-digit code, validated as digits only.
#[tauri::command]
pub async fn pair_device(
    state: State<'_, AppState>,
    pair_address: String,
    pin: String,
) -> Result<PairResult, String> {
    let result = pair_device_impl(state.inner(), &pair_address, &pin).await;
    // Never the PIN: this line reaches the log file and the session recording.
    match &result {
        Ok(r) => tracing::info!(
            %pair_address,
            ok = r.ok,
            instance_found = r.instance.is_some(),
            "pair finished"
        ),
        Err(e) => tracing::info!(%pair_address, ok = false, error = %e, "pair finished"),
    }
    result
}

#[derive(Serialize, Debug)]
pub struct PairResult {
    pub ok: bool,
    pub message: String,
    /// The mDNS instance of the device that was paired: the name it reported
    /// while pairing (`[guid=...]`), or else the pairing service a host
    /// server saw on that port. `probe_paired_connect` finds the connect
    /// service by it. `None` when neither named it, or they named devices
    /// with different serials.
    pub instance: Option<String>,
}

pub async fn pair_device_impl(
    state: &AppState,
    pair_address: &str,
    pin: &str,
) -> Result<PairResult, String> {
    if let Err(message) = validate_pairing_pin(pin) {
        return Ok(PairResult {
            ok: false,
            message,
            instance: None,
        });
    }
    let target = normalize_pairing_address(pair_address)?;
    let adb = state.adb_snapshot().await;
    // A host server answers `mdns services` from its cache. The built-in
    // engine browses for seconds per read, and its pair output carries the
    // device's own name, so it skips these reads.
    let host_server = adb.uses_host_server();
    // Read before pairing: the device can stop advertising its pairing
    // service the moment pairing completes.
    let mut advertised = if host_server {
        pairing_instance(&target, &read_mdns_services(&*adb).await)
    } else {
        None
    };
    let pair_out = adb
        .raw(&["pair", &target, pin])
        .await
        .map_err(|e| format!("adb pair: {e}"))?;
    let combined = pair_out.combined().trim().to_string();
    if !combined.to_lowercase().contains("successfully paired") {
        return Ok(PairResult {
            ok: false,
            message: combined,
            instance: None,
        });
    }
    let reported = pair_output_guid(&combined)
        .filter(|guid| instance_serial(guid).is_some())
        .map(str::to_string);
    if reported.is_none() && advertised.is_none() && host_server {
        advertised = pairing_instance(&target, &read_mdns_services(&*adb).await);
    }

    Ok(PairResult {
        ok: true,
        message: "Paired.".to_string(),
        instance: paired_instance(reported, advertised),
    })
}

/// Which device was paired. The name the device reported in the
/// PIN-authenticated exchange wins over an advertisement, but if the two
/// carry different serials, neither is trusted.
fn paired_instance(reported: Option<String>, advertised: Option<String>) -> Option<String> {
    match (reported, advertised) {
        (Some(reported), Some(advertised)) => {
            match (instance_serial(&reported), instance_serial(&advertised)) {
                (Some(a), Some(b)) if a != b => None,
                _ => Some(reported),
            }
        }
        (reported, advertised) => reported.or(advertised),
    }
}

/// Validate a wireless-debugging pairing PIN. The message is surfaced verbatim
/// to the user, so keep it stable — shared by desktop `pair_device` and the
/// mobile `WirelessAdb::pair` path.
pub fn validate_pairing_pin(pin: &str) -> Result<(), String> {
    if pin.len() != 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN must be exactly 6 digits.".to_string());
    }
    Ok(())
}

fn normalize_pairing_address(address: &str) -> Result<String, String> {
    let address = address.trim();
    if is_mac_address(address) {
        return Err(MAC_ADDRESS_HINT.to_string());
    }
    let bracketed_port = address.ends_with(']') && !address.starts_with('[');
    // An IPv6 address carries colons without a port: only `]:port` has one.
    let has_port = if address.starts_with('[') || address.matches(':').count() > 1 {
        address.contains("]:")
    } else {
        address.contains(':')
    };
    if !has_port && !bracketed_port {
        return Err("pairing address must include the port shown on the TV".to_string());
    }
    normalize_connect_address(address)
}

const MAC_ADDRESS_HINT: &str =
    "That's the TV's MAC (hardware) address. Enter its IP address, shown in the TV's Network \
     settings.";

/// Validate and normalize an endpoint for `adb connect` / `adb pair`.
///
/// Accepts the three shapes a device can actually be reached at:
/// - `IPv4[:port]` — the common case; a bare IP defaults to 5555, which is
///   right for legacy network debugging and wrong for Android 11+. Discovery
///   supplies the real port, so this default is a last resort for hand-typed
///   input rather than something the app relies on.
/// - `[IPv6]:port` — bracketed, as adb and every URL parser expect. A bare
///   or bracketed IPv6 address without a port defaults to 5555 too. A zone
///   (`%17`) is accepted only on a link-local fe80:: address.
/// - `adb-XXXX-YYYY._adb-tls-connect._tcp[:port]` — an mDNS service name.
///   The daemon resolves these itself; rejecting them would stop a user
///   pasting what discovery has just shown them (GitHub #88).
///
/// Rejects empty input and any port that is not a positive 16-bit number.
pub fn normalize_connect_address(address: &str) -> Result<String, String> {
    let address = address.trim();
    if address.is_empty() {
        return Err("address is empty".to_string());
    }
    if is_mac_address(address) {
        return Err(MAC_ADDRESS_HINT.to_string());
    }
    // `192.168.1.8[5555]`: the port typed in brackets instead of after a colon.
    let bracket_port;
    let address = match address.strip_suffix(']').and_then(|a| a.rsplit_once('[')) {
        Some((host, port))
            if !host.is_empty()
                && !host.starts_with('[')
                && !port.is_empty()
                && port.chars().all(|c| c.is_ascii_digit()) =>
        {
            bracket_port = format!("{host}:{port}");
            bracket_port.as_str()
        }
        _ => address,
    };

    // A bracketed IPv6 literal carries colons of its own, so the port is what
    // follows the closing bracket, not the first colon.
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, "")) => (format!("[{inner}]"), "5555"),
            Some((inner, tail)) => match tail.strip_prefix(':') {
                Some(port) => (format!("[{inner}]"), port),
                None => return Err(format!("expected [IPv6]:port, got {address}")),
            },
            None => return Err(format!("unterminated IPv6 address: {address}")),
        }
    } else if is_bare_ipv6(address) {
        // A bare IPv6 literal: every colon is its own, so there is no port to
        // split off. A port needs brackets: `[fd00::1]:5555`.
        (format!("[{address}]"), "5555")
    } else {
        match address.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p),
            None => (address.to_string(), "5555"),
        }
    };
    let host = drop_needless_ipv6_zone(host);

    // The phone sends `host:port`, so a MAC typed as the host arrives here.
    if is_mac_address(&host) {
        return Err(MAC_ADDRESS_HINT.to_string());
    }
    let host = tidy_ipv4_typos(host);
    if host.is_empty() {
        return Err("address is missing a host".to_string());
    }
    if !is_ipv4(&host) && !is_bracketed_ipv6(&host) && !is_mdns_instance(&host) {
        return Err(format!(
            "not an IP address or mDNS service name: {host}. Enter the IP and port shown on \
             the TV's Wireless debugging screen."
        ));
    }

    match port.parse::<u16>() {
        Ok(0) => Err(format!("port must be 1-65535, got {port}")),
        Ok(_) => Ok(format!("{host}:{port}")),
        Err(_) => Err(format!("invalid port: {port}")),
    }
}

/// `host:port` for [`normalize_connect_address`]. A bare IPv6 host is
/// bracketed, zone and all: `fd00::1` and 5555 joined plainly would read as
/// the address `fd00::1:5555`.
pub fn join_host_port(host: &str, port: u16) -> String {
    let host = host.trim();
    if is_bare_ipv6(host) {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// An unbracketed IPv6 literal, with or without a zone (`fe80::1%17`).
fn is_bare_ipv6(text: &str) -> bool {
    crate::adb::split_ipv6_zone(text).is_some()
}

/// A zone (`%17`, `%en0`) names the interface, which only a link-local
/// fe80:: address needs; on any other address Windows refuses the connect
/// (os error 10049). Earlier builds saved such zones, so drop it quietly
/// rather than refuse a saved TV.
fn drop_needless_ipv6_zone(host: String) -> String {
    let Some(inner) = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    else {
        return host;
    };
    match crate::adb::split_ipv6_zone(inner) {
        Some((ip, Some(_))) if !crate::adb::is_ipv6_link_local(&ip) => {
            tracing::debug!(%ip, "dropped the zone from an IPv6 address that is not link-local");
            format!("[{ip}]")
        }
        _ => host,
    }
}

/// Six two-character groups joined by `:` or `-`: a MAC address, often typed
/// where the IP belongs. The letter O counts as a zero, a common mix-up.
fn is_mac_address(text: &str) -> bool {
    let groups: Vec<&str> = text.split([':', '-']).collect();
    groups.len() == 6
        && (text.contains(':') != text.contains('-'))
        && groups.iter().all(|g| {
            g.len() == 2
                && g.chars()
                    .all(|c| c.is_ascii_hexdigit() || c == 'o' || c == 'O')
        })
}

/// Harmless IPv4 typos: trailing dots (`192.168.1.8.`) and a doubled dot
/// (`192..168.1.8`), the latter only when exactly four valid octets remain.
/// Anything else is left for the checks below to reject.
fn tidy_ipv4_typos(host: String) -> String {
    let trimmed = host.trim_end_matches('.');
    if !trimmed.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return trimmed.to_string();
    }
    if trimmed.contains("..") {
        let octets: Vec<&str> = trimmed.split('.').filter(|o| !o.is_empty()).collect();
        if octets.len() == 4 && octets.iter().all(|o| o.parse::<u8>().is_ok()) {
            return octets.join(".");
        }
        return host;
    }
    trimmed.to_string()
}

fn is_ipv4(host: &str) -> bool {
    let octets: Vec<&str> = host.split('.').collect();
    octets.len() == 4 && octets.iter().all(|o| o.parse::<u8>().is_ok())
}

/// Only the bracketed form. Bare IPv6 is ambiguous with `host:port` and adb
/// wants brackets anyway, so requiring them keeps the parse unambiguous.
fn is_bracketed_ipv6(host: &str) -> bool {
    // Validate exactly as `is_network_endpoint` does, so anything the parser
    // calls a network transport (including a scoped `fe80::1%en0`) can be
    // connected to.
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .is_some_and(|inner| {
            !inner.is_empty() && crate::adb::is_network_endpoint(&format!("[{inner}]:1"))
        })
}

/// An adb wireless-debugging mDNS instance, e.g.
/// `adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp`.
fn is_mdns_instance(host: &str) -> bool {
    host.contains("._tcp") && host.starts_with("adb-")
}

/// Batch-query device properties in a single shell call (matches v1's
/// optimization). The exact prop set is the union of what v1 used in
/// `Get-Devices` and `Show-DeviceProfile`.
///
/// Each read is its own sentinel-delimited section rather than one line of a
/// combined stdout. Positional parsing is not equivalent: the
/// leading `settings get global device_name` can print nothing at all on some
/// builds and a multi-line Exception on others, and either one shifts every
/// later index — so a device would silently report its model as its Android
/// version. Sections cannot drift, and a read that produces nothing degrades
/// to an empty value instead of corrupting its neighbours.
pub(crate) async fn harvest_properties(
    adb: &dyn AdbDriver,
    serial: &str,
) -> Result<DeviceProperties, String> {
    // The last read is `pm has-feature`, which exits 1 to say "no": an answer,
    // not a failure. `shell_batch` ends each call in `true`, so a TV that
    // answered every question isn't refused by the driver's nonzero-exit check.
    let mut read = crate::adb::shell_batch(adb, serial, &PROPERTY_READS).await;
    // adb's "error: closed": the transport dropped the call, usually as the
    // TV wakes or the adb server reconnects. Ask once more before the row is
    // left without details.
    if matches!(&read, Err(e) if transport_closed(&e.to_string())) {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        read = crate::adb::shell_batch(adb, serial, &PROPERTY_READS).await;
    }
    let out = read.map_err(|e| format!("device profile: {e}"))?;
    // Sections that did not print degrade to empty values on their own, so
    // the only real failure is a shell that produced nothing at all.
    if out.stdout.trim().is_empty() {
        return Err(format!(
            "device profile unavailable: {}",
            out.combined().trim()
        ));
    }

    Ok(properties_from_sections(&split_batch(
        &out.stdout,
        PROPERTY_READS.len(),
    )))
}

/// adb's report that the server or device dropped the connection mid-call.
fn transport_closed(error: &str) -> bool {
    error.lines().any(|line| line.trim() == "error: closed")
        || error.trim_end().ends_with("error: closed")
}

/// This device's type from one property read, without profiling every
/// connected device the way `device_profile_impl` does.
pub(crate) async fn device_type_for(
    adb: &dyn AdbDriver,
    serial: &str,
) -> Result<DeviceType, String> {
    harvest_properties(adb, serial)
        .await
        .map(|props| detect_device_type(&props))
}

/// The property reads, in the order `properties_from_sections` consumes them.
pub(crate) const PROPERTY_READS: [&str; 14] = [
    "settings get global device_name",
    "getprop ro.product.brand",
    "getprop ro.product.model",
    "getprop ro.product.device",
    "getprop ro.product.manufacturer",
    "getprop ro.build.version.release",
    "getprop ro.build.version.sdk",
    "getprop ro.build.id",
    "getprop ro.board.platform",
    "getprop ro.build.characteristics",
    "getprop ro.serialno",
    // The platform's own answer to "is this a TV?", independent of whatever
    // the OEM chose to put in ro.build.characteristics. Prints `true` or
    // `false`; anything else (an old build without the subcommand, a denied
    // shell) is no answer at all.
    "pm has-feature android.software.leanback",
    "getprop ro.product.name",
    // Fire OS publishes its own version here (e.g. "Fire OS 8.1.8.5 (...)"),
    // whereas ro.build.version.release only carries the underlying Android API
    // release ("11"). Empty on standard Android TV builds.
    "getprop ro.build.version.name",
];

/// Pure: map batched sections onto `DeviceProperties`. Split out so the
/// section-to-field mapping is testable without a driver.
fn properties_from_sections(sections: &[String]) -> DeviceProperties {
    let get = |i: usize| -> String {
        sections
            .get(i)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };

    // device_name's response can be the literal "null" or an Exception line —
    // treat those as "no friendly name set".
    let raw_friendly = get(0);
    let friendly_name = if raw_friendly.is_empty()
        || raw_friendly == "null"
        || raw_friendly.contains("Exception")
    {
        None
    } else {
        Some(raw_friendly)
    };

    DeviceProperties {
        friendly_name,
        brand: get(1),
        model: get(2),
        device_codename: get(3),
        manufacturer: get(4),
        android_release: get(5),
        sdk_level: get(6),
        build_id: get(7),
        board_platform: get(8),
        characteristics: get(9),
        serial_number: get(10),
        leanback: parse_bool_answer(&get(11)),
        product: get(12),
        build_version_name: get(13),
    }
}

/// `pm has-feature` prints `true` or `false`. Anything else — an empty
/// section, a usage message from a build that predates the subcommand, a
/// permission error — is not a "no": it is no answer, and the caller must not
/// read it as one.
fn parse_bool_answer(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

const MAX_DEVICE_NAME_LEN: usize = 64;

/// Validate and shell-quote a device name for `settings put global
/// device_name`. Printable ASCII only — the value rides through the
/// device-side shell, and ADB mangles non-ASCII inconsistently across
/// builds; an honest rejection beats a garbled name on the TV.
fn quote_device_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Device name is empty.".to_string());
    }
    if name.len() > MAX_DEVICE_NAME_LEN {
        return Err(format!(
            "Device name is too long ({} characters; maximum is {MAX_DEVICE_NAME_LEN}).",
            name.len()
        ));
    }
    if let Some(bad) = name.chars().find(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Err(format!(
            "Unsupported character {bad:?} — device names are limited to plain ASCII here."
        ));
    }
    Ok(super::quote_shell_arg(name))
}

/// `rename_device` — `settings put global device_name '<name>'`, the same
/// write the TV's Settings → About → Device name performs. Updates what
/// Google Home / Cast / this app display. Verified by reading the value
/// back. Cast/network discovery can take a while (or a reboot) to
/// re-broadcast the new name to other devices.
#[tauri::command]
pub async fn rename_device(
    state: State<'_, AppState>,
    serial: String,
    name: String,
) -> Result<crate::commands::apps::ActionResult, String> {
    use crate::commands::apps::ActionResult;

    let quoted = match quote_device_name(&name) {
        Ok(q) => q,
        Err(message) => {
            return Ok(ActionResult {
                ok: false,
                message,
                partial: false,
            })
        }
    };

    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(
            &serial,
            &format!("settings put global device_name {quoted}"),
        )
        .await
        .map_err(|e| format!("settings put device_name: {e}"))?;
    if out.shell_reported_failure() {
        return Ok(ActionResult {
            ok: false,
            message: out.combined().trim().to_string(),
            partial: false,
        });
    }

    // Read back — `settings put` exits quietly even when the write didn't
    // take (e.g. a restricted build), so the get is the real confirmation.
    let now = adb
        .shell(&serial, "settings get global device_name")
        .await
        .map_err(|e| format!("settings get device_name: {e}"))?;
    let current = now.stdout.trim();
    if current == name.trim() {
        Ok(ActionResult {
            ok: true,
            message: format!(
                "Renamed to \"{current}\". Cast / Google Home may take a while (or a reboot) \
                 to show the new name."
            ),
            partial: false,
        })
    } else {
        Ok(ActionResult {
            ok: false,
            message: format!("Device still reports device_name = {current:?} after the write."),
            partial: false,
        })
    }
}

fn friendly_model_for(device_type: DeviceType, props: &DeviceProperties) -> String {
    match device_type {
        DeviceType::Shield => {
            crate::engine::detection::shield_friendly_model(&props.device_codename)
        }
        DeviceType::GoogleTv => {
            if !props.model.is_empty() {
                props.model.clone()
            } else {
                "Google TV Device".to_string()
            }
        }
        DeviceType::Unknown => {
            if !props.model.is_empty() {
                props.model.clone()
            } else {
                "Unknown Device".to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::{state_with, MockAdb};

    #[tokio::test]
    async fn native_unapproved_rows_can_retry_and_forget_without_a_published_transport() {
        use crate::adb::{AdbOutput, AdbResult, ScanConnectOutcome, ScanConnectionProgress};
        use std::sync::{Arc, Mutex};
        struct NativePending {
            calls: Mutex<Vec<String>>,
        }
        #[async_trait::async_trait]
        impl AdbDriver for NativePending {
            fn uses_host_server(&self) -> bool {
                false
            }
            async fn scan_connection_progress(&self) -> ScanConnectionProgress {
                ScanConnectionProgress {
                    pending: vec!["192.0.2.1:5555".into()],
                    failed: vec![crate::adb::ScanConnectionFailure {
                        address: "192.0.2.2:5555".into(),
                        message: "timeout".into(),
                    }],
                    ..Default::default()
                }
            }
            async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
                assert_eq!(
                    args[0], "disconnect",
                    "must not wait on other TVs or invoke a host server"
                );
                self.calls.lock().unwrap().push(args.join(" "));
                Ok(AdbOutput {
                    stdout: String::new(),
                    stderr: String::new(),
                    exit_code: Some(0),
                })
            }
            async fn scan_connect(
                &self,
                address: &str,
                _: std::time::Duration,
            ) -> AdbResult<ScanConnectOutcome> {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("scan_connect {address}"));
                Ok(ScanConnectOutcome::Pending)
            }
            async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
                panic!("unapproved endpoint has no readable identity")
            }
        }
        let adb = Arc::new(NativePending {
            calls: Mutex::new(Vec::new()),
        });
        let state = AppState::new(
            adb.clone(),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let retried = reprompt_device_impl(&state, "192.0.2.1:5555")
            .await
            .unwrap();
        assert!(retried.ok);
        assert_eq!(retried.status, "none");
        assert!(!retried.message.contains("already authorized"));
        let failed_retry = reprompt_device_impl(&state, "192.0.2.2:5555")
            .await
            .unwrap();
        assert!(failed_retry.ok);
        let forgotten = forget_device_impl(&state, "192.0.2.1:5555").await.unwrap();
        assert_eq!(forgotten.disconnected, ["192.0.2.1:5555"]);
        assert_eq!(
            *adb.calls.lock().unwrap(),
            [
                "disconnect 192.0.2.1:5555",
                "scan_connect 192.0.2.1:5555",
                "disconnect 192.0.2.2:5555",
                "scan_connect 192.0.2.2:5555",
                "disconnect 192.0.2.1:5555",
            ]
        );
    }

    #[tokio::test]
    async fn native_add_by_ip_never_claims_a_prompt_and_only_the_button_requests_one() {
        use crate::adb::{AdbOutput, AdbResult, ApprovalRequestOutcome};
        use std::sync::{Arc, Mutex};
        struct NativeQuiet {
            calls: Mutex<Vec<String>>,
            outcome: Mutex<AdbResult<ApprovalRequestOutcome>>,
        }
        #[async_trait::async_trait]
        impl AdbDriver for NativeQuiet {
            fn uses_host_server(&self) -> bool {
                false
            }
            async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
                self.calls.lock().unwrap().push(args.join(" "));
                let ["connect", target] = args else {
                    panic!("unexpected {args:?}");
                };
                Ok(AdbOutput {
                    stdout: format!(
                        "failed to authenticate to {target}: this TV has not allowed this computer yet"
                    ),
                    stderr: String::new(),
                    exit_code: Some(0),
                })
            }
            async fn request_approval(&self, address: &str) -> AdbResult<ApprovalRequestOutcome> {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("request {address}"));
                std::mem::replace(
                    &mut *self.outcome.lock().unwrap(),
                    Ok(ApprovalRequestOutcome::Waiting),
                )
            }
            async fn cancel_approval(&self, address: &str) -> AdbResult<()> {
                self.calls.lock().unwrap().push(format!("cancel {address}"));
                Ok(())
            }
            async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
                panic!("an unapproved TV has nothing to read")
            }
        }
        let adb = Arc::new(NativeQuiet {
            calls: Mutex::new(Vec::new()),
            outcome: Mutex::new(Ok(ApprovalRequestOutcome::Waiting)),
        });
        let state = AppState::new(
            adb.clone(),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let added = connect_device_impl(&state, "192.0.2.1").await.unwrap();
        assert!(added.ok);
        assert!(
            added.message.contains("hasn't allowed this computer yet"),
            "{}",
            added.message
        );
        assert!(added.message.contains("Request approval"));
        assert!(!added.message.contains("approve this computer on the TV"));
        let waiting = request_device_approval_impl(&state, "192.0.2.1:5555")
            .await
            .unwrap();
        assert_eq!((waiting.ok, waiting.status.as_str()), (true, "waiting"));
        *adb.outcome.lock().unwrap() = Ok(ApprovalRequestOutcome::NotApproved);
        let ended = request_device_approval_impl(&state, "192.0.2.1:5555")
            .await
            .unwrap();
        assert_eq!((ended.ok, ended.status.as_str()), (false, "not_allowed"));
        *adb.outcome.lock().unwrap() = Ok(ApprovalRequestOutcome::Canceled);
        let canceled = request_device_approval_impl(&state, "192.0.2.1:5555")
            .await
            .unwrap();
        assert_eq!(
            (canceled.status.as_str(), canceled.message.as_str()),
            ("canceled", "")
        );
        *adb.outcome.lock().unwrap() =
            Err(crate::adb::AdbError::Transport("SIMULATED no route".into()));
        let unreachable = request_device_approval_impl(&state, "192.0.2.1:5555")
            .await
            .unwrap_err();
        assert!(unreachable.contains("SIMULATED no route"));
        assert_eq!(
            *adb.calls.lock().unwrap(),
            [
                "connect 192.0.2.1:5555",
                "request 192.0.2.1:5555",
                "request 192.0.2.1:5555",
                "request 192.0.2.1:5555",
                "request 192.0.2.1:5555",
            ]
        );
    }

    #[tokio::test]
    async fn transport_state_reads_only_the_transport_list() {
        let mock = MockAdb::default().on_raw(
            "devices",
            "List of devices attached\n192.0.2.1:5555\tunauthorized\n192.0.2.2:5555\tdevice\n",
        );
        let shells = mock.shell_log();
        let state = state_with(mock);
        assert_eq!(
            transport_state_impl(&state, "192.0.2.1:5555")
                .await
                .unwrap(),
            Some(DeviceStatus::Unauthorized)
        );
        assert_eq!(
            transport_state_impl(&state, "192.0.2.2:5555")
                .await
                .unwrap(),
            Some(DeviceStatus::Device)
        );
        // Exact keys only: another port on the same address is another transport.
        assert_eq!(
            transport_state_impl(&state, "192.0.2.1:5556")
                .await
                .unwrap(),
            None
        );
        assert!(shells.lock().unwrap().is_empty(), "no property reads");
    }

    #[tokio::test]
    async fn platform_tools_has_no_separate_approval_request() {
        let state = state_with(MockAdb::default());
        assert!(request_device_approval_impl(&state, "192.0.2.1:5555")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn native_offline_route_retries_without_a_scan_job_and_leaves_ready_tv_alone() {
        use crate::adb::{AdbOutput, AdbResult, ScanConnectOutcome};
        use std::sync::{Arc, Mutex};
        const OFFLINE: &str = "[fe80::abcd%14]:5555";
        const READY: &str = "192.0.2.42:5555";
        struct NativeOffline {
            calls: Mutex<Vec<String>>,
        }
        #[async_trait::async_trait]
        impl AdbDriver for NativeOffline {
            fn uses_host_server(&self) -> bool {
                false
            }
            async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
                self.calls.lock().unwrap().push(args.join(" "));
                let stdout = match args {
                    ["devices"] => {
                        format!("List of devices attached\n{READY}\tdevice\n{OFFLINE}\toffline\n")
                    }
                    ["disconnect", target] if *target == OFFLINE => String::new(),
                    _ => panic!("must not disconnect another TV or use a blocking connect"),
                };
                Ok(AdbOutput {
                    stdout,
                    stderr: String::new(),
                    exit_code: Some(0),
                })
            }
            async fn scan_connect(
                &self,
                address: &str,
                _: std::time::Duration,
            ) -> AdbResult<ScanConnectOutcome> {
                assert_eq!(address, OFFLINE);
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("scan_connect {address}"));
                Ok(ScanConnectOutcome::Pending)
            }
            async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
                panic!("retry must not probe hardware identity or other TVs")
            }
        }
        let adb = Arc::new(NativeOffline {
            calls: Mutex::new(Vec::new()),
        });
        let state = AppState::new(
            adb.clone(),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let retried = reprompt_device_impl(&state, OFFLINE).await.unwrap();
        assert!(retried.ok);
        assert_eq!(retried.status, "none");
        assert!(!retried.message.contains("already authorized"));
        let ready = reprompt_device_impl(&state, READY).await.unwrap();
        assert!(ready.ok);
        assert_eq!(ready.status, "device");
        assert_eq!(
            *adb.calls.lock().unwrap(),
            [
                "devices",
                &format!("disconnect {OFFLINE}"),
                &format!("scan_connect {OFFLINE}"),
                "devices"
            ]
        );
    }

    /// Build what a device's batched property read looks like on the wire:
    /// one section per entry in `PROPERTY_READS`, sentinel-delimited. Short
    /// inputs pad with empty sections, mirroring a device that has a prop unset.
    fn batched_props(values: &[&str]) -> String {
        let mut sections: Vec<String> = values.iter().map(|v| (*v).to_string()).collect();
        sections.resize(PROPERTY_READS.len(), String::new());
        sections.join(&format!("\n{}\n", crate::adb::BATCH_SEPARATOR))
    }

    #[test]
    fn every_property_read_maps_to_a_field() {
        // The section-to-field mapping in `properties_from_sections` is
        // positional over PROPERTY_READS; a read added without a matching
        // `get(N)` would silently go nowhere.
        let sections: Vec<String> = (0..PROPERTY_READS.len())
            .map(|i| format!("value{i}"))
            .collect();
        let props = properties_from_sections(&sections);
        assert_eq!(props.friendly_name.as_deref(), Some("value0"));
        assert_eq!(props.brand, "value1");
        assert_eq!(props.model, "value2");
        assert_eq!(props.device_codename, "value3");
        assert_eq!(props.manufacturer, "value4");
        assert_eq!(props.android_release, "value5");
        assert_eq!(props.sdk_level, "value6");
        assert_eq!(props.build_id, "value7");
        assert_eq!(props.board_platform, "value8");
        assert_eq!(props.characteristics, "value9");
        assert_eq!(props.serial_number, "value10");
        // `value11` is neither `true` nor `false`, so the leanback answer is
        // absent rather than negative — the field is still fed by section 11.
        assert_eq!(props.leanback, None);
        assert_eq!(props.product, "value12");
        assert_eq!(props.build_version_name, "value13");
        let yes = vec!["true".to_string(); PROPERTY_READS.len()];
        assert_eq!(properties_from_sections(&yes).leanback, Some(true));
    }

    #[cfg(unix)]
    #[test]
    fn the_property_batch_exits_zero_when_the_last_read_says_no() {
        // Stand-ins that behave like the real reads: `pm has-feature` prints
        // `false` and exits 1. The real driver rejects any nonzero status, so
        // the batch as a whole must not carry that 1.
        let calls = crate::adb::batch_commands(&PROPERTY_READS);
        assert_eq!(calls.len(), 1, "the profile stays one round trip");
        let script = format!(
            "settings() {{ echo x; }}; getprop() {{ echo x; }}; pm() {{ echo false; return 1; }}; {}",
            calls[0]
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.status);
        let sections = split_batch(&String::from_utf8_lossy(&out.stdout), PROPERTY_READS.len());
        assert_eq!(properties_from_sections(&sections).leanback, Some(false));
    }

    #[tokio::test]
    async fn a_device_that_answers_no_to_leanback_is_still_profiled() {
        // A batch reports only its last command's exit code, and the last
        // read is `pm has-feature`, which exits 1 to say "no". A device that
        // answered every question must not be refused with "adb process
        // failed (exit code Some(1))". The exit code carries no information
        // about the reads that came before it.
        let mock = MockAdb::default().on_shell_exit(
            "settings get global device_name",
            &batched_props(&[
                "Bryan's Pixel",
                "google",
                "Pixel 8",
                "shiba",
                "Google",
                "15",
                "35",
                "AP4A",
                "zuma",
                "",
                "58040DLCH005YV",
                "false",
            ]),
            1,
        );

        let props = harvest_properties(&mock, "58040DLCH005YV").await.unwrap();

        assert_eq!(props.leanback, Some(false));
        assert_eq!(props.brand, "google");
        assert_eq!(props.model, "Pixel 8");
        assert_eq!(props.serial_number, "58040DLCH005YV");
    }

    #[tokio::test]
    async fn a_closed_transport_is_asked_once_more() {
        let props = batched_props(&["", "NVIDIA", "SHIELD Android TV"]);
        let mock = MockAdb::default().on_shell_results(
            "settings get global device_name",
            &[Err("error: closed"), Ok(props.as_str())],
        );
        let log = mock.shell_log();
        let read = harvest_properties(&mock, "192.168.1.5:5555").await.unwrap();
        assert_eq!(read.model, "SHIELD Android TV");
        assert_eq!(log.lock().unwrap().len(), 2);

        // Closed twice: the error stands (the row stays, without details).
        let mock =
            MockAdb::default().on_shell_err("settings get global device_name", "error: closed");
        let log = mock.shell_log();
        let err = harvest_properties(&mock, "192.168.1.5:5555")
            .await
            .unwrap_err();
        assert!(err.contains("error: closed"), "{err}");
        assert_eq!(log.lock().unwrap().len(), 2);

        // Any other failure is not retried.
        let mock = MockAdb::default()
            .on_shell_err("settings get global device_name", "error: device offline");
        let log = mock.shell_log();
        assert!(harvest_properties(&mock, "192.168.1.5:5555").await.is_err());
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_shell_that_prints_nothing_is_still_a_failure() {
        let mock = MockAdb::default().on_shell_exit("settings get global device_name", "", 1);

        let err = harvest_properties(&mock, "58040DLCH005YV")
            .await
            .unwrap_err();

        assert!(err.contains("device profile unavailable"), "{err}");
    }

    #[tokio::test]
    async fn silent_device_name_read_does_not_shift_the_android_version() {
        // `settings get global device_name` prints nothing on some builds.
        // A positional parse would slide every later value up one, so the TV
        // would report its brand as its friendly name and its model as its
        // Android version. Sections keep each read in its own slot.
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n192.168.42.71:5555\tdevice\n",
            )
            .on_shell(
                "settings get global device_name",
                &batched_props(&[
                    "",
                    "NVIDIA",
                    "SHIELD Android TV",
                    "mdarcy",
                    "NVIDIA",
                    "11",
                    "30",
                    "PPR1",
                    "tegra",
                    "tv",
                    "0323220012345",
                ]),
            );
        let state = state_with(mock);
        let devices = list_devices_impl(&state).await.unwrap();
        let props = devices[0].properties.as_ref().unwrap();

        assert_eq!(props.friendly_name, None);
        assert_eq!(props.brand, "NVIDIA");
        assert_eq!(props.android_release, "11");
        assert_eq!(props.sdk_level, "30");
        assert_eq!(props.serial_number, "0323220012345");
    }

    #[tokio::test]
    async fn multiline_settings_exception_stays_inside_its_own_section() {
        // The other failure shape: `settings get` throws and prints a
        // multi-line stack trace, which under positional parsing would push
        // every real property down by however many lines the trace is.
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n192.168.42.71:5555\tdevice\n",
            )
            .on_shell(
                "settings get global device_name",
                &batched_props(&[
                    "Exception occurred while executing:\n  java.lang.SecurityException\n  at android.os.Parcel",
                    "TCL",
                    "QM7L Pro",
                    "",
                    "TCL",
                    "14",
                    "34",
                ]),
            );
        let state = state_with(mock);
        let devices = list_devices_impl(&state).await.unwrap();
        let props = devices[0].properties.as_ref().unwrap();

        assert_eq!(props.friendly_name, None);
        assert_eq!(props.brand, "TCL");
        assert_eq!(props.model, "QM7L Pro");
        assert_eq!(props.android_release, "14");
        assert_eq!(props.sdk_level, "34");
        // Reads the device never answered stay empty rather than borrowing a
        // neighbour's value.
        assert_eq!(props.build_id, "");
        assert_eq!(props.serial_number, "");
    }

    fn row(serial: &str, hardware_id: &str) -> Device {
        Device {
            id: 0,
            serial: serial.to_string(),
            name: "TV".into(),
            model: "TV".into(),
            device_type: DeviceType::Unknown,
            tv_evidence: TvEvidence::Unknown,
            status: DeviceStatus::Device,
            connection: crate::engine::types::ConnectionType::Network,
            properties: Some(DeviceProperties {
                serial_number: hardware_id.to_string(),
                ..Default::default()
            }),
            support: Default::default(),
        }
    }

    fn unidentified(serial: &str) -> Device {
        Device {
            id: 0,
            serial: serial.to_string(),
            name: serial.to_string(),
            model: String::new(),
            device_type: DeviceType::Unknown,
            tv_evidence: TvEvidence::Unknown,
            status: DeviceStatus::Unauthorized,
            connection: crate::engine::types::ConnectionType::Network,
            properties: None,
            support: Default::default(),
        }
    }

    #[test]
    fn one_device_reached_two_ways_collapses_to_the_usable_address() {
        // adb auto-connects the device under its mDNS service name, and the
        // scan then dials the same device by address.
        let devices = vec![
            row(
                "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp",
                "58040DLCH005YV",
            ),
            row("192.168.42.211:34083", "58040DLCH005YV"),
        ];

        let collapsed = renumber(collapse_duplicate_transports(devices));

        assert_eq!(collapsed.len(), 1);
        assert_eq!(collapsed[0].serial, "192.168.42.211:34083");
        assert_eq!(collapsed[0].id, 1);
    }

    #[test]
    fn the_service_name_survives_when_it_is_the_only_transport() {
        let devices = vec![row(
            "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp",
            "58040DLCH005YV",
        )];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(collapsed.len(), 1);
        assert_eq!(
            collapsed[0].serial,
            "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp"
        );
    }

    #[test]
    fn a_usb_serial_is_never_displaced_by_an_address() {
        // A device on USB and network at once keeps the USB row's serial only
        // if the address form does not exist; here it does, and the address is
        // the one a person can retype. The point of the assertion is that the
        // *USB* serial is not mistaken for an address by is_ip_port.
        assert!(!is_ip_port("0323220012345"));
        assert!(!is_ip_port(
            "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp"
        ));
        assert!(is_ip_port("192.168.42.211:34083"));
        assert!(is_ip_port("[fe80::1]:41541"));
        assert!(!is_ip_port("192.168.42.211"));
        assert!(!is_ip_port("192.168.42:5555"));
    }

    #[test]
    fn different_hardware_ids_stay_separate_however_alike_the_addresses_look() {
        let devices = vec![
            row("192.168.42.211:34083", "AAAAAAA"),
            row("192.168.42.211:5555", "BBBBBBB"),
        ];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(collapsed.len(), 2, "two TVs at one address are two TVs");
    }

    #[test]
    fn devices_without_an_id_are_never_merged_into_each_other() {
        // Unauthorized devices cannot be queried, so there is no evidence they
        // are the same device. Merging on address alone is exactly the claim
        // the repo's identity rule forbids.
        let devices = vec![
            unidentified("192.168.42.143:5555"),
            unidentified("adb-mystery._adb-tls-connect._tcp"),
        ];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(collapsed.len(), 2);
    }

    #[test]
    fn an_identified_device_never_absorbs_an_unidentified_one() {
        let devices = vec![
            row("192.168.42.211:34083", "58040DLCH005YV"),
            unidentified("adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp"),
        ];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(
            collapsed.len(),
            2,
            "an unauthorized row has no verified id, so it cannot be merged"
        );
    }

    #[test]
    fn placeholder_hardware_ids_are_not_identities() {
        // Some builds answer `unknown` rather than leaving ro.serialno unset.
        // Treating that as an id would fold every such device into one row.
        let devices = vec![
            row("192.168.42.1:5555", "unknown"),
            row("192.168.42.2:5555", "Unknown"),
            row("192.168.42.3:5555", "   "),
        ];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(collapsed.len(), 3);
        assert!(collapsed.iter().all(|d| hardware_id(d).is_none()));
    }

    #[test]
    fn a_disconnected_twin_does_not_merge_with_a_live_one() {
        // Same hardware, but one transport is offline. Collapsing them would
        // report a dead endpoint as reachable.
        let mut offline = row("192.168.42.211:5555", "58040DLCH005YV");
        offline.status = DeviceStatus::Offline;
        let devices = vec![row("192.168.42.211:34083", "58040DLCH005YV"), offline];

        let collapsed = collapse_duplicate_transports(devices);

        assert_eq!(collapsed.len(), 2);
    }

    #[test]
    fn a_collapsed_alias_resolves_to_its_row_by_hardware_id() {
        let mdns = "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp";
        let transports = vec![
            row(mdns, "58040DLCH005YV"),
            row("192.168.42.211:34083", "58040DLCH005YV"),
        ];
        let devices = renumber(collapse_duplicate_transports(transports.clone()));

        let found = resolve_profile(&transports, devices.clone(), mdns).expect("alias resolves");
        assert_eq!(found.serial, "192.168.42.211:34083");
        let direct = resolve_profile(&transports, devices, "192.168.42.211:34083").unwrap();
        assert_eq!(direct.serial, "192.168.42.211:34083");
    }

    #[test]
    fn an_alias_without_a_verified_id_resolves_to_nothing() {
        // The unauthorized transport shares the address of a listed device,
        // but there is no evidence it is that device.
        let transports = vec![
            row("192.168.42.211:34083", "58040DLCH005YV"),
            row("192.168.42.211:5555", "unknown"),
        ];
        let mut devices = renumber(collapse_duplicate_transports(transports.clone()));
        // Simulate the placeholder row having been dropped from the list, so a
        // lookup can only succeed by guessing.
        devices.retain(|d| d.serial != "192.168.42.211:5555");
        assert!(resolve_profile(&transports, devices.clone(), "192.168.42.211:5555").is_none());
        assert!(resolve_profile(&transports, devices, "192.168.42.99:5555").is_none());
    }

    #[test]
    fn an_offline_alias_does_not_resolve_to_a_live_twin() {
        let mut offline = row("adb-x._adb-tls-connect._tcp", "58040DLCH005YV");
        offline.status = DeviceStatus::Offline;
        let transports = vec![row("192.168.42.211:34083", "58040DLCH005YV"), offline];
        let mut devices = renumber(collapse_duplicate_transports(transports.clone()));
        devices.retain(|d| d.status == DeviceStatus::Device);
        assert!(resolve_profile(&transports, devices, "adb-x._adb-tls-connect._tcp").is_none());
    }

    #[tokio::test]
    async fn device_profile_answers_for_a_collapsed_alias() {
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n\
                 adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp\tdevice\n\
                 192.168.42.211:34083\tdevice\n",
            )
            .on_shell(
                "settings get global device_name",
                &batched_props(&[
                    "Living Room",
                    "NVIDIA",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "",
                    "58040DLCH005YV",
                ]),
            );
        let state = state_with(mock);
        let listed = list_devices_impl(&state).await.unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        let device = device_profile_impl(&state, "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp")
            .await
            .expect("an alias of a listed device is found");
        assert_eq!(device.serial, listed[0].serial);
    }

    #[tokio::test]
    async fn lost_socket_during_profiling_is_not_an_authorized_device() {
        let state = state_with(
            MockAdb::default()
                .on_raw(
                    "devices",
                    "List of devices attached\n192.168.1.2:5555\tdevice\n",
                )
                .on_shell_err("getprop", "Connection to the TV was lost"),
        );
        let error = list_devices_impl(&state)
            .await
            .expect_err("profile must fail");
        assert!(error.contains("Connection to the TV was lost"));
    }

    #[tokio::test]
    async fn list_devices_impl_parses_authorized_and_unauthorized() {
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n\
                 192.168.42.71:5555\tdevice\n\
                 192.168.42.143:5555\tunauthorized\n",
            )
            // harvest_properties' batched reads — give a brand so the name
            // resolves; other props default.
            .on_shell(
                "settings get global device_name",
                &batched_props(&["Living Room", "NVIDIA"]),
            );
        let state = state_with(mock);
        let devices = list_devices_impl(&state).await.unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].serial, "192.168.42.71:5555");
        assert_eq!(
            devices[0].status,
            crate::engine::types::DeviceStatus::Device
        );
        // Unauthorized device is surfaced with no properties.
        assert_eq!(
            devices[1].status,
            crate::engine::types::DeviceStatus::Unauthorized
        );
        assert!(devices[1].properties.is_none());
    }

    #[tokio::test]
    async fn the_built_in_engine_names_only_tvs_it_has_current_evidence_for() {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        let cast_names = crate::net::CastNames::with_lookup(std::sync::Arc::new(move |ip| {
            seen.lock().unwrap().push(ip);
            Box::pin(async move { Some(format!("TV at {ip}")) })
        }));
        // (RFC 1918 addresses: only those are ever looked up.) .10 refused recently, .11 is waiting on a request whose key
        // reached it, .12 refused long ago: listed, but by address only.
        let mock = MockAdb::default()
            .without_host_server()
            .with_progress(crate::adb::ScanConnectionProgress {
                not_allowed: vec!["10.0.50.10:5555".into()],
                awaiting_authorization: vec!["10.0.50.11:5555".into()],
                ..Default::default()
            })
            .on_raw(
                "devices",
                "List of devices attached\n\
                 10.0.50.10:5555\tunauthorized\n\
                 10.0.50.11:5555\tunauthorized\n\
                 10.0.50.12:5555\tunauthorized\n",
            );
        let state = state_with(mock).with_cast_names(std::sync::Arc::new(cast_names));
        let devices = list_devices_impl(&state).await.unwrap();
        let names: Vec<_> = devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            ["TV at 10.0.50.10", "TV at 10.0.50.11", "10.0.50.12:5555"]
        );
        let mut asked = asked.lock().unwrap().clone();
        asked.sort_unstable();
        assert_eq!(
            asked,
            [Ipv4Addr::new(10, 0, 50, 10), Ipv4Addr::new(10, 0, 50, 11)],
            "no lookup without current evidence"
        );
        assert!(devices.iter().all(|d| d.properties.is_none()));
    }

    #[tokio::test]
    async fn an_unqueried_network_tv_is_named_from_its_cast_endpoint() {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        let cast_names = crate::net::CastNames::with_lookup(std::sync::Arc::new(move |ip| {
            seen.lock().unwrap().push(ip);
            Box::pin(async move {
                (ip == Ipv4Addr::new(192, 168, 42, 143)).then(|| "Bedroom TV".to_string())
            })
        }));
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n\
                 192.168.42.71:5555\tdevice\n\
                 192.168.42.143:5555\tunauthorized\n\
                 192.168.42.25:5555\tunauthorized\n\
                 192.168.42.60:5555\toffline\n\
                 adb-1323719049001._adb-tls-connect._tcp\toffline\n",
            )
            .on_shell(
                "settings get global device_name",
                &batched_props(&["Living Room", "NVIDIA"]),
            );
        let state = state_with(mock).with_cast_names(std::sync::Arc::new(cast_names));
        let devices = list_devices_impl(&state).await.unwrap();
        let name = |serial: &str| {
            devices
                .iter()
                .find(|d| d.serial == serial)
                .map(|d| d.name.clone())
                .unwrap()
        };
        assert_eq!(name("192.168.42.143:5555"), "Bedroom TV");
        assert_eq!(name("192.168.42.25:5555"), "192.168.42.25:5555");
        assert_eq!(name("192.168.42.60:5555"), "192.168.42.60:5555");
        assert_eq!(
            name("adb-1323719049001._adb-tls-connect._tcp"),
            "adb-1323719049001._adb-tls-connect._tcp"
        );
        let mut asked = asked.lock().unwrap().clone();
        asked.sort_unstable();
        assert_eq!(
            asked,
            [
                Ipv4Addr::new(192, 168, 42, 25),
                Ipv4Addr::new(192, 168, 42, 143)
            ],
            "only unauthorized network rows are looked up"
        );
    }

    #[tokio::test]
    async fn one_tv_with_an_unreadable_profile_keeps_its_own_row_and_spares_the_others() {
        let props = batched_props(&[
            "Living Room",
            "NVIDIA",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "SERIAL-A",
        ]);
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n\
                 192.168.42.71:5555\tdevice\n\
                 192.168.42.72:5555\tdevice\n\
                 192.168.42.73:5555\tdevice\n",
            )
            .on_shell_for("192.168.42.72:5555", "settings get global device_name", "")
            .on_shell("settings get global device_name", &props);
        let state = state_with(mock);
        let listed = list_devices_impl(&state).await.unwrap();
        // .71 and .73 answer with the same hardware id and collapse; .72 said
        // nothing, so it is unknown and stays on its own.
        assert_eq!(listed.len(), 2, "{listed:?}");
        let blank = listed
            .iter()
            .find(|d| d.serial == "192.168.42.72:5555")
            .unwrap();
        assert!(blank.properties.is_none());
        assert_eq!(blank.device_type, DeviceType::Unknown);
        assert_eq!(blank.tv_evidence, TvEvidence::Unknown);

        let profile = device_profile_impl(&state, "192.168.42.71:5555")
            .await
            .unwrap();
        assert_eq!(profile.name, "Living Room");
        assert!(device_profile_impl(&state, "192.168.42.72:5555")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn a_single_device_profile_looks_up_no_other_tvs_name() {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = asked.clone();
        let cast_names = crate::net::CastNames::with_lookup(std::sync::Arc::new(move |ip| {
            seen.lock().unwrap().push(ip);
            Box::pin(async move { Some(format!("TV at {ip}")) })
        }));
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n\
                 192.168.42.71:5555\tdevice\n\
                 192.168.42.143:5555\tunauthorized\n\
                 192.168.42.25:5555\tunauthorized\n",
            )
            .on_shell(
                "settings get global device_name",
                &batched_props(&["Living Room", "NVIDIA"]),
            );
        let state = state_with(mock).with_cast_names(std::sync::Arc::new(cast_names));
        let device = device_profile_impl(&state, "192.168.42.71:5555")
            .await
            .unwrap();
        assert_eq!(device.name, "Living Room");
        assert!(
            asked.lock().unwrap().is_empty(),
            "profiling one TV must not wait on other TVs' Cast ports"
        );
        // An unauthorized TV's own profile still carries its name.
        let device = device_profile_impl(&state, "192.168.42.143:5555")
            .await
            .unwrap();
        assert_eq!(device.name, "TV at 192.168.42.143");
        assert_eq!(
            asked.lock().unwrap().clone(),
            [Ipv4Addr::new(192, 168, 42, 143)]
        );
    }

    #[test]
    fn add_by_ip_accepts_ipv6_with_or_without_brackets_and_port() {
        for (typed, expected) in [
            (
                "fdbc:b438:15c8:4921:5d54:fed3:357c:710",
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:5555",
            ),
            (
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]",
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:5555",
            ),
            (
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:41541",
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:41541",
            ),
            ("2001:db8::7", "[2001:db8::7]:5555"),
            (" [2001:db8::7]:5555 ", "[2001:db8::7]:5555"),
            (
                "fe80::1309:97cb:80f6:19b7%17",
                "[fe80::1309:97cb:80f6:19b7%17]:5555",
            ),
            (
                "[fe80::1309:97cb:80f6:19b7%17]",
                "[fe80::1309:97cb:80f6:19b7%17]:5555",
            ),
            (
                "[fe80::1309:97cb:80f6:19b7%17]:5555",
                "[fe80::1309:97cb:80f6:19b7%17]:5555",
            ),
            ("fe80::1", "[fe80::1]:5555"),
        ] {
            assert_eq!(
                normalize_connect_address(typed).as_deref(),
                Ok(expected),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_zone_on_an_address_that_is_not_link_local_is_dropped() {
        // 2.6.0 could save a zoned ULA address; its redial must still work.
        for (typed, expected) in [
            (
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710%17]:5555",
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:5555",
            ),
            (
                "fdbc:b438:15c8:4921:5d54:fed3:357c:710%19",
                "[fdbc:b438:15c8:4921:5d54:fed3:357c:710]:5555",
            ),
            ("[2001:db8::7%en0]", "[2001:db8::7]:5555"),
            ("[fe80::1%en0]:41541", "[fe80::1%en0]:41541"),
        ] {
            assert_eq!(
                normalize_connect_address(typed).as_deref(),
                Ok(expected),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_host_and_port_join_into_the_address_that_was_meant() {
        for (host, expected) in [
            ("fd00::1", "[fd00::1]:5555"),
            (" fe80::1%17 ", "[fe80::1%17]:5555"),
            ("[fd00::1]", "[fd00::1]:5555"),
            ("192.168.1.8", "192.168.1.8:5555"),
        ] {
            let joined = join_host_port(host, 5555);
            assert_eq!(joined, expected, "{host}");
            assert_eq!(
                normalize_connect_address(&joined).as_deref(),
                Ok(expected),
                "{host}"
            );
        }
    }

    #[test]
    fn a_zone_must_be_an_interface_name_or_number() {
        for typed in [
            "[fe80::1%]:5555",
            "fe80::1%17:5555",
            "[fe80::1%17:5555]:5555",
            "[fe80::1%e n0]:5555",
            "fe80::1%/x",
        ] {
            assert!(normalize_connect_address(typed).is_err(), "{typed}");
        }
        assert!(!crate::adb::is_network_endpoint("[fe80::1%17:5555]:5555"));
        assert!(crate::adb::is_network_endpoint("[fe80::1%en0.5_a-b]:5555"));
        assert!(normalize_connect_address("fdbc::zz").is_err());
        assert!(normalize_connect_address("[fdbc::1]:0").is_err());
    }

    #[test]
    fn pairing_an_ipv6_address_still_needs_the_port_from_the_tv() {
        for typed in ["fd00::1", "[fd00::1]", "fe80::1%17"] {
            assert!(normalize_pairing_address(typed).is_err(), "{typed}");
        }
        assert_eq!(
            normalize_pairing_address("[fd00::1]:37000").as_deref(),
            Ok("[fd00::1]:37000")
        );
    }

    #[test]
    fn normalize_accepts_a_scoped_ipv6_endpoint_from_discovery() {
        // #128: mDNS can report a link-local host with its scope, and
        // endpoint() brackets it as-is. Rejecting it here would make the
        // auto-connect retry for 45 s and give up on a device it had found.
        assert_eq!(
            normalize_connect_address("[fe80::1%en0]:41541").unwrap(),
            "[fe80::1%en0]:41541"
        );
        assert_eq!(
            normalize_connect_address("[fe80::1]:41541").unwrap(),
            "[fe80::1]:41541"
        );
        assert!(normalize_connect_address("[fe80::zz%en0]:41541").is_err());
        let services = parse_mdns_services(
            "List of discovered mdns services\n\
             adb-V6SER-c2\t_adb-tls-connect._tcp\tfe80::1%en0:41541\n",
        );
        assert!(normalize_connect_address(&services[0].endpoint()).is_ok());
    }

    #[test]
    fn normalize_accepts_an_mdns_service_name_from_discovery() {
        // Discovery shows these; refusing to accept one back would stop a
        // user pasting what the app has just told them (GitHub #88).
        let instance = "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp";
        assert_eq!(
            normalize_connect_address(&format!("{instance}:41541")).unwrap(),
            format!("{instance}:41541")
        );
        assert_eq!(
            normalize_connect_address(instance).unwrap(),
            format!("{instance}:5555")
        );
    }

    #[test]
    fn normalize_keeps_a_bracketed_ipv6_host_whole() {
        // The port is what follows the bracket, not the first colon.
        assert_eq!(
            normalize_connect_address("[fe80::1c2d:3e4f]:41541").unwrap(),
            "[fe80::1c2d:3e4f]:41541"
        );
        assert_eq!(normalize_connect_address("[::1]").unwrap(), "[::1]:5555");
    }

    #[test]
    fn normalize_still_rejects_things_that_are_not_endpoints() {
        for bad in [
            "not-a-host:5555",
            "192.168.1:5555",
            "192.168.1.300:5555",
            "[fe80::zz]:5555",
            "[fe80::1",
            "[fe80::1]5555",
            ":5555",
            "192.168.1.5:0",
            "192.168.1.5:port",
        ] {
            assert!(
                normalize_connect_address(bad).is_err(),
                "{bad} should not be accepted"
            );
        }
    }

    #[tokio::test]
    async fn successful_pair_establishes_trust_without_connecting_to_5555() {
        let mock = MockAdb::default().on_raw(
            "pair 192.168.42.71:43219 123456",
            "Successfully paired to 192.168.42.71:43219\n",
        );
        let raw_log = mock.raw_log();
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.71:43219", "123456")
            .await
            .unwrap();

        assert!(result.ok);
        assert_eq!(result.message, "Paired.");
        assert_eq!(result.instance, None, "no pairing service was advertised");
        let log = raw_log.lock().unwrap();
        assert!(log.contains(&"pair 192.168.42.71:43219 123456".to_string()));
        assert!(
            log.iter().all(|c| !c.starts_with("connect")),
            "pairing never connects by itself: {log:?}"
        );
    }

    #[tokio::test]
    async fn pair_records_the_instance_advertised_on_that_pairing_port() {
        let mock = MockAdb::default()
            .on_raw(
                "pair 192.168.42.211:45439 123456",
                "Successfully paired to 192.168.42.211:45439\n",
            )
            .on_raw("mdns services", &mdns_pixel(46545));
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.211:45439", "123456")
            .await
            .unwrap();

        assert_eq!(
            result.instance.as_deref(),
            Some("adb-58040DLCH005YV-A1b2C3")
        );
    }

    #[tokio::test]
    async fn pair_takes_the_name_the_device_reported_while_pairing() {
        // platform-tools prints the device's PeerInfo name; it agrees with
        // the advertisement on the serial, so the reported name is kept.
        let mock = MockAdb::default()
            .on_raw(
                "pair 192.168.42.211:45439 123456",
                "Successfully paired to 192.168.42.211:45439 [guid=adb-58040DLCH005YV-jBeCEe]\n",
            )
            .on_raw("mdns services", &mdns_pixel(46545));
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.211:45439", "123456")
            .await
            .unwrap();

        assert_eq!(
            result.instance.as_deref(),
            Some("adb-58040DLCH005YV-jBeCEe")
        );
    }

    #[tokio::test]
    async fn pair_trusts_neither_name_when_their_serials_disagree() {
        let mock = MockAdb::default()
            .on_raw(
                "pair 192.168.42.211:45439 123456",
                "Successfully paired to 192.168.42.211:45439 [guid=adb-OTHERTV0001-q1W2e3]\n",
            )
            .on_raw("mdns services", &mdns_pixel(46545));
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.211:45439", "123456")
            .await
            .unwrap();

        assert!(result.ok);
        assert_eq!(result.instance, None);
    }

    #[tokio::test]
    async fn pair_without_a_host_server_uses_only_the_reported_name() {
        for (printed, expected) in [
            (
                "Successfully paired to 192.0.2.5:40000 [guid=adb-FAKE0001-a1B2c3]",
                Some("adb-FAKE0001-a1B2c3"),
            ),
            ("Successfully paired to 192.0.2.5:40000", None),
            (
                "Successfully paired to 192.0.2.5:40000 [guid=Living Room TV]",
                None,
            ),
            (
                "Successfully paired to 192.0.2.5:40000 [guid=adb-1321920044953]",
                None,
            ),
        ] {
            let mock = MockAdb::default()
                .without_host_server()
                .on_raw("pair 192.0.2.5:40000 123456", printed)
                .on_raw("mdns services", &mdns_pixel(46545));
            let raw_log = mock.raw_log();
            let state = state_with(mock);

            let result = pair_device_impl(&state, "192.0.2.5:40000", "123456")
                .await
                .unwrap();

            assert!(result.ok);
            assert_eq!(result.instance.as_deref(), expected, "{printed}");
            assert_eq!(
                *raw_log.lock().unwrap(),
                vec!["pair 192.0.2.5:40000 123456".to_string()],
                "no multicast browse before or after pairing"
            );
        }
    }

    #[tokio::test]
    async fn forget_without_a_host_server_never_promises_a_reattach() {
        let mock = MockAdb::default()
            .without_host_server()
            .on_raw(
                "devices",
                &format!("List of devices attached\n{PIXEL_IP}\tdevice\n"),
            )
            .on_raw("disconnect", "disconnected")
            .on_raw("mdns services", &mdns_pixel(46545))
            .on_shell_for(PIXEL_IP, "ro.serialno", "58040DLCH005YV\n");
        let raw_log = mock.raw_log();
        let state = state_with(mock);

        let r = forget_device_impl(&state, PIXEL_IP).await.unwrap();

        assert!(r.ok);
        assert!(!r.still_advertised);
        assert_ne!(r.message, READVERTISE_MESSAGE);
        assert!(raw_log
            .lock()
            .unwrap()
            .iter()
            .all(|c| !c.starts_with("mdns")));
    }

    #[tokio::test]
    async fn failed_pair_remains_a_failure_and_does_not_connect() {
        let mock = MockAdb::default().on_raw(
            "pair 192.168.42.71:43219 123456",
            "Failed: Wrong password\n",
        );
        let raw_log = mock.raw_log();
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.71:43219", "123456")
            .await
            .unwrap();

        assert!(!result.ok);
        assert_eq!(result.message, "Failed: Wrong password");
        let log = raw_log.lock().unwrap();
        assert!(log.contains(&"pair 192.168.42.71:43219 123456".to_string()));
        assert!(log.iter().all(|c| !c.starts_with("connect")), "{log:?}");
    }

    #[tokio::test]
    async fn invalid_pairing_pin_fails_before_adb() {
        let mock = MockAdb::default();
        let raw_log = mock.raw_log();
        let state = state_with(mock);

        let result = pair_device_impl(&state, "192.168.42.71:43219", "12345a")
            .await
            .unwrap();

        assert!(!result.ok);
        assert_eq!(result.message, "PIN must be exactly 6 digits.");
        assert!(raw_log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn connect_text_does_not_override_a_target_that_is_not_ready() {
        for state in ["offline", ""] {
            let mock = MockAdb::default()
                .on_raw("connect", "connected to 192.168.42.71:5555")
                .on_raw("get-state", state);
            let result = connect_device_impl(&state_with(mock), "192.168.42.71:5555")
                .await
                .unwrap();
            assert!(!result.ok, "{state:?} must not be reported connected");
        }
    }

    #[tokio::test]
    async fn already_connected_requires_ready_state_and_probe_failures_are_visible() {
        let state = state_with(
            MockAdb::default()
                .on_raw("connect", "already connected to 192.168.42.71:5555")
                .on_raw("get-state", "device"),
        );
        assert!(
            connect_device_impl(&state, "192.168.42.71:5555")
                .await
                .unwrap()
                .ok
        );

        let state = state_with(
            MockAdb::default()
                .on_raw("connect", "already connected to 192.168.42.71:5555")
                .on_raw_err("get-state", "device unauthorized"),
        );
        let result = connect_device_impl(&state, "192.168.42.71:5555")
            .await
            .unwrap();
        assert!(result.ok);
        assert!(result.message.contains("approve this computer on the TV"));
    }

    #[tokio::test]
    async fn readiness_authorization_wait_retains_its_approval_instruction() {
        for response in [
            "unauthorized",
            "error: device unauthorized",
            "device is unauthorized",
        ] {
            let mock = MockAdb::default()
                .on_raw("connect", "already connected to 192.0.2.1:5555")
                .on_raw("get-state", response);
            let result = connect_device_impl(&state_with(mock), "192.0.2.1:5555")
                .await
                .unwrap();
            assert!(
                result.ok,
                "authorization must refresh the pending device row"
            );
            assert!(result.message.contains("approve this computer on the TV"));
        }
    }

    #[tokio::test]
    async fn nonzero_authentication_wait_still_refreshes_for_approval() {
        let mock =
            MockAdb::default().on_raw_err("connect", "failed to authenticate to 192.0.2.1:5555");
        let result = connect_device_impl(&state_with(mock), "192.0.2.1:5555")
            .await
            .unwrap();
        assert!(result.ok);
        assert!(result.message.contains("approve this computer on the TV"));
    }

    #[tokio::test]
    async fn explicit_authentication_wait_retains_its_approval_instruction() {
        let mock =
            MockAdb::default().on_raw("connect", "failed to authenticate to 192.168.42.71:5555");
        let calls = mock.raw_log();
        let result = connect_device_impl(&state_with(mock), "192.168.42.71:5555")
            .await
            .unwrap();
        assert!(result.ok);
        assert!(result.message.contains("approve this computer on the TV"));
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn explicit_connection_port_is_used_instead_of_the_pairing_port() {
        let mock = MockAdb::default()
            .on_raw(
                "connect 192.168.42.71:37123",
                "connected to 192.168.42.71:37123\n",
            )
            .on_raw("get-state", "device\n");
        let raw_log = mock.raw_log();
        let state = state_with(mock);

        let result = connect_device_impl(&state, "192.168.42.71:37123")
            .await
            .unwrap();

        assert!(result.ok);
        assert_eq!(result.message, "connected to 192.168.42.71:37123");
        assert_eq!(
            *raw_log.lock().unwrap(),
            vec![
                "connect 192.168.42.71:37123",
                "-s 192.168.42.71:37123 get-state"
            ]
        );
    }

    #[test]
    fn normalize_accepts_bare_ip() {
        assert_eq!(
            normalize_connect_address("192.168.42.71").unwrap(),
            "192.168.42.71:5555"
        );
    }

    #[test]
    fn normalize_accepts_ip_and_port() {
        assert_eq!(
            normalize_connect_address("10.0.0.1:5556").unwrap(),
            "10.0.0.1:5556"
        );
    }

    #[test]
    fn pairing_address_requires_the_tv_supplied_port() {
        assert_eq!(
            normalize_pairing_address("192.168.42.71").unwrap_err(),
            "pairing address must include the port shown on the TV"
        );
        assert_eq!(
            normalize_pairing_address("192.168.42.71:43219").unwrap(),
            "192.168.42.71:43219"
        );
    }

    #[test]
    fn normalize_trims_whitespace() {
        assert_eq!(
            normalize_connect_address("  192.168.1.1  ").unwrap(),
            "192.168.1.1:5555"
        );
    }

    #[test]
    fn normalize_rejects_empty() {
        assert!(normalize_connect_address("").is_err());
        assert!(normalize_connect_address("   ").is_err());
    }

    #[test]
    fn normalize_rejects_non_ipv4() {
        assert!(normalize_connect_address("foo.bar.baz").is_err());
        assert!(normalize_connect_address("192.168.1").is_err());
        assert!(normalize_connect_address("192.168.1.1.1").is_err());
        assert!(normalize_connect_address("999.999.999.999").is_err());
    }

    #[test]
    fn a_mac_address_gets_its_own_hint() {
        for mac in [
            "a4:5e:60:c1:22:9b",
            "A4-5E-60-C1-22-9B",
            "00:O4:4b:aa:bb:cc",
            " 00:04:4B:AA:BB:CC ",
        ] {
            let err = normalize_connect_address(mac).unwrap_err();
            assert!(err.contains("MAC (hardware) address"), "{mac}: {err}");
        }
        // The phone app sends the host with its port.
        for with_port in ["a4:5e:60:c1:22:9b:5555", "A4-5E-60-C1-22-9B:41541"] {
            let err = normalize_connect_address(with_port).unwrap_err();
            assert!(err.contains("MAC (hardware) address"), "{with_port}: {err}");
        }
        // Pairing checks for a MAC before asking for a port.
        let err = normalize_pairing_address("A4-5E-60-C1-22-9B").unwrap_err();
        assert!(err.contains("MAC (hardware) address"), "{err}");
        assert_eq!(
            normalize_pairing_address("192.168.1.8[37199]").unwrap(),
            "192.168.1.8:37199"
        );
        // Not MACs: wrong group count, mixed separators, non-hex letters.
        for other in ["a4:5e:60:c1:22", "a4:5e-60:c1:22:9b", "zz:5e:60:c1:22:9b"] {
            let err = normalize_connect_address(other).unwrap_err();
            assert!(!err.contains("MAC"), "{other}: {err}");
        }
    }

    #[test]
    fn harmless_typos_are_tidied() {
        for (typed, wanted) in [
            ("192.168.1.8.", "192.168.1.8:5555"),
            ("192.168.1.8..", "192.168.1.8:5555"),
            ("192.168.1.8.:5556", "192.168.1.8:5556"),
            ("192..168.1.8", "192.168.1.8:5555"),
            ("192.168..1.8:5556", "192.168.1.8:5556"),
            ("192.168.1.8[5555]", "192.168.1.8:5555"),
            ("192.168.1.8[41541]", "192.168.1.8:41541"),
            ("[fe80::1]:41541", "[fe80::1]:41541"),
        ] {
            assert_eq!(normalize_connect_address(typed).unwrap(), wanted, "{typed}");
        }
    }

    #[test]
    fn typos_that_change_the_address_are_still_rejected() {
        for bad in [
            // Collapsing would leave three or five octets.
            "192..168.1",
            "192.168..1.8.9",
            "192..168.1.300",
            ".",
            "192.168.1.8[]",
            "192.168.1.8[port]",
            "192.168.1.8[0]",
            "[5555]",
            "192.168.1.8[5555",
        ] {
            assert!(
                normalize_connect_address(bad).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[tokio::test]
    async fn disconnecting_a_tv_that_is_already_gone_succeeds() {
        for mock in [
            MockAdb::default()
                .on_raw_err("disconnect", "error: no such device '192.168.42.9:5555'"),
            MockAdb::default().on_raw("disconnect", "error: no such device '192.168.42.9:5555'"),
        ] {
            let state = state_with(mock);
            let r = disconnect_device_impl(&state, "192.168.42.9:5555")
                .await
                .unwrap();
            assert!(r.ok);
            assert_eq!(r.message, "Already disconnected.");
        }
        let state = state_with(MockAdb::default().on_raw_err("disconnect", "error: closed"));
        assert!(disconnect_device_impl(&state, "192.168.42.9:5555")
            .await
            .is_err());

        // A USB serial: adb quotes its own rewrite, so this is not "gone".
        let state = state_with(
            MockAdb::default().on_raw_err("disconnect", "error: no such device 'ABC123:5555'"),
        );
        let err = disconnect_device_impl(&state, "ABC123")
            .await
            .err()
            .expect("a real failure, not already gone");
        assert!(err.contains("no such device"), "{err}");
        let state = state_with(
            MockAdb::default().on_raw("disconnect", "error: no such device 'ABC123:5555'"),
        );
        let r = disconnect_device_impl(&state, "ABC123").await.unwrap();
        assert_ne!(r.message, "Already disconnected.");
    }

    #[test]
    fn normalize_rejects_bad_port() {
        assert!(normalize_connect_address("192.168.1.1:0").is_err());
        assert!(normalize_connect_address("192.168.1.1:abc").is_err());
        assert!(normalize_connect_address("192.168.1.1:99999").is_err());
    }

    #[test]
    fn device_name_quoting_and_validation() {
        assert_eq!(
            quote_device_name("Living Room Shield").unwrap(),
            "'Living Room Shield'"
        );
        assert_eq!(quote_device_name("Bryan's TV").unwrap(), r"'Bryan'\''s TV'");
        // Trims before quoting.
        assert_eq!(quote_device_name("  Den  ").unwrap(), "'Den'");
        assert!(quote_device_name("").is_err());
        assert!(quote_device_name("   ").is_err());
        assert!(quote_device_name("naïve name").is_err());
        assert!(quote_device_name(&"x".repeat(65)).is_err());
    }

    const PIXEL_MDNS: &str = "adb-58040DLCH005YV-jBeCEe._adb-tls-connect._tcp";
    const PIXEL_IP: &str = "192.168.42.211:46545";

    fn mdns_pixel(port: u16) -> String {
        format!(
            "List of discovered mdns services\n\
             adb-58040DLCH005YV-jBeCEe\t_adb-tls-connect._tcp\t192.168.42.211:{port}\n\
             adb-58040DLCH005YV-A1b2C3\t_adb-tls-pairing._tcp\t192.168.42.211:45439\n\
             adb-0323716101827\t_adb._tcp\t192.168.42.71:5555\n"
        )
    }

    #[tokio::test]
    async fn forget_drops_every_transport_of_the_same_hardware() {
        // adb holds the device under its mDNS name *and* under ip:port. The
        // row shows ip:port, so disconnecting only that would leave the mDNS
        // transport behind and the row would stay.
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                &format!(
                    "List of devices attached\n{PIXEL_IP}\tdevice\n{PIXEL_MDNS}\tdevice\n\
                     192.168.42.71:5555\tdevice\n192.168.42.143:5555\tunauthorized\n"
                ),
            )
            .on_raw("disconnect", "disconnected")
            .on_raw("mdns services", "List of discovered mdns services\n")
            .on_shell_for(PIXEL_IP, "ro.serialno", "58040DLCH005YV\n")
            .on_shell_for(PIXEL_MDNS, "ro.serialno", "58040DLCH005YV\n")
            .on_shell_for("192.168.42.71:5555", "ro.serialno", "0323716101827\n");
        let log = mock.raw_log();
        let state = state_with(mock);

        let r = forget_device_impl(&state, PIXEL_IP).await.unwrap();

        assert!(r.ok, "{r:?}");
        assert_eq!(
            r.disconnected,
            vec![PIXEL_IP.to_string(), PIXEL_MDNS.to_string()]
        );
        assert!(!r.still_advertised);
        let log = log.lock().unwrap();
        let disconnects: Vec<&String> =
            log.iter().filter(|c| c.starts_with("disconnect")).collect();
        assert_eq!(
            disconnects,
            vec![
                &format!("disconnect {PIXEL_IP}"),
                &format!("disconnect {PIXEL_MDNS}")
            ],
            "the Shield and the unauthorized box must be left alone"
        );
    }

    #[tokio::test]
    async fn forget_never_matches_an_alias_on_address_or_missing_id() {
        // Same host, different port, and an id that reads "unknown": that is
        // no evidence, so only the requested transport is dropped.
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n192.168.42.211:46545\tdevice\n192.168.42.211:5555\tdevice\n",
            )
            .on_raw("disconnect", "disconnected")
            .on_shell_for("192.168.42.211:46545", "ro.serialno", "unknown\n")
            .on_shell_for("192.168.42.211:5555", "ro.serialno", "unknown\n");
        let state = state_with(mock);

        let r = forget_device_impl(&state, "192.168.42.211:46545")
            .await
            .unwrap();

        assert_eq!(r.disconnected, vec!["192.168.42.211:46545".to_string()]);
    }

    #[tokio::test]
    async fn forget_says_plainly_when_adb_will_reattach_it() {
        // Observed on the Pixel: adb's mDNS auto-connect re-attached it about
        // 9 s after `adb disconnect`, because Wireless debugging was still on.
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                &format!("List of devices attached\n{PIXEL_MDNS}\tdevice\n"),
            )
            .on_raw("disconnect", "disconnected")
            .on_raw("mdns services", &mdns_pixel(46545))
            .on_shell_for(PIXEL_MDNS, "ro.serialno", "58040DLCH005YV\n");
        let state = state_with(mock);

        let r = forget_device_impl(&state, PIXEL_MDNS).await.unwrap();

        assert!(r.ok);
        assert!(r.still_advertised);
        assert_eq!(r.message, READVERTISE_MESSAGE);
        assert!(r.message.contains("turn off Wireless debugging"));
    }

    #[tokio::test]
    async fn reprompt_redials_only_the_one_unauthorized_tv() {
        let mock = MockAdb::default()
            .on_raw_seq(
                "devices",
                &[
                    Ok(
                        "List of devices attached\n192.168.42.143:5555\tunauthorized\n\
                        192.168.42.196:5555\tunauthorized\n",
                    ),
                    Ok(
                        "List of devices attached\n192.168.42.143:5555\tunauthorized\n\
                        192.168.42.196:5555\tunauthorized\n",
                    ),
                ],
            )
            .on_raw("disconnect", "disconnected 192.168.42.143:5555")
            .on_raw("connect", "failed to authenticate to 192.168.42.143:5555");
        let log = mock.raw_log();
        let state = state_with(mock);

        let r = reprompt_device_impl(&state, "192.168.42.143:5555")
            .await
            .unwrap();

        assert!(r.ok, "{r:?}");
        assert_eq!(r.status, "unauthorized");
        let log = log.lock().unwrap();
        let dials: Vec<&String> = log.iter().filter(|c| c.contains("connect")).collect();
        assert_eq!(
            dials,
            vec![
                "disconnect 192.168.42.143:5555",
                "connect 192.168.42.143:5555"
            ],
            "the other unauthorized TV must not be redialled"
        );
    }

    #[tokio::test]
    async fn reprompt_leaves_an_authorized_device_alone() {
        let mock = MockAdb::default().on_raw(
            "devices",
            "List of devices attached\n192.168.42.71:5555\tdevice\n",
        );
        let log = mock.raw_log();
        let state = state_with(mock);

        let r = reprompt_device_impl(&state, "192.168.42.71:5555")
            .await
            .unwrap();

        assert!(r.ok);
        assert_eq!(r.status, "device");
        assert!(log.lock().unwrap().iter().all(|c| !c.contains("connect")));
    }

    #[tokio::test]
    async fn reprompt_does_not_dial_an_mdns_key() {
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                &format!("List of devices attached\n{PIXEL_MDNS}\tunauthorized\n"),
            )
            .on_raw("disconnect", "disconnected");
        let log = mock.raw_log();
        let state = state_with(mock);

        let r = reprompt_device_impl(&state, PIXEL_MDNS).await.unwrap();

        assert!(r.ok);
        let log = log.lock().unwrap();
        assert!(log.contains(&format!("disconnect {PIXEL_MDNS}")));
        assert!(
            !log.iter().any(|c| c.starts_with("connect")),
            "an mDNS name is not dialable; adb re-attaches it: {log:?}"
        );
    }

    #[tokio::test]
    async fn reprompt_reports_a_device_that_is_gone() {
        let mock = MockAdb::default().on_raw("devices", "List of devices attached\n");
        let state = state_with(mock);

        let r = reprompt_device_impl(&state, "192.168.42.9:5555")
            .await
            .unwrap();

        assert!(!r.ok);
        assert_eq!(r.status, "none");
    }

    #[tokio::test]
    async fn forget_reports_a_disconnect_adb_refused() {
        let mock = MockAdb::default()
            .on_raw(
                "devices",
                "List of devices attached\n192.168.42.9:5555\toffline\n",
            )
            .on_raw("disconnect", "error: no such device '192.168.42.9:5555'");
        let state = state_with(mock);

        let r = forget_device_impl(&state, "192.168.42.9:5555")
            .await
            .unwrap();

        assert!(!r.ok);
        assert!(r.disconnected.is_empty());
        assert!(r.message.contains("no such device"), "{}", r.message);
    }

    fn svc(instance: &str, service: &str, host: &str, port: u16) -> MdnsService {
        MdnsService {
            instance: instance.into(),
            service: service.into(),
            host: host.into(),
            port,
        }
    }

    // The real platform-tools 37 pair from adb/parse.rs: one TV, two services,
    // different random suffixes, the same embedded serial.
    const PIXEL_PAIR: &str = "adb-58040DLCH005YV-A1b2C3";
    const PIXEL: &str = "adb-58040DLCH005YV-jBeCEe";

    #[test]
    fn probe_waits_until_the_connect_service_appears() {
        // Only the pairing service: the dialog is still open on the phone.
        let services = vec![svc(
            PIXEL_PAIR,
            crate::adb::MDNS_SERVICE_PAIRING,
            "192.168.42.211",
            45439,
        )];
        assert_eq!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &services, &[]),
            PairedConnectProbe::Waiting
        );
    }

    #[test]
    fn probe_matches_the_connect_service_by_its_embedded_serial() {
        // #128: the instances differ in suffix, so exact equality would never
        // auto-connect. The serial between them is the identity.
        let services = parse_mdns_services(&mdns_pixel(46545));
        assert_eq!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &services, &[]),
            PairedConnectProbe::Endpoint {
                address: PIXEL_IP.to_string()
            }
        );
        let same_port = vec![svc(PIXEL, MDNS_SERVICE_CONNECT, "192.168.42.211", 45439)];
        assert_eq!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &same_port, &[]),
            PairedConnectProbe::Waiting,
            "never the pairing port"
        );
    }

    #[test]
    fn probe_never_takes_another_device_on_the_same_address() {
        // A device that held this DHCP address earlier can still be in adb's
        // mDNS view before the new one advertises. Same IP, different serial.
        let services = vec![svc(
            "adb-OLDTV0001-xyz",
            MDNS_SERVICE_CONNECT,
            "192.168.42.211",
            40111,
        )];
        assert_eq!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &services, &[]),
            PairedConnectProbe::Waiting
        );
    }

    #[test]
    fn probe_picks_the_paired_serial_when_two_connect_services_share_an_ip() {
        let services = vec![
            svc(
                "adb-OLDTV0001-xyz",
                MDNS_SERVICE_CONNECT,
                "192.168.42.211",
                40111,
            ),
            svc(PIXEL, MDNS_SERVICE_CONNECT, "192.168.42.211", 46545),
        ];
        assert_eq!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &services, &[]),
            PairedConnectProbe::Endpoint {
                address: PIXEL_IP.to_string()
            }
        );
    }

    #[test]
    fn probe_with_a_malformed_pairing_instance_claims_nothing() {
        let services = parse_mdns_services(&mdns_pixel(46545));
        for bad in [
            "adb-unknown-A1b2C3",
            "adb--A1b2C3",
            "Living Room TV",
            "adb-58040DLCH005YV",
        ] {
            assert_eq!(
                paired_connect_probe("192.168.42.211:45439", bad, &services, &[]),
                PairedConnectProbe::Unidentified,
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn an_attached_transport_is_accepted_only_when_its_serial_matches() {
        let mock = MockAdb::default()
            .on_raw("mdns services", &mdns_pixel(46545))
            .on_raw(
                "devices",
                &format!("List of devices attached\n{PIXEL_MDNS}\tdevice\n"),
            )
            .on_shell_for(PIXEL_MDNS, "ro.serialno", "58040DLCH005YV\n");
        let state = state_with(mock);
        assert_eq!(
            probe_paired_connect_impl(&state, "192.168.42.211:45439", Some(PIXEL_PAIR))
                .await
                .unwrap(),
            PairedConnectProbe::Attached {
                serial: PIXEL_MDNS.to_string()
            }
        );
    }

    #[tokio::test]
    async fn a_stale_advertisement_pointing_at_another_attached_device_is_refused() {
        // #128: the advertised endpoint names a transport adb holds,
        // but that transport is a different device. Its key must not be
        // enough to call it the one just paired.
        let mock = MockAdb::default()
            .on_raw("mdns services", &mdns_pixel(46545))
            .on_raw(
                "devices",
                &format!("List of devices attached\n{PIXEL_IP}\tdevice\n"),
            )
            .on_shell_for(PIXEL_IP, "ro.serialno", "OLDTV0001\n");
        let state = state_with(mock);
        let probe = probe_paired_connect_impl(&state, "192.168.42.211:45439", Some(PIXEL_PAIR))
            .await
            .unwrap();
        assert!(
            matches!(probe, PairedConnectProbe::NotThePairedDevice { .. }),
            "{probe:?}"
        );
    }

    #[tokio::test]
    async fn probe_without_an_instance_claims_nothing() {
        let mock = MockAdb::default().on_raw("mdns services", &mdns_pixel(46545));
        let log = mock.raw_log();
        let state = state_with(mock);
        assert_eq!(
            probe_paired_connect_impl(&state, "192.168.42.211:45439", None)
                .await
                .unwrap(),
            PairedConnectProbe::Unidentified
        );
        assert!(
            log.lock().unwrap().is_empty(),
            "nothing to look up without an identity"
        );
    }

    #[test]
    fn pairing_instance_is_the_service_on_that_exact_pairing_port() {
        let services = vec![
            svc(
                "adb-OLDTV0001-xyz",
                MDNS_SERVICE_CONNECT,
                "192.168.42.211",
                40111,
            ),
            svc(
                "adb-OLDTV0001-xyz",
                crate::adb::MDNS_SERVICE_PAIRING,
                "192.168.42.211",
                39000,
            ),
            svc(
                PIXEL_PAIR,
                crate::adb::MDNS_SERVICE_PAIRING,
                "192.168.42.211",
                45439,
            ),
        ];
        assert_eq!(
            pairing_instance("192.168.42.211:45439", &services).as_deref(),
            Some(PIXEL_PAIR)
        );
        assert_eq!(pairing_instance("192.168.42.211:45440", &services), None);
        assert_eq!(
            pairing_instance("adb-V6SER-p1._adb-tls-pairing._tcp:37000", &[]).as_deref(),
            Some("adb-V6SER-p1")
        );
    }

    #[test]
    fn probe_reports_a_transport_adb_already_attached() {
        let services = parse_mdns_services(&mdns_pixel(46545));
        assert_eq!(
            paired_connect_probe(
                "192.168.42.211:45439",
                PIXEL_PAIR,
                &services,
                &[PIXEL_MDNS.to_string()]
            ),
            PairedConnectProbe::Attached {
                serial: PIXEL_MDNS.to_string()
            }
        );
    }

    #[test]
    fn probe_does_not_guess_between_two_connect_ports() {
        let services = vec![
            svc(PIXEL, MDNS_SERVICE_CONNECT, "192.168.42.211", 40001),
            svc(PIXEL, MDNS_SERVICE_CONNECT, "fe80::1", 40002),
        ];
        assert!(matches!(
            paired_connect_probe("192.168.42.211:45439", PIXEL_PAIR, &services, &[]),
            PairedConnectProbe::Ambiguous { addresses } if addresses.len() == 2
        ));
    }

    #[test]
    fn probe_brackets_an_ipv6_connect_endpoint_and_sees_it_attached() {
        let services = vec![svc("adb-V6SER-c2", MDNS_SERVICE_CONNECT, "fe80::1", 41541)];
        assert_eq!(
            paired_connect_probe("[fe80::1]:37000", "adb-V6SER-p1", &services, &[]),
            PairedConnectProbe::Endpoint {
                address: "[fe80::1]:41541".to_string()
            }
        );
        assert_eq!(
            paired_connect_probe(
                "[fe80::1]:37000",
                "adb-V6SER-p1",
                &services,
                &["[fe80::1]:41541".to_string()]
            ),
            PairedConnectProbe::Attached {
                serial: "[fe80::1]:41541".to_string()
            }
        );
    }

    #[test]
    fn a_bracketed_ipv6_transport_still_counts_as_advertised() {
        // #128: adb keys the transport `[fe80::1]:41541`, the advertisement
        // is printed bare. Compared raw, Forget would stay silent.
        let services = parse_mdns_services(
            "List of discovered mdns services\n\
             adb-V6SER-c2\t_adb-tls-connect._tcp\tfe80::1:41541\n",
        );
        assert!(still_advertised(
            &services,
            &["[fe80::1]:41541".to_string()]
        ));
    }

    #[tokio::test]
    async fn connect_paired_keeps_the_device_whose_serial_matches() {
        let mock = MockAdb::default()
            .on_raw("connect", &format!("connected to {PIXEL_IP}"))
            .on_raw("get-state", "device")
            .on_shell_for(PIXEL_IP, "ro.serialno", "58040DLCH005YV\n");
        let log = mock.raw_log();
        let state = state_with(mock);
        let r = connect_paired_impl(&state, PIXEL_IP, PIXEL_PAIR)
            .await
            .unwrap();
        assert!(r.ok, "{}", r.message);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .all(|c| !c.starts_with("disconnect")));
    }

    #[tokio::test]
    async fn connect_paired_drops_a_different_device() {
        let mock = MockAdb::default()
            .on_raw("disconnect", "disconnected")
            .on_raw("connect", &format!("connected to {PIXEL_IP}"))
            .on_raw("get-state", "device")
            .on_shell_for(PIXEL_IP, "ro.serialno", "OLDTV0001\n");
        let log = mock.raw_log();
        let state = state_with(mock);
        let r = connect_paired_impl(&state, PIXEL_IP, PIXEL_PAIR)
            .await
            .unwrap();
        assert!(!r.ok);
        assert!(r.not_the_paired_device);
        assert!(r.message.contains("different device"), "{}", r.message);
        assert!(log
            .lock()
            .unwrap()
            .contains(&format!("disconnect {PIXEL_IP}")));
    }

    #[tokio::test]
    async fn connect_paired_refuses_without_a_parseable_serial() {
        let mock = MockAdb::default();
        let log = mock.raw_log();
        let state = state_with(mock);
        let r = connect_paired_impl(&state, PIXEL_IP, "Living Room TV")
            .await
            .unwrap();
        assert!(!r.ok);
        assert!(log.lock().unwrap().is_empty(), "nothing dialled");
    }
}
