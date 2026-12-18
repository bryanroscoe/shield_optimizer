//! Unreviewed preinstalled apps a user chooses to send the developer
//! (phone app, More › Unreviewed system apps › Send).
//!
//! Pure: checks the records and writes the report text. The text is the
//! collector's export shape (`schema_version: 1`, what
//! `tools/registry-triage` reads) cut down to the package id, why it was
//! recorded, the app and registry versions, the TV's device family and its
//! Android release. No timestamps, counts, serials, addresses, names or
//! user-installed apps: the phone only records packages the TV reported as
//! preinstalled, and nothing else fits these fields.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::bug_report::MOBILE_TEXT_MAX_BYTES;
use super::launcher::is_valid_package_name;

/// The most records one report carries; the phone keeps no more than this.
pub const MAX_RECORDS: usize = 200;
pub const REPORT_SCHEMA_VERSION: u32 = 1;

const REASONS: &[&str] = &[
    "uncatalogued_package",
    "unknown_safety_classification",
    "safety_lookup_unavailable",
];
const FAMILIES: &[&str] = &["shield", "google_tv", "android_tv", "unknown"];

/// One record as the phone hands it over.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppReviewRecord {
    pub token: String,
    pub reason: String,
    pub app_version: String,
    pub registry_version: Option<String>,
    pub device_family: Option<String>,
    pub device_os: Option<String>,
}

#[derive(Serialize)]
struct ReportRecord<'a> {
    kind: &'static str,
    token: &'a str,
    reason: &'a str,
    app_version: &'a str,
    registry_version: Option<&'a str>,
    device_family: Option<&'a str>,
    device_os: Option<&'a str>,
}

#[derive(Serialize)]
struct Report<'a> {
    schema_version: u32,
    truncated: bool,
    records: Vec<&'a ReportRecord<'a>>,
}

fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '_' | '-'))
}

/// An Android release number as `ro.build.version.release` gives it: `9`,
/// `11`, `8.0.0`, `7.1.2`. Nothing else, so the field can't carry text.
pub fn valid_device_os(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() <= 3
        && parts
            .iter()
            .all(|p| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

fn check(record: &AppReviewRecord) -> Result<(), String> {
    let bad = |what: &str| Err(format!("App report has an invalid {what}."));
    if record.token.len() > 255 || !is_valid_package_name(&record.token) {
        return bad("package name");
    }
    if !REASONS.contains(&record.reason.as_str()) {
        return bad("reason");
    }
    if !valid_version(&record.app_version) {
        return bad("app version");
    }
    if record
        .registry_version
        .as_deref()
        .is_some_and(|v| !valid_version(v))
    {
        return bad("registry version");
    }
    if record
        .device_family
        .as_deref()
        .is_some_and(|f| !FAMILIES.contains(&f))
    {
        return bad("device family");
    }
    if record
        .device_os
        .as_deref()
        .is_some_and(|v| !valid_device_os(v))
    {
        return bad("Android version");
    }
    Ok(())
}

/// The report text Send uploads, pretty-printed so the preview reads well,
/// and how many records it holds. Refuses an empty or oversized report and
/// any record outside the shape, rather than repairing it. Repeats are sent
/// once. Records come oldest first: when the text would pass the upload cap
/// ([`MOBILE_TEXT_MAX_BYTES`]), the oldest are left out and `truncated` is
/// set, so Send never builds a report the server refuses.
pub fn app_review_text(
    records: &[AppReviewRecord],
    truncated: bool,
) -> Result<(String, usize), String> {
    if records.is_empty() {
        return Err("There are no records to send.".to_string());
    }
    if records.len() > MAX_RECORDS {
        return Err(format!("App report has more than {MAX_RECORDS} records."));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(records.len());
    for record in records {
        check(record)?;
        if !seen.insert(record) {
            continue;
        }
        out.push(ReportRecord {
            kind: "installed_package",
            token: &record.token,
            reason: &record.reason,
            app_version: &record.app_version,
            registry_version: record.registry_version.as_deref(),
            device_family: record.device_family.as_deref(),
            device_os: record.device_os.as_deref(),
        });
    }
    let render = |start: usize| {
        serde_json::to_string_pretty(&Report {
            schema_version: REPORT_SCHEMA_VERSION,
            truncated: truncated || start > 0,
            records: out[start..].iter().collect(),
        })
        .map_err(|e| format!("App report failed: {e}"))
    };
    let text = render(0)?;
    if text.len() <= MOBILE_TEXT_MAX_BYTES {
        return Ok((text, out.len()));
    }
    // Fewer records only ever shrink the text: find the fewest to leave out.
    let (mut fits, mut too_big) = (out.len() - 1, 0);
    while fits - too_big > 1 {
        let mid = too_big + (fits - too_big) / 2;
        if render(mid)?.len() <= MOBILE_TEXT_MAX_BYTES {
            fits = mid;
        } else {
            too_big = mid;
        }
    }
    let text = render(fits)?;
    if text.len() > MOBILE_TEXT_MAX_BYTES {
        return Err("App report failed: the report is too large to send.".to_string());
    }
    Ok((text, out.len() - fits))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(token: &str) -> AppReviewRecord {
        AppReviewRecord {
            token: token.to_string(),
            reason: "uncatalogued_package".to_string(),
            app_version: "0.1.8".to_string(),
            registry_version: None,
            device_family: Some("google_tv".to_string()),
            device_os: Some("12".to_string()),
        }
    }

    #[test]
    fn writes_the_export_shape_with_only_the_allowed_fields() {
        let (text, count) = app_review_text(
            &[
                record("com.android.hotwordenrollment.okgoogle"),
                record("com.android.hotwordenrollment.okgoogle"),
                record("com.vendor.tvservice"),
            ],
            false,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["truncated"], false);
        let records = value["records"].as_array().unwrap();
        assert_eq!(records.len(), 2, "repeats are sent once");
        assert_eq!(count, 2);
        let mut keys: Vec<&str> = records[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "app_version",
                "device_family",
                "device_os",
                "kind",
                "reason",
                "registry_version",
                "token"
            ]
        );
        assert_eq!(records[0]["kind"], "installed_package");
        assert_eq!(records[0]["registry_version"], serde_json::Value::Null);
    }

    #[test]
    fn refuses_anything_outside_the_shape() {
        let cases: &[fn(&mut AppReviewRecord)] = &[
            |r| r.token = "192.168.1.5:5555".into(),
            |r| r.token = "single".into(),
            |r| r.token = "com.example/evil".into(),
            |r| r.token = format!("com.{}", "a".repeat(260)),
            |r| r.reason = "process_not_resolved".into(),
            |r| r.reason = "user_report_other".into(),
            |r| r.app_version = "1.0 beta".into(),
            |r| r.registry_version = Some(String::new()),
            |r| r.device_family = Some("fire_tv".into()),
            |r| r.device_os = Some("11; serial=abc".into()),
            |r| r.device_os = Some("VanillaIceCream".into()),
            |r| r.device_os = Some("[x](https://evil.example)".into()),
            |r| r.device_os = Some("123".into()),
            |r| r.device_os = Some("1.2.3.4".into()),
            |r| r.device_os = Some("1..2".into()),
            |r| r.device_os = Some(String::new()),
        ];
        for mutate in cases {
            let mut r = record("com.example.ok");
            mutate(&mut r);
            assert!(
                app_review_text(std::slice::from_ref(&r), false).is_err(),
                "{r:?}"
            );
        }
        assert!(app_review_text(&[], false).is_err());
        let many: Vec<_> = (0..=MAX_RECORDS)
            .map(|i| record(&format!("com.example.p{i}")))
            .collect();
        assert!(app_review_text(&many, true).is_err());
        assert!(app_review_text(&many[..MAX_RECORDS], true).is_ok());
    }

    #[test]
    fn android_releases_the_tv_reports_are_accepted() {
        for os in ["9", "11", "14", "8.0.0", "7.1.2", "10.0"] {
            assert!(valid_device_os(os), "{os}");
            let mut r = record("com.example.ok");
            r.device_os = Some(os.to_string());
            assert!(app_review_text(&[r], false).is_ok(), "{os}");
        }
    }

    #[test]
    fn leaves_out_the_oldest_records_to_fit_the_upload_cap() {
        let long = |i: usize| {
            let mut r = record(&format!("com.{}.p{i:03}", "a".repeat(240)));
            r.registry_version = Some("2026.12.01-build+abcdefghijklm".into());
            r
        };
        let all: Vec<_> = (0..MAX_RECORDS).map(long).collect();
        let (text, count) = app_review_text(&all, false).unwrap();
        assert!(text.len() <= MOBILE_TEXT_MAX_BYTES, "{}", text.len());
        assert!(count < MAX_RECORDS, "this many long names can't all fit");
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["truncated"], true);
        let records = value["records"].as_array().unwrap();
        assert_eq!(records.len(), count);
        assert_eq!(records.last().unwrap()["token"], all.last().unwrap().token);
        assert_eq!(
            records[0]["token"],
            all[MAX_RECORDS - count].token,
            "only the oldest go"
        );
        let (one_more, _) = app_review_text(&all[MAX_RECORDS - count - 1..], false).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&one_more).unwrap()["records"]
                .as_array()
                .unwrap()
                .len(),
            count,
            "as many as fit"
        );

        let (small, small_count) = app_review_text(&all[..10], false).unwrap();
        assert_eq!(small_count, 10);
        assert!(small.contains("\"truncated\": false"));
    }

    #[test]
    fn extra_fields_from_the_phone_are_refused_not_passed_on() {
        let raw = r#"{"token":"com.example.ok","reason":"uncatalogued_package","app_version":"0.1.8",
            "registry_version":null,"device_family":"shield","device_os":"11","serial":"0323"}"#;
        assert!(serde_json::from_str::<AppReviewRecord>(raw).is_err());
    }
}
