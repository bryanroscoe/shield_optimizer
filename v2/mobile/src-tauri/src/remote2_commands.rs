//! Tauri IPC commands for Android TV Remote Protocol v2 and ADB loopback linking.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::str::FromStr as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use atv_optimizer_core::adb::{AdbDriver, AdbError};
use atv_optimizer_core::commands::devices::verified_hardware_id;
use atv_optimizer_core::commands::AppState;
use atv_optimizer_core::engine::remote_keys::keycode_for;
use atv_optimizer_core::engine::remote_links::{app_link_for_package, validate_app_link};
use atv_optimizer_core::engine::telemetry::TelemetryAction;
use atv_optimizer_core::telemetry::Telemetry;
use atv_remote2::{
    probe, probe_blocking, DeviceInfo, Error as R2Error, Fingerprint, KeyDirection, PairingCode,
    PairingSession, RemoteSession, Stage, Timeouts,
};
use tauri::{AppHandle, State};
use tauri_plugin_atv_adb::{AdbExt, LaunchTarget};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::remote2_manager::{
    codes, map_remote2_error, remote2_err, PendingPairing, Remote2AdbLink, Remote2ConnectResult,
    Remote2DiscoveredTv, Remote2Discovery, Remote2Identity, Remote2LinkResult, Remote2Manager,
    Remote2PairStart, Remote2SavedTv, Remote2SendResult, Remote2Status,
};

const DEFAULT_DISCOVER_MS: u64 = 2_000;
const REDISCOVER_MS: u64 = 1_500;
const PROBE_TIMEOUT: Duration = Duration::from_millis(1_200);
const PROBE_BUDGET: Duration = Duration::from_millis(2_500);
const MAX_CONCURRENT_PROBES: usize = 4;

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn record_telemetry(telemetry: &Telemetry, ok: bool, code: &str) {
    if telemetry.is_active() {
        telemetry.record_action(TelemetryAction::Other, None, ok, Some(code), None);
    }
}

fn connect_ms_bucket(elapsed: Duration) -> &'static str {
    let ms = elapsed.as_millis();
    if ms < 200 {
        "fast"
    } else if ms < 1_000 {
        "med"
    } else {
        "slow"
    }
}

async fn probe_candidates(
    hosts: Vec<(Option<String>, String, u16)>,
    id: Arc<atv_remote2::ClientIdentity>,
) -> Vec<(Option<String>, String, u16, Option<atv_remote2::ServerKey>)> {
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_PROBES));
    let mut set = JoinSet::new();
    for (idx, (name, host, port)) in hosts.into_iter().take(16).enumerate() {
        let sem = sem.clone();
        let id = id.clone();
        set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let key = probe(&host, port, id, PROBE_TIMEOUT).await.ok();
            (idx, name, host, port, key)
        });
    }

    let mut collected = Vec::new();
    let deadline = tokio::time::sleep(PROBE_BUDGET);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            joined = set.join_next() => {
                match joined {
                    Some(Ok(item)) => collected.push(item),
                    Some(Err(_)) => {}
                    None => break,
                }
            }
        }
    }
    set.abort_all();
    collected.sort_by_key(|(idx, ..)| *idx);
    collected
        .into_iter()
        .map(|(_, name, host, port, key)| (name, host, port, key))
        .collect()
}

#[tauri::command]
pub async fn remote2_discover(
    app: AppHandle,
    manager: State<'_, Remote2Manager>,
    timeout_ms: Option<u64>,
) -> Result<Remote2Discovery, String> {
    let timeout = timeout_ms.unwrap_or(DEFAULT_DISCOVER_MS);
    let raw = tokio::task::spawn_blocking(move || app.adb().discover_remote(timeout))
        .await
        .map_err(|e| remote2_err(codes::LOST, &format!("Discovery task failed: {e}")))?;

    let entries = match raw {
        Ok(list) => list,
        Err(e) => {
            return Ok(Remote2Discovery {
                tvs: Vec::new(),
                error: Some(remote2_err(codes::UNREACHABLE, &e.to_string())),
            });
        }
    };

    if entries.is_empty() {
        return Ok(Remote2Discovery {
            tvs: Vec::new(),
            error: None,
        });
    }

    let identity = manager.identity().await?;
    let saved = manager.list_saved().await;

    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for entry in entries {
        if seen.insert((entry.host.clone(), entry.port)) {
            unique.push((Some(entry.name), entry.host, entry.port));
        }
    }

    let probed = probe_candidates(unique, identity).await;
    let tvs = probed
        .into_iter()
        .map(|(name, host, port, key)| {
            let (identity, saved_id) = match key {
                Some(sk) => {
                    let fp_id = sk.fingerprint.id();
                    let saved_match = saved.iter().find(|s| s.id == fp_id).map(|s| s.id.clone());
                    (Some(Remote2Identity::from(&sk.fingerprint)), saved_match)
                }
                None => (None, None),
            };
            Remote2DiscoveredTv {
                advertised_name: name,
                host,
                port,
                identity,
                saved_id,
            }
        })
        .collect();

    Ok(Remote2Discovery { tvs, error: None })
}

#[tauri::command]
pub async fn remote2_list_saved(
    manager: State<'_, Remote2Manager>,
) -> Result<Vec<Remote2SavedTv>, String> {
    Ok(manager.list_saved().await)
}

#[tauri::command]
pub async fn remote2_pair_start(
    app_state: State<'_, AppState>,
    manager: State<'_, Remote2Manager>,
    host: String,
    port: Option<u16>,
    advertised_name: Option<String>,
) -> Result<Remote2PairStart, String> {
    let clean_host = host.trim().to_string();
    if clean_host.is_empty() {
        return Err(remote2_err(
            codes::UNREACHABLE,
            "Enter the TV's IP address first.",
        ));
    }
    let pair_port = port.unwrap_or(6467);
    let identity = manager.identity().await?;
    let (seq, pairing_id) = manager.begin_pairing().await;

    let (session, server_key) = match PairingSession::start(
        &clean_host,
        pair_port,
        identity,
        "ATV Optimizer",
        Timeouts::default(),
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            let (code, msg) = map_remote2_error(&e);
            record_telemetry(
                &app_state.telemetry,
                false,
                &format!("remote2_pair_{}", code.to_ascii_lowercase()),
            );
            return Err(remote2_err(code, &msg));
        }
    };

    let fp_id = server_key.fingerprint.id();
    let already_saved = manager.get_saved(&fp_id).await.is_some();
    let ident = Remote2Identity::from(&server_key.fingerprint);

    if !manager
        .install_pairing(
            seq,
            pairing_id.clone(),
            PendingPairing {
                seq,
                host: clean_host,
                pairing_port: pair_port,
                advertised_name,
                session,
                started_at: Instant::now(),
            },
        )
        .await
    {
        return Err(remote2_err(
            codes::STALE,
            "A newer pairing request already started.",
        ));
    }

    Ok(Remote2PairStart {
        pairing_id,
        identity: ident,
        already_saved,
    })
}

#[tauri::command]
pub async fn remote2_pair_finish(
    app_state: State<'_, AppState>,
    manager: State<'_, Remote2Manager>,
    pairing_id: String,
    code: String,
    name: Option<String>,
) -> Result<Remote2SavedTv, String> {
    let parsed_code = PairingCode::from_str(&code).map_err(|_| {
        remote2_err(
            codes::BAD_CODE,
            "Enter all 6 hexadecimal characters from the TV.",
        )
    })?;

    let mut pending = manager.take_pairing(&pairing_id).await?;
    match pending.session.finish_ref(&parsed_code).await {
        Ok(server_key) => {
            let chosen_name = name
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .or(pending.advertised_name);
            // Control runs on 6466 even though pairing used 6467 (pending.pairing_port - 1 or 6466).
            let control_port = if pending.pairing_port == 6467 {
                6466
            } else {
                pending.pairing_port.saturating_sub(1).max(1)
            };
            let saved = manager.store().lock().await.upsert_paired(
                &server_key,
                &pending.host,
                control_port,
                chosen_name,
                now_iso(),
            )?;
            record_telemetry(&app_state.telemetry, true, "remote2_pair_ok");
            Ok(saved)
        }
        Err(R2Error::BadCode) => {
            manager.put_back_pairing_if_empty(pairing_id, pending).await;
            record_telemetry(&app_state.telemetry, false, "remote2_pair_bad_code");
            Err(remote2_err(
                codes::BAD_CODE,
                "That doesn't match the code on the TV.",
            ))
        }
        Err(e) => {
            let (err_code, msg) = map_remote2_error(&e);
            record_telemetry(
                &app_state.telemetry,
                false,
                &format!("remote2_pair_{}", err_code.to_ascii_lowercase()),
            );
            Err(remote2_err(err_code, &msg))
        }
    }
}

#[tauri::command]
pub async fn remote2_pair_cancel(
    manager: State<'_, Remote2Manager>,
    pairing_id: String,
) -> Result<(), String> {
    manager.remove_pairing(&pairing_id).await;
    Ok(())
}

#[tauri::command]
pub async fn remote2_connect(
    app: AppHandle,
    app_state: State<'_, AppState>,
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    generation: u64,
    host_hint: Option<String>,
) -> Result<Remote2ConnectResult, String> {
    let started = Instant::now();
    let Some(saved_tv) = manager.get_saved(&tv_id).await else {
        let msg = remote2_err(codes::NOT_PAIRED, "That saved remote TV was removed.");
        return Ok(Remote2ConnectResult {
            ok: false,
            code: Some(codes::NOT_PAIRED.to_string()),
            message: msg,
            tv: None,
        });
    };

    let Some(pin) = Fingerprint::parse_id(&tv_id) else {
        let msg = remote2_err(codes::NOT_PAIRED, "Invalid saved remote TV identifier.");
        return Ok(Remote2ConnectResult {
            ok: false,
            code: Some(codes::NOT_PAIRED.to_string()),
            message: msg,
            tv: Some(saved_tv),
        });
    };

    if let Err(msg) = manager.set_connecting(&tv_id, generation).await {
        return Ok(Remote2ConnectResult {
            ok: false,
            code: Some(codes::STALE.to_string()),
            message: msg,
            tv: Some(saved_tv),
        });
    }

    let identity = manager.identity().await?;
    let mut connected_host = host_hint
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| saved_tv.last_host.clone());
    let mut connected_port = saved_tv.last_port;

    let mut attempt = RemoteSession::connect(
        &connected_host,
        connected_port,
        identity.clone(),
        pin,
        DeviceInfo::default(),
        Timeouts::default(),
    )
    .await;

    if matches!(
        attempt,
        Err(R2Error::Unreachable) | Err(R2Error::Timeout(Stage::Connect))
    ) {
        let rediscover_handle = app.clone();
        if let Ok(Ok(candidates)) = tokio::task::spawn_blocking(move || {
            rediscover_handle.adb().discover_remote(REDISCOVER_MS)
        })
        .await
        {
            let probe_list = candidates
                .into_iter()
                .map(|d| (Some(d.name), d.host, d.port))
                .collect();
            let probed = probe_candidates(probe_list, identity.clone()).await;
            if let Some((_, matched_host, matched_port, _)) = probed
                .into_iter()
                .find(|(_, _, _, key)| key.as_ref().is_some_and(|sk| sk.fingerprint == pin))
            {
                connected_host = matched_host;
                connected_port = matched_port;
                attempt = RemoteSession::connect(
                    &connected_host,
                    connected_port,
                    identity,
                    pin,
                    DeviceInfo::default(),
                    Timeouts::default(),
                )
                .await;
            }
        }
    }

    match attempt {
        Ok(session) => {
            let tv_info = session.state().borrow().device.clone();
            if let Err(stale_msg) = manager
                .install_live_session(Some(app), tv_id.clone(), generation, session)
                .await
            {
                return Ok(Remote2ConnectResult {
                    ok: false,
                    code: Some(codes::STALE.to_string()),
                    message: stale_msg,
                    tv: Some(saved_tv),
                });
            }
            let updated = manager
                .store()
                .lock()
                .await
                .update_connection(
                    &tv_id,
                    &connected_host,
                    connected_port,
                    tv_info.as_ref().and_then(|d| d.model.clone()),
                    tv_info.as_ref().and_then(|d| d.vendor.clone()),
                    now_iso(),
                )?
                .unwrap_or(saved_tv);
            let bucket = connect_ms_bucket(started.elapsed());
            record_telemetry(
                &app_state.telemetry,
                true,
                &format!("remote2_connect_ok_{bucket}"),
            );
            Ok(Remote2ConnectResult {
                ok: true,
                code: None,
                message: format!("Connected to {}.", updated.name),
                tv: Some(updated),
            })
        }
        Err(e) => {
            let (err_code, msg) = map_remote2_error(&e);
            let full = remote2_err(err_code, &msg);
            manager
                .mark_connect_failed(Some(app), &tv_id, generation, full.clone())
                .await;
            record_telemetry(
                &app_state.telemetry,
                false,
                &format!("remote2_connect_{}", err_code.to_ascii_lowercase()),
            );
            Ok(Remote2ConnectResult {
                ok: false,
                code: Some(err_code.to_string()),
                message: full,
                tv: Some(saved_tv),
            })
        }
    }
}

#[tauri::command]
pub async fn remote2_disconnect(
    manager: State<'_, Remote2Manager>,
    generation: u64,
) -> Result<(), String> {
    manager.disconnect(generation).await;
    Ok(())
}

#[tauri::command]
pub async fn remote2_status(manager: State<'_, Remote2Manager>) -> Result<Remote2Status, String> {
    Ok(manager.status().await)
}

#[tauri::command]
pub async fn remote2_send_key(
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    generation: u64,
    key: String,
    action: String,
) -> Result<Remote2SendResult, String> {
    let Some(keycode) = keycode_for(&key) else {
        return Ok(Remote2SendResult {
            ok: false,
            message: remote2_err(codes::UNSUPPORTED_TV, "Unsupported remote key."),
            transport: "remote2",
            delivered: "not-sent",
        });
    };
    let dir = match action.as_str() {
        "short" => KeyDirection::Short,
        "down" => KeyDirection::Down,
        "up" => KeyDirection::Up,
        _ => {
            return Ok(Remote2SendResult {
                ok: false,
                message: remote2_err(codes::NOT_READY, "Unsupported key action."),
                transport: "remote2",
                delivered: "not-sent",
            });
        }
    };

    let session = match manager.active_session(&tv_id, generation).await {
        Ok(s) => s,
        Err(msg) => {
            return Ok(Remote2SendResult {
                ok: false,
                message: msg,
                transport: "remote2",
                delivered: "not-sent",
            });
        }
    };

    match session.key(keycode, dir).await {
        Ok(()) => Ok(Remote2SendResult {
            ok: true,
            message: "Sent.".to_string(),
            transport: "remote2",
            delivered: "written",
        }),
        Err(e) => {
            let (err_code, msg) = map_remote2_error(&e);
            let delivered = if matches!(e, R2Error::NotReady | R2Error::InvalidInput(_)) {
                "not-sent"
            } else {
                "unknown"
            };
            Ok(Remote2SendResult {
                ok: false,
                message: remote2_err(err_code, &msg),
                transport: "remote2",
                delivered,
            })
        }
    }
}

#[tauri::command]
pub async fn remote2_send_text(
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    generation: u64,
    text: String,
) -> Result<Remote2SendResult, String> {
    let session = match manager.active_session(&tv_id, generation).await {
        Ok(s) => s,
        Err(msg) => {
            return Ok(Remote2SendResult {
                ok: false,
                message: msg,
                transport: "remote2",
                delivered: "not-sent",
            });
        }
    };

    match session.text(&text).await {
        Ok(()) => Ok(Remote2SendResult {
            ok: true,
            message: "Sent text.".to_string(),
            transport: "remote2",
            delivered: "written",
        }),
        Err(e) => {
            let (err_code, msg) = map_remote2_error(&e);
            let delivered = if matches!(
                e,
                R2Error::NotReady | R2Error::NoTextField | R2Error::InvalidInput(_)
            ) {
                "not-sent"
            } else {
                "unknown"
            };
            Ok(Remote2SendResult {
                ok: false,
                message: remote2_err(err_code, &msg),
                transport: "remote2",
                delivered,
            })
        }
    }
}

#[tauri::command]
pub async fn remote2_launch_app(
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    generation: u64,
    package: String,
) -> Result<Remote2SendResult, String> {
    let Some(link) = app_link_for_package(package.trim()) else {
        return Ok(Remote2SendResult {
            ok: false,
            message: remote2_err(codes::NOT_READY, "That isn't a valid Android package id."),
            transport: "remote2",
            delivered: "not-sent",
        });
    };
    if let Err(reason) = validate_app_link(&link) {
        return Ok(Remote2SendResult {
            ok: false,
            message: remote2_err(codes::NOT_READY, reason),
            transport: "remote2",
            delivered: "not-sent",
        });
    }

    let session = match manager.active_session(&tv_id, generation).await {
        Ok(s) => s,
        Err(msg) => {
            return Ok(Remote2SendResult {
                ok: false,
                message: msg,
                transport: "remote2",
                delivered: "not-sent",
            });
        }
    };

    match session.app_link(&link).await {
        Ok(()) => Ok(Remote2SendResult {
            ok: true,
            message: format!("Requested open for {}.", package.trim()),
            transport: "remote2",
            delivered: "written",
        }),
        Err(e) => {
            let (err_code, msg) = map_remote2_error(&e);
            let delivered = if matches!(e, R2Error::NotReady | R2Error::InvalidInput(_)) {
                "not-sent"
            } else {
                "unknown"
            };
            Ok(Remote2SendResult {
                ok: false,
                message: remote2_err(err_code, &msg),
                transport: "remote2",
                delivered,
            })
        }
    }
}

#[tauri::command]
pub async fn remote2_rename(
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    name: String,
) -> Result<Remote2SavedTv, String> {
    manager.store().lock().await.rename(&tv_id, &name)
}

#[tauri::command]
pub async fn remote2_forget(
    manager: State<'_, Remote2Manager>,
    tv_id: String,
) -> Result<(), String> {
    let status = manager.status().await;
    if status.tv_id.as_deref() == Some(tv_id.as_str()) {
        manager.disconnect(status.generation).await;
    }
    manager.store().lock().await.forget(&tv_id)
}

fn lan_tcp_6466_service(serial: &str) -> Option<String> {
    let addr = SocketAddr::from_str(serial.trim()).ok()?;
    Some(format!("tcp:6466:{}", addr.ip()))
}

pub(crate) async fn verify_adb_link_inner(
    adb: &dyn AdbDriver,
    manager: &Remote2Manager,
    tv_id: &str,
    serial: &str,
) -> Result<Remote2LinkResult, String> {
    let Some(saved_tv) = manager.get_saved(tv_id).await else {
        return Err(remote2_err(
            codes::NOT_PAIRED,
            "That saved remote TV was removed.",
        ));
    };

    let binding = match adb.device_binding(serial).await {
        Ok(b) => b,
        Err(AdbError::Unsupported { .. }) => {
            return Ok(Remote2LinkResult {
                linked: false,
                reason: "unsupported",
                tv: Some(saved_tv),
            });
        }
        Err(_) => {
            return Ok(Remote2LinkResult {
                linked: false,
                reason: "adb-unavailable",
                tv: Some(saved_tv),
            });
        }
    };

    let Some(hw_id) = verified_hardware_id(&binding.hardware_id).map(str::to_string) else {
        return Ok(Remote2LinkResult {
            linked: false,
            reason: "adb-unavailable",
            tv: Some(saved_tv),
        });
    };

    let live_same_tv = {
        let s = manager.status().await;
        s.tv_id.as_deref() == Some(tv_id) && s.liveness == "live"
    };
    let lan_svc = lan_tcp_6466_service(&binding.serial);
    let mut candidates: Vec<String> = Vec::with_capacity(3);
    if live_same_tv {
        // Probe pairing port 6467 first when control port 6466 is already live for this TV,
        // avoiding kicking single-client 6466 sessions while verifying the same RSA SPKI.
        candidates.push("tcp:6467".to_string());
        candidates.push("tcp:6466".to_string());
        if let Some(svc) = lan_svc {
            candidates.push(svc);
        }
    } else {
        candidates.push("tcp:6466".to_string());
        if let Some(svc) = lan_svc {
            candidates.push(svc);
        }
        candidates.push("tcp:6467".to_string());
    }

    let identity = manager.identity().await?;
    let mut probe_key = None;
    for candidate in candidates {
        let service = match adb
            .open_bound_device_service(&binding, &candidate, Duration::from_secs(8))
            .await
        {
            Ok(svc) => svc,
            Err(AdbError::Unsupported { .. }) => {
                return Ok(Remote2LinkResult {
                    linked: false,
                    reason: "unsupported",
                    tv: Some(saved_tv),
                });
            }
            Err(_) => continue,
        };

        let id = identity.clone();
        let probe_res = tokio::task::spawn_blocking(move || {
            let cancel = service.cancellation;
            let res = probe_blocking(service.stream, &id, Duration::from_secs(5));
            cancel.cancel();
            res
        })
        .await
        .map_err(|e| remote2_err(codes::LOST, &format!("ADB loopback probe task failed: {e}")))?;

        if let Ok(server_key) = probe_res {
            probe_key = Some(server_key);
            break;
        }
    }

    match probe_key {
        Some(server_key) => {
            let mut store = manager.store().lock().await;
            if server_key.fingerprint.id() == tv_id {
                let updated = store
                    .set_adb_link(
                        tv_id,
                        Some(Remote2AdbLink {
                            hardware_id: hw_id,
                            verified_at: now_iso(),
                            method: "adb-loopback-cert".to_string(),
                        }),
                    )?
                    .unwrap_or(saved_tv);
                Ok(Remote2LinkResult {
                    linked: true,
                    reason: "match",
                    tv: Some(updated),
                })
            } else {
                let should_clear = saved_tv
                    .adb_link
                    .as_ref()
                    .and_then(|l| verified_hardware_id(&l.hardware_id))
                    .is_some_and(|existing_hw| existing_hw == hw_id);
                let updated = if should_clear {
                    store.set_adb_link(tv_id, None)?.unwrap_or(saved_tv)
                } else {
                    saved_tv
                };
                Ok(Remote2LinkResult {
                    linked: false,
                    reason: "different-tv",
                    tv: Some(updated),
                })
            }
        }
        None => Ok(Remote2LinkResult {
            linked: false,
            reason: "no-remote-service",
            tv: Some(saved_tv),
        }),
    }
}

#[tauri::command]
pub async fn remote2_verify_adb_link(
    app_state: State<'_, AppState>,
    manager: State<'_, Remote2Manager>,
    tv_id: String,
    serial: String,
) -> Result<Remote2LinkResult, String> {
    let adb = app_state.adb_snapshot().await;
    verify_adb_link_inner(&*adb, &manager, &tv_id, &serial).await
}

#[tauri::command]
pub async fn remote2_take_launch_target(app: AppHandle) -> Result<Option<LaunchTarget>, String> {
    tokio::task::spawn_blocking(move || app.adb().take_launch_target())
        .await
        .map_err(|e| remote2_err(codes::LOST, &format!("Launch target read failed: {e}")))?
        .map_err(|e| remote2_err(codes::LOST, &e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atv_optimizer_core::adb::{
        AdbDeviceBinding, AdbOutput, AdbOwnedService, AdbResult, AdbServiceCancellation,
    };
    use atv_remote2::mock_tv::{MockOptions, MockTv};
    use atv_remote2::ServerKey;

    #[derive(Default)]
    struct DummyCancel;
    impl AdbServiceCancellation for DummyCancel {
        fn cancel(&self) {}
    }

    struct MockAdbDriver {
        mode: MockLinkMode,
        control_addr: SocketAddr,
    }

    enum MockLinkMode {
        Unsupported,
        ClosedPort,
        ForwardToMock,
        FallbackOnly(&'static str),
    }

    #[async_trait::async_trait]
    impl AdbDriver for MockAdbDriver {
        async fn raw(&self, _: &[&str]) -> AdbResult<AdbOutput> {
            unimplemented!()
        }
        async fn shell(&self, _: &str, _: &str) -> AdbResult<AdbOutput> {
            unimplemented!()
        }
        async fn device_binding(&self, serial: &str) -> AdbResult<AdbDeviceBinding> {
            match self.mode {
                MockLinkMode::Unsupported => Err(AdbError::Unsupported {
                    operation: "device_binding",
                }),
                _ => Ok(AdbDeviceBinding {
                    serial: serial.to_string(),
                    hardware_id: "HW-SHIELD-123".to_string(),
                }),
            }
        }
        async fn open_bound_device_service(
            &self,
            _binding: &AdbDeviceBinding,
            service: &str,
            _lifetime: Duration,
        ) -> AdbResult<AdbOwnedService> {
            match self.mode {
                MockLinkMode::Unsupported => Err(AdbError::Unsupported {
                    operation: "open_bound_device_service",
                }),
                MockLinkMode::ClosedPort => Err(AdbError::Transport("connection refused".into())),
                MockLinkMode::ForwardToMock => {
                    assert_eq!(service, "tcp:6466");
                    let tcp = std::net::TcpStream::connect(self.control_addr).unwrap();
                    Ok(AdbOwnedService {
                        stream: Box::new(tcp),
                        cancellation: Arc::new(DummyCancel),
                    })
                }
                MockLinkMode::FallbackOnly(expected) => {
                    if service != expected {
                        return Err(AdbError::Transport("connection refused".into()));
                    }
                    let tcp = std::net::TcpStream::connect(self.control_addr).unwrap();
                    Ok(AdbOwnedService {
                        stream: Box::new(tcp),
                        cancellation: Arc::new(DummyCancel),
                    })
                }
            }
        }
    }

    async fn seed_saved_tv(
        manager: &Remote2Manager,
        server_key: &ServerKey,
        host: &str,
        port: u16,
    ) -> String {
        let saved = manager
            .store()
            .lock()
            .await
            .upsert_paired(
                server_key,
                host,
                port,
                Some("Living Room".into()),
                now_iso(),
            )
            .unwrap();
        saved.id
    }

    #[tokio::test]
    async fn adb_loopback_link_verifies_match_clears_mismatch_and_handles_closed_or_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Remote2Manager::new(dir.path().to_path_buf());
        let mock_a = MockTv::start(MockOptions {
            require_paired_client: false,
            ..MockOptions::default()
        })
        .await;
        let mock_b = MockTv::start(MockOptions {
            require_paired_client: false,
            ..MockOptions::default()
        })
        .await;

        let tv_id = seed_saved_tv(
            &manager,
            mock_a.server_key(),
            "127.0.0.1",
            mock_a.control_port(),
        )
        .await;

        let driver_match = MockAdbDriver {
            mode: MockLinkMode::ForwardToMock,
            control_addr: mock_a.control_addr(),
        };
        let res_match = verify_adb_link_inner(&driver_match, &manager, &tv_id, "192.168.1.50:5555")
            .await
            .unwrap();
        assert!(res_match.linked);
        assert_eq!(res_match.reason, "match");
        assert_eq!(
            res_match
                .tv
                .as_ref()
                .unwrap()
                .adb_link
                .as_ref()
                .unwrap()
                .hardware_id,
            "HW-SHIELD-123"
        );

        // Different TV behind ADB loopback must reject AND clear the stale link.
        let driver_diff = MockAdbDriver {
            mode: MockLinkMode::ForwardToMock,
            control_addr: mock_b.control_addr(),
        };
        let res_diff = verify_adb_link_inner(&driver_diff, &manager, &tv_id, "192.168.1.50:5555")
            .await
            .unwrap();
        assert!(!res_diff.linked);
        assert_eq!(res_diff.reason, "different-tv");
        assert!(res_diff.tv.as_ref().unwrap().adb_link.is_none());

        let driver_closed = MockAdbDriver {
            mode: MockLinkMode::ClosedPort,
            control_addr: mock_a.control_addr(),
        };
        let res_closed =
            verify_adb_link_inner(&driver_closed, &manager, &tv_id, "192.168.1.50:5555")
                .await
                .unwrap();
        assert!(!res_closed.linked);
        assert_eq!(res_closed.reason, "no-remote-service");

        let driver_unsupported = MockAdbDriver {
            mode: MockLinkMode::Unsupported,
            control_addr: mock_a.control_addr(),
        };
        let res_unsupported =
            verify_adb_link_inner(&driver_unsupported, &manager, &tv_id, "192.168.1.50:5555")
                .await
                .unwrap();
        assert!(!res_unsupported.linked);
        assert_eq!(res_unsupported.reason, "unsupported");

        mock_a.shutdown().await;
        mock_b.shutdown().await;
    }

    #[test]
    fn lan_tcp_6466_service_uses_adbd_port_host_syntax() {
        assert_eq!(
            lan_tcp_6466_service("192.168.42.196:5555").as_deref(),
            Some("tcp:6466:192.168.42.196")
        );
        assert_eq!(
            lan_tcp_6466_service("[fd00::1]:5555").as_deref(),
            Some("tcp:6466:fd00::1")
        );
        assert_eq!(lan_tcp_6466_service("not-an-addr"), None);
    }

    #[tokio::test]
    async fn adb_loopback_link_falls_back_to_lan_and_pairing_port() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Remote2Manager::new(dir.path().to_path_buf());
        let mock = MockTv::start(MockOptions {
            require_paired_client: false,
            ..MockOptions::default()
        })
        .await;
        let tv_id = seed_saved_tv(
            &manager,
            mock.server_key(),
            "127.0.0.1",
            mock.control_port(),
        )
        .await;

        let driver_lan = MockAdbDriver {
            mode: MockLinkMode::FallbackOnly("tcp:6466:192.168.42.196"),
            control_addr: mock.control_addr(),
        };
        let res_lan = verify_adb_link_inner(&driver_lan, &manager, &tv_id, "192.168.42.196:5555")
            .await
            .unwrap();
        assert!(res_lan.linked);
        assert_eq!(res_lan.reason, "match");

        let driver_pair_port = MockAdbDriver {
            mode: MockLinkMode::FallbackOnly("tcp:6467"),
            control_addr: mock.control_addr(),
        };
        let res_pair =
            verify_adb_link_inner(&driver_pair_port, &manager, &tv_id, "192.168.42.196:5555")
                .await
                .unwrap();
        assert!(res_pair.linked);
        assert_eq!(res_pair.reason, "match");

        mock.shutdown().await;
    }
}
