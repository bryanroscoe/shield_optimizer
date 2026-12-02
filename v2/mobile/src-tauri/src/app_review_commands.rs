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

/// The prepared text, its record count and the install id the preview
/// showed as the Support ID.
struct Prepared {
    id: u64,
    text: String,
    count: usize,
    install_id: String,
}
const UNAVAILABLE: &str = "Sending isn't available in this build.";

/// The report as the preview shows it, with what travels alongside it.
#[derive(Debug, Serialize)]
pub struct AppReviewPreview {
    /// What Send names to upload this text. 0 when this build can't send.
    pub id: u64,
    pub text: String,
    pub bytes: usize,
    /// How many records the text holds. Fewer than were handed over when
    /// the oldest were left out to fit the upload limit.
    pub records: usize,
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
    current: Mutex<Option<Prepared>>,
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
        *current = target.as_ref().map(|t| Prepared {
            id,
            text: text.clone(),
            count,
            install_id: t.install_id.clone(),
        });
    }
    Ok(AppReviewPreview {
        id,
        bytes: text.len(),
        records: count,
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
/// the same one. If the install id changed since the preview (reports were
/// reset), the Support ID it showed is no longer the one sent, so this
/// refuses and the user reviews again.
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
            Some(p) if p.id == id && p.install_id == target.install_id => (p.text.clone(), p.count),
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
        if current.as_ref().is_some_and(|p| p.id == id) {
            *current = None;
        }
    }
    Ok(AppReviewResult {
        support_id: target.install_id,
        report_id: receipt.id,
        records: count,
    })
}

#[cfg(test)]
mod tests {
    /// Report a bug › Email opens `mailto:` with a query. The opener scope is a
    /// glob, where a bare `?` is any character: the entry must allow the
    /// support address with a query and nothing that merely starts like it.
    #[test]
    fn the_mailto_scope_allows_only_the_support_address() {
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let patterns: Vec<glob::Pattern> = caps["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["identifier"] == "opener:allow-open-url")
            .flat_map(|p| p["allow"].as_array().unwrap().iter())
            .filter_map(|e| e["url"].as_str())
            .filter(|u| u.starts_with("mailto:"))
            .map(|u| glob::Pattern::new(u).unwrap())
            .collect();
        assert!(!patterns.is_empty());
        let allowed = |url: &str| patterns.iter().any(|p| p.matches(url));
        assert!(allowed(
            "mailto:bryanroscoe+atv@gmail.com?subject=ATV%20Optimizer&body=hi"
        ));
        for url in [
            "mailto:bryanroscoe+atv@gmail.com.evil.example?subject=x",
            "mailto:bryanroscoe+atv@gmail.comX?subject=x",
            "mailto:bryanroscoe+atv@gmail.com,someone@evil.example?subject=x",
            "mailto:someone@evil.example?subject=x",
            "mailto:bryanroscoe+atv@gmail.co?subject=x",
        ] {
            assert!(!allowed(url), "{url}");
        }
    }
}
