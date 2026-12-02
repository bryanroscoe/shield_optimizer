//! More › Unreviewed system apps › Send to developer.
//!
//! The phone records preinstalled packages the app catalog doesn't cover.
//! [`prepare_app_review`] checks the records the user is looking at and
//! writes the exact report text (package ids, why each was recorded, the app
//! and registry versions, the TV's device family and Android release) and
//! keeps it. [`send_app_review`] uploads that same text by id, so what the
//! preview showed is what goes. Nothing is sent until the user presses Send,
//! whether or not automatic reports are on.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use atv_optimizer_core::commands::AppState;
use atv_optimizer_core::engine::app_review::{app_review_text, AppReviewRecord};
use atv_optimizer_core::engine::bug_report::{self, UploadKind, UploadMeta};
use atv_optimizer_core::engine::telemetry::format_support_id;
use atv_optimizer_core::telemetry::post_upload;
use serde::Serialize;
use tauri::State;

const EXPIRED: &str = "App report failed: the records changed. Review them again, then press Send.";
const UNAVAILABLE: &str = "Sending isn't available in this build.";

/// The report as the preview shows it, with what travels alongside it.
#[derive(Debug, Serialize)]
pub struct AppReviewPreview {
    /// What Send names to upload this text. 0 when this build can't send.
    pub id: u64,
    pub text: String,
    pub bytes: usize,
    /// False in a build with no upload endpoint: the preview still works.
    pub sendable: bool,
    /// The short Support ID the upload is filed under (the full install id
    /// is sent).
    pub support_id: Option<String>,
    pub app_version: String,
    pub os: String,
    pub reports_enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct AppReviewResult {
    pub support_id: String,
    pub report_id: Option<u64>,
    pub records: usize,
}

#[derive(Default)]
pub struct PreparedAppReview {
    current: Mutex<Option<(u64, String, usize)>>,
    next_id: AtomicU64,
}

/// `prepare_app_review` — check `records` and write the text Send would
/// upload. Refuses records outside the shape instead of repairing them.
/// Nothing is sent.
#[tauri::command]
pub fn prepare_app_review(
    state: State<'_, AppState>,
    prepared: State<'_, PreparedAppReview>,
    records: Vec<AppReviewRecord>,
    truncated: bool,
) -> Result<AppReviewPreview, String> {
    let (text, count) = app_review_text(&records, truncated)?;
    let telemetry = &state.telemetry;
    let settings = telemetry.settings();
    let target = telemetry.upload_target();
    let id = match target {
        Some(_) => prepared.next_id.fetch_add(1, Ordering::Relaxed) + 1,
        None => 0,
    };
    if let Ok(mut current) = prepared.current.lock() {
        *current = target.as_ref().map(|_| (id, text.clone(), count));
    }
    Ok(AppReviewPreview {
        id,
        bytes: text.len(),
        sendable: target.is_some(),
        support_id: target.as_ref().map(|t| format_support_id(&t.install_id)),
        app_version: target.as_ref().map_or_else(
            || env!("CARGO_PKG_VERSION").to_string(),
            |t| t.app_version.clone(),
        ),
        os: target.as_ref().map_or_else(String::new, |t| t.os.clone()),
        reports_enabled: settings.enabled,
        text,
    })
}

/// `send_app_review` — upload the prepared text `id` under the current
/// install id. The user pressed Send, so this runs whether or not automatic
/// reports are on. A refused upload keeps the text, so trying again sends
/// the same one.
#[tauri::command]
pub async fn send_app_review(
    state: State<'_, AppState>,
    prepared: State<'_, PreparedAppReview>,
    id: u64,
) -> Result<AppReviewResult, String> {
    let telemetry = state.telemetry.clone();
    let (Some(target), Some(client)) = (telemetry.upload_target(), telemetry.http_client()) else {
        return Err(UNAVAILABLE.to_string());
    };
    let (text, count) = {
        let current = prepared.current.lock().map_err(|_| EXPIRED.to_string())?;
        match current.as_ref() {
            Some((current_id, text, count)) if *current_id == id => (text.clone(), *count),
            _ => return Err(EXPIRED.to_string()),
        }
    };
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let meta = UploadMeta {
        install_id: &target.install_id,
        app: target.app,
        app_version: &target.app_version,
        os: &target.os,
        ts: &ts,
        reports_enabled: telemetry.settings().enabled,
    };
    let body = bug_report::apps_body(&meta, &text)?;
    let body = serde_json::to_string(&body).map_err(|e| format!("App report failed: {e}"))?;
    let receipt = post_upload(&client, &target.url, UploadKind::Apps, body).await?;
    tracing::info!(records = count, "app report sent to the developer");
    if let Ok(mut current) = prepared.current.lock() {
        if current
            .as_ref()
            .is_some_and(|(current_id, ..)| *current_id == id)
        {
            *current = None;
        }
    }
    Ok(AppReviewResult {
        support_id: target.install_id,
        report_id: receipt.id,
        records: count,
    })
}
