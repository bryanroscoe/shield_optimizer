//! Remote input — keys and text to the TV.
//!
//! Two transports, tried in order:
//! 1. The persistent scrcpy control channel — per-press cost is network RTT
//!    (~ms). Lazily started on first use; full UTF-8 text. Platform-tools
//!    reaches it through `adb forward` (`adb::remote_input`); the built-in
//!    engine through identity-bound streams (`adb::native_remote`).
//! 2. `adb shell input …` — the slow (~690 ms/press, ASCII-only) but
//!    compatibility path when selected explicitly or the channel cannot start.
//!    A failed channel send closes the session without replay: delivery is
//!    uncertain, so the user must check the TV before retrying.

use serde::Serialize;
use tauri::State;

use super::devices::ConnectResult;
use super::state::resolve_scrcpy_server_jar;
use super::AppState;
use crate::adb::AdbOutput;
use crate::engine::launch::{
    launch_command, launch_query, launch_query_for, launch_succeeded, launchable_apps,
    pick_component, LaunchableApp, LAUNCHER, LEANBACK_LAUNCHER,
};
use crate::engine::remote_keys::keycode_for;
use crate::engine::volume_route::{
    parse_volume_route, VolumeRoute, SHIELD_VOLUME_SETUP, VOLUME_ROUTE_READS,
};

#[derive(Serialize)]
pub struct SendTextResult {
    pub ok: bool,
    pub message: String,
    /// Which transport served this request: "channel" (scrcpy control socket)
    /// or "shell" (legacy `input` fallback). The Remote tab shows a live cue.
    pub transport: &'static str,
}

#[derive(Serialize)]
pub struct RemoteOpenResult {
    pub generation: String,
}

fn parse_generation(generation: Option<&str>) -> Result<Option<u64>, String> {
    generation
        .map(|value| {
            if value.is_empty()
                || value.len() > 20
                || value.starts_with('0')
                || !value.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("Invalid Remote session generation.".to_string());
            }
            value
                .parse::<u64>()
                .map_err(|_| "Invalid Remote session generation.".to_string())
        })
        .transpose()
}

async fn validate_generation(
    state: &AppState,
    serial: &str,
    generation: Option<u64>,
) -> Result<(), String> {
    if let Some(generation) = generation {
        state.validate_remote_generation(serial, generation).await?;
    }
    Ok(())
}

async fn request_generation(
    state: &AppState,
    serial: &str,
    generation: Option<&str>,
) -> Result<u64, String> {
    let generation = match parse_generation(generation)? {
        Some(generation) => generation,
        None => state.capture_remote_generation(serial).await?,
    };
    validate_generation(state, serial, Some(generation)).await?;
    Ok(generation)
}

#[tauri::command]
pub async fn remote_open(
    state: State<'_, AppState>,
    serial: String,
) -> Result<RemoteOpenResult, String> {
    if serial.trim().is_empty() || serial.len() > 512 || serial.contains('\0') {
        return Err("Select a TV before opening Remote.".into());
    }
    Ok(RemoteOpenResult {
        generation: state.begin_remote_generation(&serial).await?.to_string(),
    })
}

#[tauri::command]
pub async fn remote_close(
    state: State<'_, AppState>,
    serial: String,
    generation: String,
) -> Result<(), String> {
    let generation = parse_generation(Some(&generation))?
        .ok_or_else(|| "A Remote session generation is required.".to_string())?;
    state.close_remote_generation(&serial, generation).await
}

async fn close_attempted_generation(state: &AppState, serial: &str, generation: Option<u64>) {
    if let Some(generation) = generation {
        if let Err(error) = state.close_remote_generation(serial, generation).await {
            tracing::warn!(%error, "remote cleanup did not confirm completion");
        }
    } else {
        state.drop_remote_session(serial).await;
    }
}

/// Make sure the scrcpy session for `serial` is up (starting it if needed).
async fn channel_ready<R: tauri::Runtime>(
    state: &AppState,
    app: &tauri::AppHandle<R>,
    serial: &str,
    generation: Option<u64>,
) -> Result<(), String> {
    validate_generation(state, serial, generation).await?;
    let jar = resolve_scrcpy_server_jar(app)?;
    let adb = state.adb_snapshot().await;
    state
        .ensure_remote_session_for_generation(adb, &jar, serial, generation)
        .await
}

#[derive(Serialize)]
pub struct RemoteWarmResult {
    /// "channel" once the scrcpy control session is live, "shell" when it
    /// could not start and presses will use the `input` fallback.
    pub transport: &'static str,
    pub message: String,
}

/// `remote_warm` — bring the scrcpy control channel up *before* the first
/// press. The channel is otherwise started lazily by `send_key`/`send_text`,
/// so the first button push pays the whole multi-second cold start (push jar,
/// launch server, connect). Calling this on entering the Remote screen moves
/// that cost off the user's first press.
///
/// Never fails the caller: a missing jar or a device that refuses the server
/// comes back as `transport: "shell"` with the reason, which is exactly what
/// the next press would fall back to anyway. Idempotent — an already-running
/// session returns immediately.
#[tauri::command]
pub async fn remote_warm<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    serial: String,
    generation: Option<String>,
) -> Result<RemoteWarmResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    match channel_ready(&state, &app, &serial, generation).await {
        Ok(()) => Ok(RemoteWarmResult {
            transport: "channel",
            message: "Fast remote ready.".to_string(),
        }),
        Err(e) => {
            validate_generation(&state, &serial, generation).await?;
            tracing::warn!(error = %e, %serial, "remote warm-up unavailable; presses will use input");
            Ok(RemoteWarmResult {
                transport: "shell",
                message: e,
            })
        }
    }
}

const MAX_TEXT_LEN: usize = 500;

/// Build the safely-quoted `input text` argument.
///
/// Two layers need escaping: the device-side shell (the whole command runs
/// through `sh -c`), handled by single-quoting with the `'\''` idiom; and
/// `input text` itself, which can't represent a literal space except as `%s`.
/// Non-ASCII and control characters are rejected outright — `input text`
/// mangles or drops them silently, which is worse than an honest error.
fn encode_input_text(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Err("Nothing to send.".to_string());
    }
    if text.len() > MAX_TEXT_LEN {
        return Err(format!(
            "Text is too long ({} characters; maximum is {MAX_TEXT_LEN}).",
            text.len()
        ));
    }
    if let Some(bad) = text.chars().find(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Err(format!(
            "Unsupported character {bad:?} — typing over this connection only handles printable ASCII. \
             Type that part with the on-screen keyboard."
        ));
    }
    let spaced = text.replace(' ', "%s");
    Ok(super::quote_shell_arg(&spaced))
}

async fn dispatch_remote_input<Ready, Send, Sent, Cleanup, Cleaned, Fallback, FallbackResult>(
    force_shell: bool,
    ready: Ready,
    send: Send,
    cleanup: Cleanup,
    fallback: Fallback,
) -> Result<SendTextResult, String>
where
    Ready: std::future::Future<Output = Result<(), String>>,
    Send: FnOnce() -> Sent,
    Sent: std::future::Future<Output = Result<SendTextResult, String>>,
    Cleanup: FnOnce() -> Cleaned,
    Cleaned: std::future::Future<Output = ()>,
    Fallback: FnOnce() -> FallbackResult,
    FallbackResult: std::future::Future<Output = Result<SendTextResult, String>>,
{
    if force_shell {
        return fallback().await;
    }
    if let Err(error) = ready.await {
        tracing::warn!(%error, "remote channel unavailable before input; using selected driver's shell");
        return fallback().await;
    }
    match send().await {
        Ok(result) => Ok(result),
        Err(error) => {
            cleanup().await;
            // A failed write or flush may have delivered part or all of the input.
            Err(format!(
                "Remote input outcome unknown. It was not resent. Check the TV before retrying. {error}"
            ))
        }
    }
}

/// `send_text` — type `text` into whatever input field has focus on the TV.
/// Channel first (full UTF-8); shell compatibility only before input is attempted.
#[tauri::command]
pub async fn send_text<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    serial: String,
    text: String,
    // When true, skip the fast channel and use `input text` directly — the
    // Remote tab's "Force compatible mode" escape hatch for devices where the
    // channel starts but misbehaves.
    force_shell: bool,
    generation: Option<String>,
) -> Result<SendTextResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    if text.is_empty() {
        return Ok(SendTextResult {
            ok: false,
            message: "Nothing to send.".to_string(),
            transport: "none",
        });
    }

    dispatch_remote_input(
        force_shell,
        channel_ready(&state, &app, &serial, generation),
        || async {
            state
                .remote_send_text_for_generation(&serial, &text, generation)
                .await?;
            Ok(SendTextResult {
                ok: true,
                message: format!(
                    "Sent {} character(s) to the focused field.",
                    text.chars().count()
                ),
                transport: "channel",
            })
        },
        || close_attempted_generation(&state, &serial, generation),
        || send_compatible_text(&state, &serial, &text, generation),
    )
    .await
}

async fn send_compatible_text(
    state: &AppState,
    serial: &str,
    text: &str,
    generation: Option<u64>,
) -> Result<SendTextResult, String> {
    let encoded = match encode_input_text(text) {
        Ok(e) => e,
        Err(message) => {
            return Ok(SendTextResult {
                ok: false,
                message,
                transport: "shell",
            })
        }
    };
    let adb = state.adb_snapshot().await;
    let _generation_operation = state
        .lock_remote_generation_operation(serial, generation)
        .await?;
    let out = adb
        .shell(serial, &format!("input text {encoded}"))
        .await
        .map_err(|e| format!("input text: {e}"))?;
    // `input` is silent on success and prints usage/exception text on failure.
    let noise = out.combined().trim().to_string();
    if noise.is_empty() {
        Ok(SendTextResult {
            ok: true,
            message: format!("Sent {} character(s) to the focused field.", text.len()),
            transport: "shell",
        })
    } else {
        Ok(SendTextResult {
            ok: false,
            message: noise,
            transport: "shell",
        })
    }
}

/// `send_key` — one remote button press. Channel first (instant, real
/// down/up); shell compatibility only before input is attempted. Used by the D-pad and
/// by live typing for Backspace/Enter.
#[tauri::command]
pub async fn send_key<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    serial: String,
    key: String,
    // See `send_text` — forces the slow `input keyevent` path.
    force_shell: bool,
    generation: Option<String>,
) -> Result<SendTextResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    let Some(code) = keycode_for(&key) else {
        return Err(format!("Unknown remote key: {key:?}"));
    };

    dispatch_remote_input(
        force_shell,
        channel_ready(&state, &app, &serial, generation),
        || async {
            state
                .remote_send_key_press_for_generation(&serial, code, generation)
                .await?;
            Ok(SendTextResult {
                ok: true,
                message: format!("Sent {key}."),
                transport: "channel",
            })
        },
        || close_attempted_generation(&state, &serial, generation),
        || send_compatible_key(&state, &serial, &key, code, generation),
    )
    .await
}

async fn send_compatible_key(
    state: &AppState,
    serial: &str,
    key: &str,
    code: u32,
    generation: Option<u64>,
) -> Result<SendTextResult, String> {
    let adb = state.adb_snapshot().await;
    let _generation_operation = state
        .lock_remote_generation_operation(serial, generation)
        .await?;
    let out = adb
        .shell(serial, &format!("input keyevent {code}"))
        .await
        .map_err(|e| format!("input keyevent: {e}"))?;
    let noise = out.combined().trim().to_string();
    Ok(SendTextResult {
        ok: noise.is_empty(),
        message: if noise.is_empty() {
            format!("Sent {key}.")
        } else {
            noise
        },
        transport: "shell",
    })
}

/// `open_settings` — launch the system Settings activity. The Shield remote's
/// hamburger/gear button opens Settings via an *intent*, not a keycode — which
/// is why `KEYCODE_SETTINGS` (176) and `KEYCODE_MENU` (82) both no-op when
/// injected. `am start` reliably opens Settings on Android TV / Google TV.
#[tauri::command]
pub async fn open_settings(
    state: State<'_, AppState>,
    serial: String,
    generation: Option<String>,
) -> Result<SendTextResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    open_settings_impl(&state, &serial, generation).await
}

async fn open_settings_impl(
    state: &AppState,
    serial: &str,
    generation: Option<u64>,
) -> Result<SendTextResult, String> {
    start_activity(
        state,
        serial,
        generation,
        "am start -a android.settings.SETTINGS",
        "Opened Settings.",
    )
    .await
}

async fn start_activity(
    state: &AppState,
    serial: &str,
    generation: Option<u64>,
    command: &str,
    opened: &str,
) -> Result<SendTextResult, String> {
    let adb = state.adb_snapshot().await;
    let _generation_operation = state
        .lock_remote_generation_operation(serial, generation)
        .await?;
    let out = adb
        .shell(serial, command)
        .await
        .map_err(|e| format!("am start: {e}"))?;
    // `am start` prints "Starting: Intent { ... }" on success and an
    // "Error"/"Exception" line on failure.
    let combined = out.combined();
    let ok = !combined.contains("Error") && !combined.contains("Exception");
    Ok(SendTextResult {
        ok,
        message: if ok {
            opened.to_string()
        } else {
            combined.trim().to_string()
        },
        transport: "shell",
    })
}

/// `volume_route` — whether volume keys sent to this TV can reach its speakers;
/// see [`crate::engine::volume_route`]. Read-only, one batched shell call.
#[tauri::command]
pub async fn volume_route(
    state: State<'_, AppState>,
    serial: String,
) -> Result<VolumeRoute, String> {
    volume_route_impl(state.inner(), &serial).await
}

pub(crate) async fn volume_route_impl(
    state: &AppState,
    serial: &str,
) -> Result<VolumeRoute, String> {
    let adb = state.adb_snapshot().await;
    let out = crate::adb::shell_checked_batch(&*adb, serial, &VOLUME_ROUTE_READS)
        .await
        .map_err(|e| format!("Couldn't read the TV's volume control: {e}"))?;
    let sections = crate::adb::parse_checked_batch(&out.stdout, VOLUME_ROUTE_READS.len(), &[])
        .map_err(|e| format!("Couldn't read the TV's volume control: {e}"))?;
    Ok(parse_volume_route(&sections))
}

/// `open_volume_setup` — open the Shield's volume control setup on the TV,
/// where the remote can be switched from infrared to HDMI-CEC. Runs in the
/// Remote's session order, like Settings.
#[tauri::command]
pub async fn open_volume_setup(
    state: State<'_, AppState>,
    serial: String,
    generation: Option<String>,
) -> Result<SendTextResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    open_volume_setup_impl(&state, &serial, generation).await
}

pub(crate) async fn open_volume_setup_impl(
    state: &AppState,
    serial: &str,
    generation: Option<u64>,
) -> Result<SendTextResult, String> {
    start_activity(
        state,
        serial,
        generation,
        SHIELD_VOLUME_SETUP,
        "Opened volume control setup on the TV.",
    )
    .await
}

/// `list_launchable_apps` — the apps the Remote's Open app picker can launch: every
/// enabled app with a TV or phone launch activity, named from the catalog or
/// the known-names list where they know it. Read-only, one batched shell call.
#[tauri::command]
pub async fn list_launchable_apps(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<LaunchableApp>, String> {
    list_launchable_apps_impl(state.inner(), &serial).await
}

pub async fn list_launchable_apps_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<LaunchableApp>, String> {
    let adb = state.adb_snapshot().await;
    let (tv_query, phone_query) = (launch_query(LEANBACK_LAUNCHER), launch_query(LAUNCHER));
    let cmd = [tv_query.as_str(), phone_query.as_str()];
    let out = crate::adb::shell_checked_batch(&*adb, serial, &cmd)
        .await
        .map_err(|e| format!("Couldn't list the TV's apps: {e}"))?;
    // The TV query is required: a TV that can't answer it (Android 8 has no
    // query-activities) must not look like a TV with no apps.
    let sections = crate::adb::parse_checked_batch(&out.stdout, 2, &[0])
        .map_err(|e| format!("Couldn't list the TV's apps: {e}"))?;
    let launchers = super::loader::launchers();
    let name_of = |pkg: &str| {
        state
            .known_names
            .get(pkg)
            .map(|known| known.name.clone())
            .or_else(|| {
                state
                    .app_lists
                    .common
                    .iter()
                    .chain(state.app_lists.shield.iter())
                    .chain(state.app_lists.googletv.iter())
                    .find(|e| e.package == pkg)
                    .map(|e| e.name.clone())
            })
            .or_else(|| {
                launchers
                    .custom
                    .iter()
                    .chain(launchers.stock.iter())
                    .find(|e| e.package == pkg)
                    .map(|e| e.name.clone())
            })
    };
    Ok(launchable_apps(&sections[0], &sections[1], name_of))
}

/// `launch_app` — open an app through its TV launch activity, or its phone one
/// when it has no TV one. Runs in the Remote's session order, like Settings.
#[tauri::command]
pub async fn launch_app(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    generation: Option<String>,
) -> Result<SendTextResult, String> {
    let generation = Some(request_generation(&state, &serial, generation.as_deref()).await?);
    launch_app_impl(&state, &serial, &package, generation).await
}

pub(crate) async fn launch_app_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    generation: Option<u64>,
) -> Result<SendTextResult, String> {
    let (Some(tv_query), Some(phone_query)) = (
        launch_query_for(LEANBACK_LAUNCHER, package),
        launch_query_for(LAUNCHER, package),
    ) else {
        return Err("That isn't an app the TV can open.".to_string());
    };
    let adb = state.adb_snapshot().await;
    let _generation_operation = state
        .lock_remote_generation_operation(serial, generation)
        .await?;
    // Open the named launch activity, as a launcher does. An implicit start of
    // the package would also need CATEGORY_DEFAULT, and could show a chooser.
    let read = crate::adb::shell_checked_batch(&*adb, serial, &[&tv_query, &phone_query])
        .await
        .map_err(|e| format!("Couldn't read {package}'s launch activity: {e}"))?;
    let sections = crate::adb::parse_checked_batch(&read.stdout, 2, &[])
        .map_err(|e| format!("Couldn't read {package}'s launch activity: {e}"))?;
    let Some(cmd) = pick_component(package, &sections[0], &sections[1])
        .and_then(|(component, category)| launch_command(&component, category))
    else {
        return Ok(SendTextResult {
            ok: false,
            message: format!(
                "The TV has no launch activity for {package}. It may be disabled or uninstalled."
            ),
            transport: "shell",
        });
    };
    let out = adb
        .shell(serial, &cmd)
        .await
        .map_err(|e| format!("am start: {e}"))?;
    let combined = out.combined();
    Ok(if launch_succeeded(out.success(), &combined) {
        SendTextResult {
            ok: true,
            message: format!("Opened {package}."),
            transport: "shell",
        }
    } else {
        SendTextResult {
            ok: false,
            message: match combined.trim() {
                "" => format!("The TV didn't open {package}."),
                text => text.to_string(),
            },
            transport: "shell",
        }
    })
}

/// `find_remote` — ring an Nvidia Shield remote through the Shield's own
/// remote-locator activity. The activity only exists on Shield builds, so the
/// apps show the control only for a device that reported itself as a Shield;
/// anywhere else `am start` fails and that failure is returned as-is.
#[tauri::command]
pub async fn find_remote(
    state: State<'_, AppState>,
    serial: String,
) -> Result<ConnectResult, String> {
    let adb = state.adb_snapshot().await;
    let cmd = "am start -n com.nvidia.remotelocator/.ShieldRemoteLocatorActivity";
    match adb.shell(&serial, cmd).await {
        Ok(out) => Ok(classify_find_remote(out)),
        Err(e) => {
            tracing::warn!(serial = %serial, error = %e, "find_remote shell failed");
            Ok(ConnectResult {
                ok: false,
                message: e.to_string(),
            })
        }
    }
}

/// Raster launcher icon extracted directly from an installed APK on the TV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppIcon {
    pub package: String,
    pub mime: String,
    pub base64: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

const ICON_BLOCK_SIZE: u64 = 4096;
/// 256 KiB per read. The built-in ADB engine cuts shell output off at 512 KiB, and base64 adds a
/// third.
const ICON_CHUNK_BLOCKS: u64 = 64;
const ICON_LOCAL_HEADER_SLACK: usize = 256;
const MAX_RESOURCE_REF_DEPTH: usize = 4;
const MAX_FALLBACK_ICON_READS: usize = 6;
/// Limits on what one crafted resource table can make the app look up or read.
const MAX_RESOURCE_LOOKUPS: usize = 32;
const MAX_RASTER_PATHS: usize = 24;
const MAX_XML_PATHS: usize = 8;

struct RemoteApk {
    path: String,
    len: u64,
    cd: Vec<u8>,
    entries: Vec<(String, crate::engine::apk_verify::ZipEntryLocation)>,
}

async fn read_remote_slice(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    apk_path: &str,
    file_len: u64,
    offset: u64,
    want_len: usize,
    max_len: usize,
) -> Option<Vec<u8>> {
    use base64::Engine as _;

    if file_len == 0 || want_len == 0 || want_len > max_len {
        return None;
    }
    let end = offset.checked_add(want_len as u64)?;
    if end > file_len {
        return None;
    }
    let start_block = offset / ICON_BLOCK_SIZE;
    let head_pad = (offset % ICON_BLOCK_SIZE) as usize;
    let aligned_total = (head_pad as u64).checked_add(want_len as u64)?;
    let total_blocks = aligned_total.div_ceil(ICON_BLOCK_SIZE);
    let max_blocks = (max_len as u64)
        .checked_add(ICON_BLOCK_SIZE * 2)?
        .div_ceil(ICON_BLOCK_SIZE);
    if total_blocks == 0 || total_blocks > max_blocks {
        return None;
    }

    let cap = aligned_total.min(file_len.saturating_sub(start_block * ICON_BLOCK_SIZE)) as usize;
    let mut raw = Vec::with_capacity(cap);
    let mut done_blocks = 0u64;
    while done_blocks < total_blocks {
        let skip = start_block.checked_add(done_blocks)?;
        let count = (total_blocks - done_blocks).min(ICON_CHUNK_BLOCKS);
        let cmd =
            format!("dd if={apk_path} bs=4096 skip={skip} count={count} 2>/dev/null | base64");
        let out = adb.shell(serial, &cmd).await.ok()?;
        if !out.success() {
            return None;
        }
        let cleaned: Vec<u8> = out
            .stdout
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        if cleaned.is_empty() {
            return None;
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(&cleaned)
            .ok()?;
        if decoded.is_empty() {
            return None;
        }
        let expected_len = (count * ICON_BLOCK_SIZE)
            .min(file_len.saturating_sub(skip.checked_mul(ICON_BLOCK_SIZE)?));
        if decoded.len() as u64 != expected_len {
            return None;
        }
        raw.extend_from_slice(&decoded);
        done_blocks += count;
    }

    let slice_end = head_pad.checked_add(want_len)?;
    raw.get(head_pad..slice_end).map(<[u8]>::to_vec)
}

async fn read_remote_apk(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    path: String,
    file_len: u64,
) -> Option<RemoteApk> {
    use crate::engine::apk_icon::{
        list_zip_entries, locate_apk_eocd, INITIAL_EOCD_TAIL_BYTES, MAX_CD_BYTES,
        MAX_EOCD_TAIL_BYTES,
    };

    if file_len < 22 {
        return None;
    }
    let first_len = (INITIAL_EOCD_TAIL_BYTES as u64).min(file_len) as usize;
    let first_tail = read_remote_slice(
        adb,
        serial,
        &path,
        file_len,
        file_len - first_len as u64,
        first_len,
        MAX_EOCD_TAIL_BYTES,
    )
    .await?;
    let eocd = match locate_apk_eocd(&first_tail, file_len) {
        Some(found) => found,
        None if file_len > first_len as u64 => {
            let expanded_len = (MAX_EOCD_TAIL_BYTES as u64).min(file_len) as usize;
            let expanded_tail = read_remote_slice(
                adb,
                serial,
                &path,
                file_len,
                file_len - expanded_len as u64,
                expanded_len,
                MAX_EOCD_TAIL_BYTES,
            )
            .await?;
            locate_apk_eocd(&expanded_tail, file_len)?
        }
        None => return None,
    };
    let (cd_offset, cd_size, _) = eocd;
    let cd_len = usize::try_from(cd_size).ok()?;
    if cd_len == 0 || cd_len > MAX_CD_BYTES {
        return None;
    }
    let cd = read_remote_slice(
        adb,
        serial,
        &path,
        file_len,
        cd_offset,
        cd_len,
        MAX_CD_BYTES,
    )
    .await?;
    let entries = list_zip_entries(&cd)?;
    Some(RemoteApk {
        path,
        len: file_len,
        cd,
        entries,
    })
}

async fn extract_remote_entry(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    apk: &RemoteApk,
    name: &str,
    max_uncompressed: usize,
) -> Option<Vec<u8>> {
    use crate::engine::apk_verify::{extract_zip_entry_payload, find_zip_entry};

    let entry = find_zip_entry(&apk.cd, name)?;
    if entry.uncompressed_size == 0 || entry.uncompressed_size > max_uncompressed as u64 {
        return None;
    }
    let max_compressed = max_uncompressed.saturating_add(65_536);
    if entry.compressed_size > max_compressed as u64 {
        return None;
    }
    let available = apk.len.checked_sub(entry.local_header_offset)?;
    let max_slice = 30usize
        .checked_add(entry.name_len)?
        .checked_add(u16::MAX as usize)?
        .checked_add(max_compressed)?;
    let comp_len = usize::try_from(entry.compressed_size).ok()?;
    let initial_want = 30usize
        .checked_add(entry.name_len)?
        .checked_add(ICON_LOCAL_HEADER_SLACK)?
        .checked_add(comp_len)?
        .min(available as usize)
        .min(max_slice);
    let mut slice = read_remote_slice(
        adb,
        serial,
        &apk.path,
        apk.len,
        entry.local_header_offset,
        initial_want,
        max_slice,
    )
    .await?;
    if slice.len() < 30 {
        return None;
    }
    let local_name_len = u16::from_le_bytes([slice[26], slice[27]]) as usize;
    let local_extra_len = u16::from_le_bytes([slice[28], slice[29]]) as usize;
    let needed = 30usize
        .checked_add(local_name_len)?
        .checked_add(local_extra_len)?
        .checked_add(comp_len)?;
    if needed > slice.len() {
        if needed as u64 > available || needed > max_slice {
            return None;
        }
        slice = read_remote_slice(
            adb,
            serial,
            &apk.path,
            apk.len,
            entry.local_header_offset,
            needed,
            max_slice,
        )
        .await?;
    }
    let bytes = extract_zip_entry_payload(&slice, &entry, name).ok()?;
    (bytes.len() <= max_uncompressed).then_some(bytes)
}

type PathRank = (usize, std::cmp::Reverse<u8>, std::cmp::Reverse<u16>, usize);
type ColorRank = (usize, std::cmp::Reverse<u8>, std::cmp::Reverse<u16>);

struct ResolvedArscAssets {
    rasters: Vec<(usize, String)>,
    xmls: Vec<(usize, String)>,
    color: Option<String>,
}

fn resolve_across_arscs(arscs: &[(usize, Vec<u8>)], initial_ids: &[u32]) -> ResolvedArscAssets {
    use crate::engine::apk_icon::{density_rank, resolve_resource_candidates, IconCandidateKind};
    use std::collections::{HashSet, VecDeque};

    let mut queue = VecDeque::new();
    let mut visited = HashSet::new();
    for (prio, &id) in initial_ids.iter().enumerate() {
        if visited.insert(id) {
            queue.push_back((id, prio, 0usize));
        }
    }

    let mut rasters: Vec<(PathRank, String)> = Vec::new();
    let mut xmls: Vec<(PathRank, String)> = Vec::new();
    let mut colors: Vec<(ColorRank, String)> = Vec::new();

    while let Some((res_id, prio, depth)) = queue.pop_front() {
        for (apk_idx, arsc) in arscs {
            for cand in resolve_resource_candidates(arsc, &[res_id]) {
                let d_rank = std::cmp::Reverse(density_rank(cand.density));
                let d_raw = std::cmp::Reverse(cand.density);
                match cand.kind {
                    IconCandidateKind::RasterPath(path) => {
                        rasters.push(((prio, d_rank, d_raw, *apk_idx), path));
                    }
                    IconCandidateKind::XmlPath(path) => {
                        xmls.push(((prio, d_rank, d_raw, *apk_idx), path));
                    }
                    IconCandidateKind::Color(color) => {
                        colors.push(((prio, d_rank, d_raw), color));
                    }
                    IconCandidateKind::Reference(next_id) => {
                        if depth < MAX_RESOURCE_REF_DEPTH
                            && visited.len() < MAX_RESOURCE_LOOKUPS
                            && visited.insert(next_id)
                        {
                            queue.push_back((next_id, prio, depth + 1));
                        }
                    }
                }
            }
        }
    }

    rasters.sort_by_key(|a| a.0);
    xmls.sort_by_key(|a| a.0);
    colors.sort_by_key(|a| a.0);

    let mut seen_r = HashSet::new();
    let unique_rasters = rasters
        .into_iter()
        .filter_map(|((_, _, _, apk_idx), path)| {
            seen_r.insert(path.clone()).then_some((apk_idx, path))
        })
        .take(MAX_RASTER_PATHS)
        .collect();
    let mut seen_x = HashSet::new();
    let unique_xmls = xmls
        .into_iter()
        .filter_map(|((_, _, _, apk_idx), path)| {
            seen_x.insert(path.clone()).then_some((apk_idx, path))
        })
        .take(MAX_XML_PATHS)
        .collect();
    let first_color = colors.into_iter().next().map(|(_, c)| c);
    ResolvedArscAssets {
        rasters: unique_rasters,
        xmls: unique_xmls,
        color: first_color,
    }
}

async fn try_read_raster_icon(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    apks: &[RemoteApk],
    preferred_apk_idx: usize,
    path: &str,
    background: Option<String>,
) -> Option<AppIcon> {
    use crate::engine::apk_icon::{validate_raster_icon, MAX_ICON_BYTES};
    use base64::Engine as _;

    let order = std::iter::once(preferred_apk_idx)
        .chain((0..apks.len()).filter(|&i| i != preferred_apk_idx));
    for idx in order {
        let Some(apk) = apks.get(idx) else {
            continue;
        };
        let Some(bytes) = extract_remote_entry(adb, serial, apk, path, MAX_ICON_BYTES).await else {
            continue;
        };
        if let Some(mime) = validate_raster_icon(&bytes) {
            return Some(AppIcon {
                package: package.to_string(),
                mime: mime.to_string(),
                base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
                background,
            });
        }
    }
    None
}

async fn try_read_entry_across_apks(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    apks: &[RemoteApk],
    preferred_apk_idx: usize,
    path: &str,
    max_uncompressed: usize,
) -> Option<Vec<u8>> {
    let order = std::iter::once(preferred_apk_idx)
        .chain((0..apks.len()).filter(|&i| i != preferred_apk_idx));
    for idx in order {
        let Some(apk) = apks.get(idx) else {
            continue;
        };
        if let Some(bytes) = extract_remote_entry(adb, serial, apk, path, max_uncompressed).await {
            return Some(bytes);
        }
    }
    None
}

/// `get_app_icon` — extract an installed app's launcher icon directly from its
/// APK(s) on the TV using bounded, 4 KiB-aligned POSIX reads. Never fails
/// loudly when a TV lacks `base64`/`dd`/readable APKs; degrades to `Ok(None)`.
#[tauri::command]
pub async fn get_app_icon(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    expected_hardware_id: String,
) -> Result<Option<AppIcon>, String> {
    get_app_icon_for_tv(state.inner(), &serial, &package, &expected_hardware_id).await
}

/// The caller stores the icon under a hardware id, and another TV can take over an address while
/// the APK is being read, so the TV is checked after the last read.
async fn get_app_icon_for_tv(
    state: &AppState,
    serial: &str,
    package: &str,
    expected_hardware_id: &str,
) -> Result<Option<AppIcon>, String> {
    use super::devices::{read_hardware_id, verified_hardware_id};

    let expected = verified_hardware_id(expected_hardware_id)
        .ok_or_else(|| "The TV's hardware id is not known.".to_string())?;
    let icon = get_app_icon_impl(state, serial, package).await?;
    if icon.is_none() {
        return Ok(None);
    }
    let adb = state.adb_snapshot().await;
    if read_hardware_id(&*adb, serial).await.as_deref() != Some(expected) {
        return Err("A different TV answered.".to_string());
    }
    Ok(icon)
}

pub async fn get_app_icon_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<Option<AppIcon>, String> {
    use crate::adb::{parse_checked_batch_sections, parse_pm_path_apks, shell_checked_batch};
    use crate::engine::apk_icon::{
        fallback_zip_icon_candidates, parse_adaptive_icon_xml, parse_manifest_icon_refs,
        pick_apk_paths_for_icon, AdaptiveBackground, IconRef, MAX_ARSC_BYTES, MAX_MANIFEST_BYTES,
    };
    use crate::engine::launcher::is_valid_package_name;

    if !is_valid_package_name(package) {
        return Err("Invalid package name.".to_string());
    }
    let adb = state.adb_snapshot().await;
    let Ok(pm_out) = adb.shell(serial, &format!("pm path {package}")).await else {
        return Ok(None);
    };
    if !pm_out.success() {
        return Ok(None);
    }
    let Some(all_paths) = parse_pm_path_apks(&pm_out.stdout) else {
        return Ok(None);
    };
    let selected_paths = pick_apk_paths_for_icon(&all_paths);
    if selected_paths.is_empty() {
        return Ok(None);
    }

    let stat_cmds: Vec<String> = selected_paths
        .iter()
        .map(|p| format!("stat -c %s {p}"))
        .collect();
    let stat_refs: Vec<&str> = stat_cmds.iter().map(String::as_str).collect();
    let Ok(stat_out) = shell_checked_batch(&*adb, serial, &stat_refs).await else {
        return Ok(None);
    };
    let Ok(stat_sections) = parse_checked_batch_sections(&stat_out.stdout, stat_refs.len(), &[])
    else {
        return Ok(None);
    };
    let mut sized_paths: Vec<(String, u64)> = Vec::new();
    for (path, section) in selected_paths.into_iter().zip(stat_sections) {
        if section.status != 0 {
            continue;
        }
        if let Ok(len) = section.stdout.trim().parse::<u64>() {
            if len >= 22 {
                sized_paths.push((path, len));
            }
        }
    }
    if sized_paths.is_empty() {
        return Ok(None);
    }

    let mut apks: Vec<RemoteApk> = Vec::new();
    for (path, len) in sized_paths {
        if let Some(apk) = read_remote_apk(&*adb, serial, path, len).await {
            apks.push(apk);
        }
    }
    if apks.is_empty() {
        return Ok(None);
    }

    let base_idx = apks
        .iter()
        .position(|a| a.path.rsplit('/').next() == Some("base.apk"))
        .unwrap_or(0);
    let manifest_refs = match extract_remote_entry(
        &*adb,
        serial,
        &apks[base_idx],
        "AndroidManifest.xml",
        MAX_MANIFEST_BYTES,
    )
    .await
    {
        Some(bytes) => parse_manifest_icon_refs(&bytes),
        None => None,
    };

    if let Some(refs) = manifest_refs {
        // Direct string paths from manifest (rare, zero ARSC read required).
        for r in refs.prioritized_refs() {
            if let IconRef::Path(path) = r {
                if let Some(icon) =
                    try_read_raster_icon(&*adb, serial, package, &apks, base_idx, path, None).await
                {
                    return Ok(Some(icon));
                }
            }
        }

        let target_ids: Vec<u32> = refs
            .prioritized_refs()
            .into_iter()
            .filter_map(|r| match r {
                IconRef::Resource(id) => Some(*id),
                IconRef::Path(_) => None,
            })
            .collect();

        if !target_ids.is_empty() {
            // Read density splits' resources.arsc first (usually small), then base.apk.
            let mut arscs: Vec<(usize, Vec<u8>)> = Vec::new();
            let arsc_order: Vec<usize> = (0..apks.len())
                .filter(|&i| i != base_idx)
                .chain(std::iter::once(base_idx))
                .collect();
            for idx in arsc_order {
                if let Some(arsc) = extract_remote_entry(
                    &*adb,
                    serial,
                    &apks[idx],
                    "resources.arsc",
                    MAX_ARSC_BYTES,
                )
                .await
                {
                    arscs.push((idx, arsc));
                }
            }

            if !arscs.is_empty() {
                let resolved = resolve_across_arscs(&arscs, &target_ids);
                for (apk_idx, path) in resolved.rasters {
                    if let Some(icon) =
                        try_read_raster_icon(&*adb, serial, package, &apks, apk_idx, &path, None)
                            .await
                    {
                        return Ok(Some(icon));
                    }
                }
                for (apk_idx, xml_path) in resolved.xmls {
                    let Some(xml_bytes) = try_read_entry_across_apks(
                        &*adb,
                        serial,
                        &apks,
                        apk_idx,
                        &xml_path,
                        MAX_MANIFEST_BYTES,
                    )
                    .await
                    else {
                        continue;
                    };
                    let Some(adaptive) = parse_adaptive_icon_xml(&xml_bytes) else {
                        continue;
                    };
                    let bg_color = match adaptive.background {
                        Some(AdaptiveBackground::Color(c)) => Some(c),
                        Some(AdaptiveBackground::Resource(bg_id)) => {
                            resolve_across_arscs(&arscs, &[bg_id]).color
                        }
                        _ => None,
                    };
                    match adaptive.foreground {
                        Some(IconRef::Path(fg_path)) => {
                            if let Some(icon) = try_read_raster_icon(
                                &*adb,
                                serial,
                                package,
                                &apks,
                                apk_idx,
                                &fg_path,
                                bg_color.clone(),
                            )
                            .await
                            {
                                return Ok(Some(icon));
                            }
                        }
                        Some(IconRef::Resource(fg_id)) => {
                            let fg_rasters = resolve_across_arscs(&arscs, &[fg_id]).rasters;
                            for (fg_apk_idx, fg_path) in fg_rasters {
                                if let Some(icon) = try_read_raster_icon(
                                    &*adb,
                                    serial,
                                    package,
                                    &apks,
                                    fg_apk_idx,
                                    &fg_path,
                                    bg_color.clone(),
                                )
                                .await
                                {
                                    return Ok(Some(icon));
                                }
                            }
                        }
                        None => {}
                    }
                }
            }
        }
    }

    // Fallback: scan central directory names when resources.arsc is absent,
    // oversized, unreadable, or yielded no valid raster payload.
    let fallback_order: Vec<usize> = (0..apks.len())
        .filter(|&i| i != base_idx)
        .chain(std::iter::once(base_idx))
        .collect();
    let mut attempts = 0usize;
    for idx in fallback_order {
        for cand in fallback_zip_icon_candidates(&apks[idx].entries) {
            if attempts >= MAX_FALLBACK_ICON_READS {
                return Ok(None);
            }
            attempts += 1;
            if let Some(icon) =
                try_read_raster_icon(&*adb, serial, package, &apks, idx, cand, None).await
            {
                return Ok(Some(icon));
            }
        }
    }
    Ok(None)
}

fn classify_find_remote(out: AdbOutput) -> ConnectResult {
    let message = out.combined().trim().to_string();
    let ok = out.success() && !out.shell_reported_failure();
    ConnectResult {
        ok,
        message: if ok && message.is_empty() {
            "Remote locator opened.".to_string()
        } else if !ok && message.is_empty() {
            format!("Remote locator failed with exit code {:?}.", out.exit_code)
        } else {
            message
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn find_remote_requires_a_successful_shell_result() {
        let failed = classify_find_remote(AdbOutput {
            stdout: String::new(),
            stderr: "Error: Activity class does not exist".to_string(),
            exit_code: Some(1),
        });
        assert!(!failed.ok);
        assert!(failed.message.contains("does not exist"));

        let succeeded = classify_find_remote(AdbOutput {
            stdout: "Starting: Intent".to_string(),
            stderr: String::new(),
            exit_code: Some(0),
        });
        assert!(succeeded.ok);
        assert_eq!(succeeded.message, "Starting: Intent");

        let silent = classify_find_remote(AdbOutput {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: Some(0),
        });
        assert!(silent.ok);
        assert_eq!(silent.message, "Remote locator opened.");
    }

    #[test]
    fn generation_tokens_preserve_full_integer_precision_and_reject_invalid_input() {
        assert_eq!(parse_generation(None).unwrap(), None);
        assert_eq!(
            parse_generation(Some("18446744073709551615")).unwrap(),
            Some(u64::MAX)
        );
        for invalid in [
            "",
            "0",
            "01",
            "-1",
            "+1",
            "1.0",
            " 1",
            "1e3",
            "18446744073709551616",
        ] {
            assert!(parse_generation(Some(invalid)).is_err());
        }
    }

    #[tokio::test]
    async fn stale_generation_cannot_reach_compatible_text_keys_or_settings() {
        let mock = super::super::test_support::MockAdb::default();
        let shell = mock.shell_log();
        let raw = mock.raw_log();
        let state = AppState::new(
            std::sync::Arc::new(mock),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let old = state.begin_remote_generation("fixture-TV").await.unwrap();
        let current = state.begin_remote_generation("fixture-TV").await.unwrap();
        assert_ne!(old, current);
        assert!(
            send_compatible_text(&state, "fixture-TV", "text", Some(old))
                .await
                .is_err()
        );
        assert!(
            send_compatible_key(&state, "fixture-TV", "home", 3, Some(old))
                .await
                .is_err()
        );
        assert!(open_settings_impl(&state, "fixture-TV", Some(old))
            .await
            .is_err());
        assert!(open_volume_setup_impl(&state, "fixture-TV", Some(old))
            .await
            .is_err());
        close_attempted_generation(&state, "fixture-TV", Some(old)).await;
        assert!(validate_generation(&state, "fixture-TV", Some(current))
            .await
            .is_ok());
        assert!(raw.lock().unwrap().is_empty());
        assert!(shell.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn volume_route_is_one_read_and_a_failed_section_claims_nothing() {
        use super::super::test_support::{state_with, MockAdb};
        let batch = |sections: [(&str, i32); 4]| {
            sections
                .map(|(body, status)| format!("{body}\n__SHIELDOPT_STATUS__{status}\n"))
                .join("__SHIELDOPT_SEP__\n")
        };
        let mock = MockAdb::default().on_shell(
            "ro.hdmi.device_type",
            &batch([
                ("4", 0),
                ("1", 0),
                ("0", 0),
                ("package:com.nvidia.irtuner", 0),
            ]),
        );
        let shell = mock.shell_log();
        let route = volume_route_impl(&state_with(mock), "fixture-TV")
            .await
            .unwrap();
        assert!(route.cec_volume_off);
        assert!(route.shield_setup);
        assert_eq!(shell.lock().unwrap().len(), 1);

        let refused = batch([("4", 0), ("1", 0), ("0", 255), ("", 1)]);
        let mock = MockAdb::default().on_shell("ro.hdmi.device_type", &refused);
        let route = volume_route_impl(&state_with(mock), "fixture-TV")
            .await
            .unwrap();
        assert!(!route.cec_volume_off);
        assert!(!route.shield_setup);

        let mock = MockAdb::default().on_shell("ro.hdmi.device_type", "4\n");
        assert!(volume_route_impl(&state_with(mock), "fixture-TV")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn launchable_apps_are_named_from_the_lists_and_need_the_tv_query() {
        use crate::engine::{AppEntry, AppListBundle};
        let leanback = "com.netflix.ninja/.MainActivity\ncom.example.sideload/.Main\ncom.spocky.projengmenu/.Main\n";
        let launcher = "com.netflix.ninja/.Phone\ncom.example.phoneonly/.Main\n";
        let batch = format!(
            "{leanback}\n__SHIELDOPT_STATUS__0\n__SHIELDOPT_SEP__\n{launcher}\n__SHIELDOPT_STATUS__0\n"
        );
        let mock =
            super::super::test_support::MockAdb::default().on_shell("LEANBACK_LAUNCHER", &batch);
        let shell = mock.shell_log();
        let mut lists = AppListBundle::default();
        lists.common.push(
            serde_json::from_str::<AppEntry>(
                r#"{"package":"com.netflix.ninja","name":"Netflix","method":"disable","risk":"safe","optimize_description":"","restore_description":""}"#,
            )
            .unwrap(),
        );
        let state = AppState::new(std::sync::Arc::new(mock), lists, std::env::temp_dir());
        let apps = list_launchable_apps_impl(&state, "fixture-TV")
            .await
            .unwrap();
        assert_eq!(
            apps.iter()
                .map(|a| (a.package.as_str(), a.name.as_deref(), a.tv))
                .collect::<Vec<_>>(),
            vec![
                ("com.netflix.ninja", Some("Netflix"), true),
                ("com.spocky.projengmenu", Some("Projectivy Launcher"), true),
                ("com.example.phoneonly", None, false),
                ("com.example.sideload", None, true),
            ]
        );
        {
            let calls = shell.lock().unwrap();
            assert_eq!(calls.len(), 1, "one batched read");
            assert!(calls[0].contains("query-activities --components --user 0 -a android.intent.action.MAIN -c android.intent.category.LEANBACK_LAUNCHER"));
            assert!(calls[0].contains("-c android.intent.category.LAUNCHER"));
        }

        let failed = "Unknown command\n__SHIELDOPT_STATUS__255\n__SHIELDOPT_SEP__\n\n__SHIELDOPT_STATUS__255\n";
        let state = super::super::test_support::state_with(
            super::super::test_support::MockAdb::default().on_shell("LEANBACK_LAUNCHER", failed),
        );
        let err = list_launchable_apps_impl(&state, "fixture-TV")
            .await
            .unwrap_err();
        assert!(err.starts_with("Couldn't list the TV's apps"), "{err}");
    }

    fn batch(tv: &str, phone: &str) -> String {
        format!("{tv}\n__SHIELDOPT_STATUS__0\n__SHIELDOPT_SEP__\n{phone}\n__SHIELDOPT_STATUS__0\n")
    }

    #[tokio::test]
    async fn launch_app_opens_the_named_tv_activity_then_the_phone_one() {
        use super::super::test_support::{state_with, MockAdb};
        let mock = MockAdb::default()
            .on_shell(
                "query-activities",
                &batch("com.netflix.ninja/.MainActivity\ncom.netflix.ninja/.Other", "com.netflix.ninja/.Phone"),
            )
            .on_shell(
                "am start -n com.netflix.ninja/.MainActivity -a android.intent.action.MAIN -c android.intent.category.LEANBACK_LAUNCHER",
                "Starting: Intent { act=android.intent.action.MAIN cat=[android.intent.category.LEANBACK_LAUNCHER] cmp=com.netflix.ninja/.MainActivity }\n",
            );
        let shell = mock.shell_log();
        let tv = state_with(mock);
        let generation = tv.begin_remote_generation("fixture-TV").await.unwrap();
        let r = launch_app_impl(&tv, "fixture-TV", "com.netflix.ninja", Some(generation))
            .await
            .unwrap();
        assert!(r.ok, "{}", r.message);
        {
            let calls = shell.lock().unwrap();
            assert_eq!(calls.len(), 2, "one batched read, one start");
            assert!(
                calls[0].contains("-c android.intent.category.LEANBACK_LAUNCHER com.netflix.ninja")
            );
            assert!(
                calls[1].starts_with("am start -n "),
                "an explicit component, never an implicit package start: {}",
                calls[1]
            );
        }

        let mock = MockAdb::default()
            .on_shell(
                "query-activities",
                &batch("", "com.example.phoneonly/.Main"),
            )
            .on_shell(
                "am start -n com.example.phoneonly/.Main",
                "Starting: Intent { … }\n",
            );
        let shell = mock.shell_log();
        let phone = state_with(mock);
        let generation = phone.begin_remote_generation("fixture-TV").await.unwrap();
        let r = launch_app_impl(
            &phone,
            "fixture-TV",
            "com.example.phoneonly",
            Some(generation),
        )
        .await
        .unwrap();
        assert!(r.ok);
        assert!(shell.lock().unwrap()[1].ends_with("-c android.intent.category.LAUNCHER"));

        let mock = MockAdb::default().on_shell("query-activities", &batch("", ""));
        let shell = mock.shell_log();
        let missing = state_with(mock);
        let generation = missing.begin_remote_generation("fixture-TV").await.unwrap();
        let r = launch_app_impl(&missing, "fixture-TV", "com.example.gone", Some(generation))
            .await
            .unwrap();
        assert!(!r.ok);
        assert!(r.message.contains("no launch activity"), "{}", r.message);
        assert_eq!(
            shell.lock().unwrap().len(),
            1,
            "nothing is started without a launch activity"
        );

        let refused = state_with(
            MockAdb::default()
                .on_shell("query-activities", &batch("com.example.x/.Main", ""))
                .on_shell(
                    "am start",
                    "Starting: Intent { … }\nError: Activity class {com.example.x/.Main} does not exist.\n",
                ),
        );
        let generation = refused.begin_remote_generation("fixture-TV").await.unwrap();
        let r = launch_app_impl(&refused, "fixture-TV", "com.example.x", Some(generation))
            .await
            .unwrap();
        assert!(!r.ok);
        assert!(r.message.contains("does not exist"), "{}", r.message);
    }

    #[tokio::test]
    async fn launch_app_refuses_anything_but_a_package_name_and_stale_sessions() {
        let mock = super::super::test_support::MockAdb::default();
        let shell = mock.shell_log();
        let state = super::super::test_support::state_with(mock);
        let current = state.begin_remote_generation("fixture-TV").await.unwrap();
        for bad in ["com.x; reboot", "$(reboot)", "com.x/.Main", "-n com.x", ""] {
            assert!(
                launch_app_impl(&state, "fixture-TV", bad, Some(current))
                    .await
                    .is_err(),
                "{bad}"
            );
        }
        let newer = state.begin_remote_generation("fixture-TV").await.unwrap();
        assert_ne!(current, newer);
        assert!(
            launch_app_impl(&state, "fixture-TV", "com.netflix.ninja", Some(current))
                .await
                .is_err()
        );
        assert!(shell.lock().unwrap().is_empty(), "nothing reached the TV");
    }

    #[tokio::test]
    async fn legacy_request_captures_one_generation_before_startup_and_fallback() {
        let mock = super::super::test_support::MockAdb::default();
        let shell = mock.shell_log();
        let state = AppState::new(
            std::sync::Arc::new(mock),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let captured = request_generation(&state, "fixture-TV", None)
            .await
            .unwrap();
        assert_eq!(
            request_generation(&state, "fixture-TV", None)
                .await
                .unwrap(),
            captured
        );
        state.drop_remote_session("fixture-TV").await;
        assert!(
            send_compatible_key(&state, "fixture-TV", "home", 3, Some(captured))
                .await
                .is_err()
        );
        assert!(shell.lock().unwrap().is_empty());
        assert_ne!(
            request_generation(&state, "fixture-TV", None)
                .await
                .unwrap(),
            captured
        );
    }

    /// A built-in-engine driver: no host server, only identity-bound services.
    #[derive(Default)]
    struct NativeDriver {
        fail_binding: bool,
        services: std::sync::Mutex<Vec<String>>,
        bindings: std::sync::Mutex<Vec<crate::adb::AdbDeviceBinding>>,
        control: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    }

    #[derive(Default)]
    struct Hold {
        released: std::sync::Mutex<bool>,
        changed: std::sync::Condvar,
    }
    impl crate::adb::AdbServiceCancellation for Hold {
        fn cancel(&self) {
            *self.released.lock().unwrap() = true;
            self.changed.notify_all();
        }
    }

    /// Answers `reply`, then ends, or for a resident service blocks like an
    /// idle one until cancelled.
    struct Service {
        reply: std::io::Cursor<Vec<u8>>,
        resident: bool,
        writes: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        hold: std::sync::Arc<Hold>,
    }
    impl std::io::Read for Service {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let read = std::io::Read::read(&mut self.reply, out)?;
            if read > 0 || !self.resident {
                return Ok(read);
            }
            let mut released = self.hold.released.lock().unwrap();
            while !*released {
                released = self.hold.changed.wait(released).unwrap();
            }
            Ok(0)
        }
    }
    impl std::io::Write for Service {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.writes.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[async_trait::async_trait]
    impl crate::adb::AdbDriver for NativeDriver {
        fn uses_host_server(&self) -> bool {
            false
        }
        async fn raw(&self, _: &[&str]) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            panic!("native Remote must not use host-server commands")
        }
        async fn shell(&self, _: &str, _: &str) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            panic!("native Remote must not use the TV's shared shell")
        }
        async fn device_binding(
            &self,
            serial: &str,
        ) -> crate::adb::AdbResult<crate::adb::AdbDeviceBinding> {
            if self.fail_binding {
                return Err(crate::adb::AdbError::Transport(
                    "fixture identity unavailable".into(),
                ));
            }
            Ok(crate::adb::AdbDeviceBinding {
                serial: serial.into(),
                hardware_id: "fixture-hardware".into(),
            })
        }
        async fn open_bound_device_service(
            &self,
            binding: &crate::adb::AdbDeviceBinding,
            service: &str,
            _: std::time::Duration,
        ) -> crate::adb::AdbResult<crate::adb::AdbOwnedService> {
            self.bindings.lock().unwrap().push(binding.clone());
            self.services.lock().unwrap().push(service.into());
            let control = service.starts_with("localabstract:");
            let reply = if service == "sync:" {
                b"OKAY\0\0\0\0".to_vec()
            } else if service.starts_with("shell:rm ") {
                b"REMOVED".to_vec()
            } else if control {
                vec![0]
            } else {
                Vec::new()
            };
            let hold = std::sync::Arc::new(Hold::default());
            Ok(crate::adb::AdbOwnedService {
                stream: Box::new(Service {
                    reply: std::io::Cursor::new(reply),
                    resident: control || service.starts_with("shell:trap "),
                    writes: if control {
                        self.control.clone()
                    } else {
                        std::sync::Arc::default()
                    },
                    hold: hold.clone(),
                }),
                cancellation: hold,
            })
        }
    }

    fn helper_fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
    }

    #[tokio::test]
    async fn production_admission_starts_native_remote_on_identity_bound_streams() {
        let driver = std::sync::Arc::new(NativeDriver::default());
        let state = AppState::new(
            driver.clone(),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let generation = state.begin_remote_generation("fixture-TV").await.unwrap();
        state
            .ensure_remote_session_for_generation(
                state.adb_snapshot().await,
                &helper_fixture(),
                "fixture-TV",
                Some(generation),
            )
            .await
            .unwrap();
        state
            .remote_send_key_press_for_generation("fixture-TV", 20, Some(generation))
            .await
            .unwrap();
        let mut expected = crate::adb::remote_input::encode_inject_keycode(0, 20, 0, 0);
        expected.extend(crate::adb::remote_input::encode_inject_keycode(1, 20, 0, 0));
        assert_eq!(*driver.control.lock().unwrap(), expected);
        state
            .close_remote_generation("fixture-TV", generation)
            .await
            .unwrap();
        let services = driver.services.lock().unwrap().clone();
        assert_eq!(services[0], "sync:");
        assert!(services[1].starts_with("shell:trap "));
        assert!(services[2].starts_with("localabstract:scrcpy_"));
        assert!(services.last().unwrap().starts_with("shell:rm -f -- "));
        assert!(driver
            .bindings
            .lock()
            .unwrap()
            .iter()
            .all(|binding| binding.serial == "fixture-TV"
                && binding.hardware_id == "fixture-hardware"));
    }

    #[tokio::test]
    async fn native_startup_failure_is_reported_before_any_input() {
        let driver = std::sync::Arc::new(NativeDriver {
            fail_binding: true,
            ..NativeDriver::default()
        });
        let state = AppState::new(
            driver.clone(),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let generation = state.begin_remote_generation("fixture-TV").await.unwrap();
        let started = state
            .ensure_remote_session_for_generation(
                state.adb_snapshot().await,
                &helper_fixture(),
                "fixture-TV",
                Some(generation),
            )
            .await;
        assert!(started
            .unwrap_err()
            .contains("fixture identity unavailable"));
        assert!(driver.services.lock().unwrap().is_empty());
        assert!(driver.control.lock().unwrap().is_empty());
        // The send_key command's shell fallback is still allowed for this request.
        state
            .validate_remote_generation("fixture-TV", generation)
            .await
            .unwrap();
    }

    async fn exercise_dispatch(
        forced: bool,
        startup_error: Option<&str>,
        write_error: Option<&str>,
    ) -> (Result<SendTextResult, String>, Vec<&'static str>) {
        let calls = std::sync::Mutex::new(Vec::new());
        let result = dispatch_remote_input(
            forced,
            async {
                calls.lock().unwrap().push("start");
                startup_error.map_or(Ok(()), |error| Err(error.to_string()))
            },
            || async {
                calls.lock().unwrap().push("write");
                match write_error {
                    Some(error) => Err(error.to_string()),
                    None => Ok(SendTextResult {
                        ok: true,
                        message: "Sent é漢字😀.".into(),
                        transport: "channel",
                    }),
                }
            },
            || async {
                calls.lock().unwrap().push("close");
            },
            || async {
                calls.lock().unwrap().push("shell");
                Ok(SendTextResult {
                    ok: true,
                    message: "Explicit or pre-send compatibility path.".into(),
                    transport: "shell",
                })
            },
        )
        .await;
        (result, calls.into_inner().unwrap())
    }

    #[tokio::test]
    async fn explicit_compatible_input_never_starts_or_writes_channel() {
        let (result, calls) = exercise_dispatch(true, None, None).await;
        assert_eq!(result.unwrap().transport, "shell");
        assert_eq!(calls, ["shell"]);
    }

    #[tokio::test]
    async fn startup_failure_can_use_same_driver_shell_before_any_input() {
        let (result, calls) = exercise_dispatch(false, Some("unavailable"), None).await;
        assert_eq!(result.unwrap().transport, "shell");
        assert_eq!(calls, ["start", "shell"]);
    }

    #[tokio::test]
    async fn channel_input_success_is_not_replayed() {
        let (result, calls) = exercise_dispatch(false, None, None).await;
        let result = result.unwrap();
        assert_eq!(result.transport, "channel");
        assert!(result.message.contains("é漢字😀"));
        assert_eq!(calls, ["start", "write"]);
    }

    #[tokio::test]
    async fn uncertain_partial_write_flush_or_key_up_never_replays_input() {
        for error in ["partial text write", "flush failed", "key-up failed"] {
            let (result, calls) = exercise_dispatch(false, None, Some(error)).await;
            let message = result.err().expect("must not claim input success");
            assert!(message.contains("outcome unknown"));
            assert!(message.contains("not resent"));
            assert!(message.contains(error));
            assert_eq!(calls, ["start", "write", "close"]);
        }
    }

    #[test]
    fn encodes_spaces_as_percent_s() {
        assert_eq!(
            encode_input_text("my wifi pass").unwrap(),
            "'my%swifi%spass'"
        );
    }

    #[test]
    fn quotes_shell_specials() {
        assert_eq!(encode_input_text("a$b`c\"d").unwrap(), "'a$b`c\"d'");
        // Single quote ends the quoted span, escapes, and reopens.
        assert_eq!(encode_input_text("it's").unwrap(), r"'it'\''s'");
    }

    #[test]
    fn rejects_unicode_control_and_empty() {
        // Also reached as an automatic fallback, so it must not name a mode
        // the user never turned on.
        let err = encode_input_text("naïve").unwrap_err();
        assert!(err.contains("typing over this connection only handles printable ASCII"));
        assert!(!err.contains("compatible mode"));
        assert!(encode_input_text("line\nbreak").is_err());
        assert!(encode_input_text("").is_err());
        assert!(encode_input_text(&"x".repeat(501)).is_err());
    }

    #[test]
    fn remote_keys_map_to_android_keycodes() {
        assert_eq!(keycode_for("up"), Some(19));
        assert_eq!(keycode_for("select"), Some(23));
        assert_eq!(keycode_for("back"), Some(4));
        assert_eq!(keycode_for("recents"), Some(187));
        assert_eq!(keycode_for("delete"), Some(67));
        assert_eq!(keycode_for("tab"), Some(61));
        assert_eq!(keycode_for("wakeup"), Some(224));
        assert_eq!(keycode_for("power"), Some(26));
        // No arbitrary keycodes from the frontend.
        assert_eq!(keycode_for("42"), None);
        assert_eq!(keycode_for(""), None);
    }

    /// What the built-in ADB engine returns at most for one shell command.
    const NATIVE_SHELL_OUTPUT_CAP: usize = 512 * 1024;

    struct ApkMockAdb {
        pm_path: String,
        files: std::collections::HashMap<String, Vec<u8>>,
        calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl crate::adb::AdbDriver for ApkMockAdb {
        async fn raw(&self, _: &[&str]) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            Err(crate::adb::AdbError::Transport("unused".into()))
        }

        async fn shell(&self, _: &str, cmd: &str) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            use base64::Engine as _;

            self.calls.lock().unwrap().push(cmd.to_string());
            if cmd == "getprop ro.serialno" {
                return Ok(crate::adb::AdbOutput {
                    stdout: "HW-SHIELD-1\n".into(),
                    stderr: String::new(),
                    exit_code: Some(0),
                });
            }
            if cmd.starts_with("pm path ") {
                return Ok(crate::adb::AdbOutput {
                    stdout: self.pm_path.clone(),
                    stderr: String::new(),
                    exit_code: Some(0),
                });
            }
            if cmd.contains("stat -c %s ") {
                let mut sections = Vec::new();
                for part in cmd.split("echo __SHIELDOPT_SEP__") {
                    let Some(idx) = part.find("stat -c %s ") else {
                        continue;
                    };
                    let after = &part[idx + "stat -c %s ".len()..];
                    let path = after
                        .split([';', ' ', '\n', ')'])
                        .next()
                        .unwrap_or("")
                        .trim();
                    if let Some(bytes) = self.files.get(path) {
                        sections.push(format!("{}\n__SHIELDOPT_STATUS__0\n", bytes.len()));
                    } else {
                        sections.push("\n__SHIELDOPT_STATUS__1\n".to_string());
                    }
                }
                return Ok(crate::adb::AdbOutput {
                    stdout: sections.join("__SHIELDOPT_SEP__\n"),
                    stderr: String::new(),
                    exit_code: Some(0),
                });
            }
            if let Some(rest) = cmd.strip_prefix("dd if=") {
                let mut parts = rest.split_whitespace();
                let path = parts.next().unwrap_or("");
                let mut skip = 0usize;
                let mut count = 0usize;
                for tok in parts {
                    if let Some(v) = tok.strip_prefix("skip=") {
                        skip = v.parse().unwrap_or(0);
                    } else if let Some(v) = tok.strip_prefix("count=") {
                        count = v.parse().unwrap_or(0);
                    }
                }
                let Some(data) = self.files.get(path) else {
                    return Ok(crate::adb::AdbOutput {
                        stdout: String::new(),
                        stderr: "missing".into(),
                        exit_code: Some(1),
                    });
                };
                let start = skip.saturating_mul(4096).min(data.len());
                let end = start
                    .saturating_add(count.saturating_mul(4096))
                    .min(data.len());
                let mut b64 = base64::engine::general_purpose::STANDARD.encode(&data[start..end]);
                b64.truncate(NATIVE_SHELL_OUTPUT_CAP);
                return Ok(crate::adb::AdbOutput {
                    stdout: b64,
                    stderr: String::new(),
                    exit_code: Some(0),
                });
            }
            Ok(crate::adb::AdbOutput {
                stdout: String::new(),
                stderr: "unexpected command".into(),
                exit_code: Some(1),
            })
        }
    }

    #[tokio::test]
    async fn get_app_icon_rejects_invalid_package_before_any_shell_call() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mock = ApkMockAdb {
            pm_path: String::new(),
            files: std::collections::HashMap::new(),
            calls: calls.clone(),
        };
        let state = AppState::new(
            std::sync::Arc::new(mock),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        for bad in ["", "bad;reboot", "$(id)", "com.example/.Main", "single"] {
            assert!(get_app_icon_impl(&state, "fixture-TV", bad).await.is_err());
        }
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_app_icon_reads_base_apk_adaptive_icon_and_background_color() {
        use crate::engine::apk_icon::tests::{
            build_adaptive_icon_axml, build_arsc, build_manifest_axml, build_zip, TestTypeChunk,
            TINY_PNG,
        };
        use base64::Engine as _;

        let manifest = build_manifest_axml(Some(0x7f0e_0000), None, None, None, None);
        let adaptive = build_adaptive_icon_axml(0x7f08_0001, Some(0xff12_3456), None);
        let arsc = build_arsc(
            &["res/ab.xml", "res/fg.png"],
            0x7f,
            &[
                TestTypeChunk {
                    type_id: 0x0e,
                    flags: 0,
                    density: 65534, // anydpi
                    entry_count: 1,
                    entries: vec![(0, 0x03, 0)],
                    compact_entries: false,
                },
                TestTypeChunk {
                    type_id: 0x08,
                    flags: 0,
                    density: 480, // xxhdpi
                    entry_count: 2,
                    entries: vec![(1, 0x03, 1)],
                    compact_entries: false,
                },
            ],
        );
        let apk = build_zip(&[
            ("AndroidManifest.xml", &manifest, true),
            ("resources.arsc", &arsc, false),
            ("res/ab.xml", &adaptive, true),
            ("res/fg.png", TINY_PNG, false),
        ]);
        let base_path = "/data/app/~~1/com.example.app/base.apk";
        let mut files = std::collections::HashMap::new();
        files.insert(base_path.to_string(), apk);
        let state = AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: format!("package:{base_path}\n"),
                files,
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let icon = get_app_icon_impl(&state, "fixture-TV", "com.example.app")
            .await
            .unwrap()
            .expect("icon extracted");
        assert_eq!(icon.package, "com.example.app");
        assert_eq!(icon.mime, "image/png");
        assert_eq!(icon.background.as_deref(), Some("#123456"));
        assert_eq!(
            icon.base64,
            base64::engine::general_purpose::STANDARD.encode(TINY_PNG)
        );
    }

    fn png_icon_app(package: &str, extra: &[(&str, &[u8], bool)]) -> AppState {
        use crate::engine::apk_icon::tests::{
            build_arsc, build_manifest_axml, build_zip, TestTypeChunk, TINY_PNG,
        };

        let manifest = build_manifest_axml(Some(0x7f0e_0000), None, None, None, None);
        let arsc = build_arsc(
            &["res/ab.png"],
            0x7f,
            &[TestTypeChunk {
                type_id: 0x0e,
                flags: 0,
                density: 480,
                entry_count: 1,
                entries: vec![(0, 0x03, 0)],
                compact_entries: false,
            }],
        );
        let mut entries: Vec<(&str, &[u8], bool)> = vec![
            ("AndroidManifest.xml", &manifest, true),
            ("resources.arsc", &arsc, false),
            ("res/ab.png", TINY_PNG, false),
        ];
        entries.extend_from_slice(extra);
        let path = format!("/data/app/~~1/{package}/base.apk");
        AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: format!("package:{path}\n"),
                files: std::iter::once((path, build_zip(&entries))).collect(),
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        )
    }

    #[tokio::test]
    async fn get_app_icon_reads_a_large_directory_within_the_shell_output_cap() {
        let names: Vec<String> = (0..9_000)
            .map(|i| format!("res/drawable-nodpi/unrelated_picture_{i:05}.bin"))
            .collect();
        let extra: Vec<(&str, &[u8], bool)> = names
            .iter()
            .map(|name| (name.as_str(), &b"x"[..], false))
            .collect();
        let state = png_icon_app("com.example.large", &extra);
        assert!(get_app_icon_impl(&state, "fixture-TV", "com.example.large")
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn get_app_icon_is_dropped_when_another_tv_answers() {
        let state = png_icon_app("com.example.app", &[]);
        let icon =
            |expected| get_app_icon_for_tv(&state, "fixture-TV", "com.example.app", expected);
        assert!(icon("HW-SHIELD-1").await.unwrap().is_some());
        assert!(icon("HW-OTHER-2").await.is_err());
        assert!(icon("unknown").await.is_err());
    }

    #[test]
    fn resolving_references_stops_at_the_lookup_and_path_limits() {
        use crate::engine::apk_icon::tests::{build_arsc, TestTypeChunk};

        // One icon that points at 200 other resources, each with its own picture.
        let paths: Vec<String> = (0..200).map(|i| format!("res/p{i}.png")).collect();
        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut types: Vec<TestTypeChunk> = (0..200)
            .map(|i| TestTypeChunk {
                type_id: 0x0e,
                flags: 0,
                density: 480,
                entry_count: 1,
                entries: vec![(0, 0x01, 0x7f08_0000 + i)],
                compact_entries: false,
            })
            .collect();
        types.push(TestTypeChunk {
            type_id: 0x08,
            flags: 0,
            density: 480,
            entry_count: 200,
            entries: (0..200u16).map(|i| (i, 0x03, u32::from(i))).collect(),
            compact_entries: false,
        });
        let arscs = vec![(0, build_arsc(&path_refs, 0x7f, &types))];
        let resolved = resolve_across_arscs(&arscs, &[0x7f0e_0000]);
        assert_eq!(resolved.rasters.len(), MAX_RASTER_PATHS);
        assert_eq!(resolved.rasters[0].1, "res/p0.png");
    }

    #[tokio::test]
    async fn get_app_icon_resolves_density_split_apk_icon_from_base_manifest() {
        use crate::engine::apk_icon::tests::{
            build_arsc, build_manifest_axml, build_zip, TestTypeChunk, TINY_PNG, TINY_WEBP,
        };
        use base64::Engine as _;

        let manifest = build_manifest_axml(Some(0x7f0e_0000), None, None, None, None);
        let base_arsc = build_arsc(
            &["res/mdpi.png"],
            0x7f,
            &[TestTypeChunk {
                type_id: 0x0e,
                flags: 0,
                density: 160,
                entry_count: 1,
                entries: vec![(0, 0x03, 0)],
                compact_entries: false,
            }],
        );
        let split_arsc = build_arsc(
            &["res/xxhdpi.webp"],
            0x7f,
            &[TestTypeChunk {
                type_id: 0x0e,
                flags: 0x02, // FLAG_OFFSET16
                density: 480,
                entry_count: 1,
                entries: vec![(0, 0x03, 0)],
                compact_entries: false,
            }],
        );
        let base_apk = build_zip(&[
            ("AndroidManifest.xml", &manifest, true),
            ("resources.arsc", &base_arsc, false),
            ("res/mdpi.png", TINY_PNG, false),
        ]);
        let split_apk = build_zip(&[
            ("resources.arsc", &split_arsc, false),
            ("res/xxhdpi.webp", TINY_WEBP, false),
        ]);
        let base_path = "/data/app/~~1/com.example.split/base.apk";
        let split_path = "/data/app/~~1/com.example.split/split_config.xxhdpi.apk";
        let mut files = std::collections::HashMap::new();
        files.insert(base_path.to_string(), base_apk);
        files.insert(split_path.to_string(), split_apk);
        let state = AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: format!("package:{base_path}\npackage:{split_path}\n"),
                files,
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        let icon = get_app_icon_impl(&state, "fixture-TV", "com.example.split")
            .await
            .unwrap()
            .expect("split icon extracted");
        assert_eq!(icon.mime, "image/webp");
        assert_eq!(icon.background, None);
        assert_eq!(
            icon.base64,
            base64::engine::general_purpose::STANDARD.encode(TINY_WEBP)
        );
    }

    #[tokio::test]
    async fn get_app_icon_degrades_to_none_for_missing_corrupt_or_oversized_icon() {
        use crate::engine::apk_icon::tests::{
            build_arsc, build_manifest_axml, build_zip, TestTypeChunk, TINY_PNG,
        };
        use crate::engine::apk_icon::MAX_ICON_BYTES;

        // Missing package.
        let state = AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: String::new(),
                files: std::collections::HashMap::new(),
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        assert_eq!(
            get_app_icon_impl(&state, "fixture-TV", "com.example.missing")
                .await
                .unwrap(),
            None
        );

        // Corrupt APK.
        let bad_path = "/data/app/~~1/com.example.bad/base.apk";
        let mut files = std::collections::HashMap::new();
        files.insert(bad_path.to_string(), vec![0u8; 64]);
        let state = AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: format!("package:{bad_path}\n"),
                files,
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        assert_eq!(
            get_app_icon_impl(&state, "fixture-TV", "com.example.bad")
                .await
                .unwrap(),
            None
        );

        // Oversized icon payload.
        let mut huge_png = TINY_PNG.to_vec();
        huge_png.resize(MAX_ICON_BYTES + 1, 0);
        let manifest = build_manifest_axml(Some(0x7f0e_0000), None, None, None, None);
        let arsc = build_arsc(
            &["res/mipmap-xxhdpi/ic_launcher.png"],
            0x7f,
            &[TestTypeChunk {
                type_id: 0x0e,
                flags: 0,
                density: 480,
                entry_count: 1,
                entries: vec![(0, 0x03, 0)],
                compact_entries: false,
            }],
        );
        let huge_apk = build_zip(&[
            ("AndroidManifest.xml", &manifest, true),
            ("resources.arsc", &arsc, false),
            ("res/mipmap-xxhdpi/ic_launcher.png", &huge_png, false),
        ]);
        let huge_path = "/data/app/~~1/com.example.huge/base.apk";
        let mut files = std::collections::HashMap::new();
        files.insert(huge_path.to_string(), huge_apk);
        let state = AppState::new(
            std::sync::Arc::new(ApkMockAdb {
                pm_path: format!("package:{huge_path}\n"),
                files,
                calls: std::sync::Arc::default(),
            }),
            crate::engine::AppListBundle::default(),
            std::env::temp_dir(),
        );
        assert_eq!(
            get_app_icon_impl(&state, "fixture-TV", "com.example.huge")
                .await
                .unwrap(),
            None
        );
    }
}
