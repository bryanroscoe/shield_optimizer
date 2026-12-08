//! Device support tiers: how well this app is known to work on a TV.
//!
//! Pure. The rules are data (`crates/core/data/device-support.json`, or a
//! validated copy fetched by the host layer); this module only parses and
//! matches them against what a device reported about itself.
//!
//! A tier is informational. Nothing here feeds `engine::safety`: a
//! `fully_supported` TV gets exactly the same do-not-disable gates as an
//! `unknown` one, and `not_supported` never blocks a recovery or enable path.
//!
//! The identity rule applies: only properties the device actually reported
//! can match. An unauthorized or unreadable device has no properties, so it
//! is `unknown` and the app claims nothing about it.

use serde::{Deserialize, Serialize};

use super::types::DeviceProperties;

/// The only rules schema this build understands.
pub const SUPPORT_SCHEMA: u32 = 1;
/// A note is one short line in a badge tooltip or banner.
pub const MAX_NOTE_CHARS: usize = 200;
/// Generous for a hand-maintained list; bounds a hostile or broken download.
pub const MAX_RULES: usize = 500;
/// The Worker's cap on one match value (docs/DEVICE-SUPPORT.md).
pub const MAX_MATCH_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportTier {
    #[default]
    Unknown,
    NotSupported,
    Beta,
    Supported,
    FullySupported,
}

impl SupportTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NotSupported => "not_supported",
            Self::Beta => "beta",
            Self::Supported => "supported",
            Self::FullySupported => "fully_supported",
        }
    }
}

/// Every present field must match. Unknown fields are rejected so a newer
/// rule file using a matcher this build doesn't know fails validation (and
/// falls back to the embedded rules) instead of matching more TVs than its
/// author meant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportMatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

/// Unknown fields are rejected on purpose: a document this build cannot fully
/// understand falls back to the bundled tiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportRule {
    #[serde(rename = "match")]
    pub matcher: SupportMatch,
    pub tier: SupportTier,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportRules {
    pub schema: u32,
    #[serde(default)]
    pub updated: String,
    pub rules: Vec<SupportRule>,
}

/// What the UI shows for one device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportInfo {
    pub tier: SupportTier,
    /// The matching rule's note. `None` for `unknown`: there is nothing to
    /// say yet, and the UI supplies its own "not verified" line.
    #[serde(default)]
    pub note: Option<String>,
}

fn present(field: &Option<String>) -> Option<&str> {
    field.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl SupportMatch {
    fn is_empty(&self) -> bool {
        present(&self.manufacturer).is_none()
            && present(&self.brand).is_none()
            && present(&self.model_prefix).is_none()
            && present(&self.device).is_none()
    }

    fn matches(&self, props: &DeviceProperties) -> bool {
        // `ro.*` props that read as empty or the literal "unknown" were not
        // reported, and a field that wasn't reported can't satisfy a rule.
        fn reported(value: &str) -> Option<&str> {
            let v = value.trim();
            (!v.is_empty() && !v.eq_ignore_ascii_case("unknown")).then_some(v)
        }
        let exact = |want: &Option<String>, got: &str| match present(want) {
            None => true,
            Some(w) => reported(got).is_some_and(|g| g.eq_ignore_ascii_case(w)),
        };
        let prefix_ok = match present(&self.model_prefix) {
            None => true,
            Some(p) => reported(&props.model).is_some_and(|m| {
                m.len() >= p.len()
                    && m.is_char_boundary(p.len())
                    && m[..p.len()].eq_ignore_ascii_case(p)
            }),
        };
        !self.is_empty()
            && exact(&self.manufacturer, &props.manufacturer)
            && exact(&self.brand, &props.brand)
            && exact(&self.device, &props.device_codename)
            && prefix_ok
    }
}

/// Parse and validate a rules document. Any problem rejects the whole
/// document; the caller keeps whatever rules it already had.
pub fn parse_support_rules(json: &str) -> Result<SupportRules, String> {
    let rules: SupportRules =
        serde_json::from_str(json).map_err(|e| format!("support rules: {e}"))?;
    if rules.schema != SUPPORT_SCHEMA {
        return Err(format!(
            "support rules: schema {} is not {SUPPORT_SCHEMA}",
            rules.schema
        ));
    }
    if rules.rules.len() > MAX_RULES {
        return Err(format!("support rules: more than {MAX_RULES} rules"));
    }
    if !rules.updated.trim().is_empty() && support_rules_date(&rules.updated).is_none() {
        return Err(format!(
            "support rules: updated {:?} is not a YYYY-MM-DD date or timestamp",
            rules.updated
        ));
    }
    for (i, rule) in rules.rules.iter().enumerate() {
        if rule.matcher.is_empty() {
            return Err(format!("support rules: rule {i} matches every device"));
        }
        let m = &rule.matcher;
        for value in [&m.manufacturer, &m.brand, &m.model_prefix, &m.device]
            .into_iter()
            .flatten()
        {
            if value.chars().count() > MAX_MATCH_CHARS || value.trim() != value {
                return Err(format!(
                    "support rules: rule {i} match values must be at most {MAX_MATCH_CHARS} \
                     characters with no surrounding whitespace"
                ));
            }
        }
        let note = rule.note.trim();
        if note.is_empty() || note.chars().count() > MAX_NOTE_CHARS {
            return Err(format!(
                "support rules: rule {i} note must be 1-{MAX_NOTE_CHARS} characters"
            ));
        }
    }
    Ok(rules)
}

/// The calendar date of a rules document's `updated`: a zero-padded
/// `YYYY-MM-DD` (the bundled file) or an RFC 3339 timestamp starting with one
/// (what the report server serves). `None` for anything else.
pub fn support_rules_date(updated: &str) -> Option<chrono::NaiveDate> {
    let updated = updated.trim();
    let day = updated.get(..10)?;
    let date = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    if date.format("%Y-%m-%d").to_string() != day {
        return None;
    }
    let rest = &updated[10..];
    (rest.is_empty()
        || (rest.starts_with('T') && chrono::DateTime::parse_from_rfc3339(updated).is_ok()))
    .then_some(date)
}

/// First matching rule wins. `None` properties (the device couldn't be
/// queried) are always `unknown`.
pub fn classify_support(props: Option<&DeviceProperties>, rules: &SupportRules) -> SupportInfo {
    let Some(props) = props else {
        return SupportInfo::default();
    };
    rules
        .rules
        .iter()
        .find(|rule| rule.matcher.matches(props))
        .map(|rule| SupportInfo {
            tier: rule.tier,
            note: Some(rule.note.trim().to_string()),
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const EMBEDDED: &str = include_str!("../../data/device-support.json");

    fn embedded() -> SupportRules {
        parse_support_rules(EMBEDDED).expect("embedded rules parse")
    }

    fn props(manufacturer: &str, brand: &str, model: &str, device: &str) -> DeviceProperties {
        DeviceProperties {
            manufacturer: manufacturer.into(),
            brand: brand.into(),
            model: model.into(),
            device_codename: device.into(),
            ..Default::default()
        }
    }

    #[test]
    fn shield_fixture_is_fully_supported() {
        // Strings from tests/fixtures/devices/shield-tv-pro/getprop.txt.
        let p = props("NVIDIA", "NVIDIA", "SHIELD Android TV", "mdarcy");
        let info = classify_support(Some(&p), &embedded());
        assert_eq!(info.tier, SupportTier::FullySupported);
        assert!(info.note.is_some());
    }

    #[test]
    fn tcl_is_beta() {
        let p = props("TCL", "TCL", "QM7L Pro", "x");
        assert_eq!(
            classify_support(Some(&p), &embedded()).tier,
            SupportTier::Beta
        );
    }

    #[test]
    fn device_report_beta_promotions_match_their_exact_strings() {
        // Manufacturer, model and device from the 2026-11-09 Device support
        // report (#273), every row it suggested moving from unknown to beta.
        let rows = [
            ("Google", "Google TV Streamer", "kirkwood"),
            ("onn", "onn 4K Pro Streaming Device", "jarvis2"),
            ("onn", "onn. Streaming Device 4K pro", "SNA"),
            ("Google", "Chromecast", "sabrina"),
            ("Sony", "BRAVIA 4K GB ATV3", "BRAVIA_ATV3_4K"),
            ("Xiaomi", "MIBOX4", "oneday"),
            ("Xiaomi", "MiTV-AFMU0", "twilight"),
            ("SEI Robotics", "Box R 4K Plus", "YYJ"),
            ("Xiaomi", "MiTV-AYFR0", "soul"),
            ("Xiaomi", "MiTV-MOOQ0", "croods"),
            ("Xiaomi", "MiTV-MOOQ1", "tarzan"),
            ("Xiaomi", "MIBOX3", "once"),
            ("Xiaomi", "MiTV-AESP0", "aquaman"),
            ("Google", "W2", "p281"),
            ("Sony", "BRAVIA VH1", "BRAVIA_VH1"),
            ("onn", "onn. 4K Streaming Box", "YOC"),
        ];
        let rules = embedded();
        for (manufacturer, model, device) in rows {
            let info = classify_support(Some(&props(manufacturer, "", model, device)), &rules);
            assert_eq!(
                info.tier,
                SupportTier::Beta,
                "{manufacturer} {model} {device}"
            );
            assert!(info.note.is_some(), "{manufacturer} {model} {device}");
        }
    }

    #[test]
    fn device_report_beta_promotions_2026_12_01_match_their_exact_strings() {
        // Manufacturer, model and device from the 2026-12-01 Device support
        // report (#273), every clean unknown -> beta row (excluding redacted
        // `<id>` rows such as Amazon / <id> / karat).
        let rows = [
            ("Google", "Chromecast HD", "boreal"),
            ("onn", "onn. 4K Plus Streaming", "coffey"),
            ("Xiaomi", "MiTV-AFKR0", "jaws"),
            ("Sony", "BRAVIA 4K VH2", "BRAVIA_VH2"),
            ("Sony", "BRAVIA 4K UR3", "BRAVIA_UR3"),
            ("Haier", "Haier Android TV FF Pro", "daan"),
            ("onn", "onn 4K Streaming Device", "wayne"),
            ("Changhong", "AI PONT", "ikebukuro"),
            ("Hisense", "SmartTV 4K FFM", "hengshan"),
            ("Changhong", "AI PONT", "longshan"),
            ("SkyworthDigital", "4K Android TV Box", "YYC"),
            ("Xiaomi", "MiTV-MSSP2", "volver"),
            ("Xiaomi", "MiTV-MOSR1", "hermano"),
            ("Sony", "BRAVIA 4K AE2", "BRAVIA_AE2"),
            ("Xiaomi", "MiTV-AFMU1", "twilight"),
            ("Hisense", "SmartTV 4K", "songshan"),
            ("SEI Robotics", "RT-G2 Next", "HPH"),
            ("Xiaomi", "MiTV-MZTU1", "stepup"),
            ("Xiaomi", "MiTV-MSSP3", "machuca"),
            ("Expressluck", "Apollo Premium4K TV", "marina"),
            ("TPV", "Philips Google TV TA1", ""),
            ("Xiaomi", "MiTV-MOSR4", "irobot"),
            ("Haier", "Haier Android TV DVB", "dupont"),
            ("Xiaomi", "MiTV-MOOR4", "venom"),
            ("onn", "onn. Full HD Streaming Device", "XNA"),
        ];
        let rules = embedded();
        for (manufacturer, model, device) in rows {
            let info = classify_support(Some(&props(manufacturer, "", model, device)), &rules);
            assert_eq!(
                info.tier,
                SupportTier::Beta,
                "{manufacturer} {model} {device}"
            );
            assert!(info.note.is_some(), "{manufacturer} {model} {device}");
        }
    }

    #[test]
    fn telemetry_beta_promotions_2026_12_07_match_their_exact_strings() {
        // Manufacturer, model and device as TVs reported them in raw
        // telemetry, 2026-11-07 to 2026-12-07 (PR #478). Philips TPM191E's
        // codename was redacted, so its rule has no device.
        let rows = [
            ("Sony", "BRAVIA 4K VH22", "BRAVIA_VH22"),
            ("Philips", "TPM191E", ""),
            ("Sony", "BRAVIA 4K GB", "BRAVIA_ATV2"),
            ("Expressluck", "Thomson TV", "guandu"),
            ("Haier", "Haier Android TV DVB2K", "broadway"),
            ("Hisense", "HiSmartTV A4", "xiaoyushan"),
            ("KTC", "2K SMART TV", "jagalchi"),
        ];
        let rules = embedded();
        for (manufacturer, model, device) in rows {
            let info = classify_support(Some(&props(manufacturer, "", model, device)), &rules);
            assert_eq!(
                info.tier,
                SupportTier::Beta,
                "{manufacturer} {model} {device}"
            );
            assert!(info.note.is_some(), "{manufacturer} {model} {device}");
        }
    }

    #[test]
    fn device_report_rows_left_out_of_beta_stay_unknown() {
        // Rows from the 2026-12-01 report that did not qualify for beta, and
        // the 2026-12-07 rows held back once every old launcher failure
        // without a reason counts against the TV, keep claiming nothing.
        let rows = [
            ("Xiaomi", "MiTV-MSSP1", "nino"),
            ("Google", "Pixel 11 Pro XL", "kodiak"),
            ("Xiaomi", "MiTV-MSSP0", "amelie"),
            ("Amazon", "<id>", "karat"),
            ("Sony", "BRAVIA 4K VH21", "BRAVIA_VH21"),
            ("Xiaomi", "MiTV-MOOR2", "venom"),
            ("Sony", "BRAVIA 4K AE1", "BRAVIA_AE_M6L"),
            ("Sony", "BRAVIA 4K 2015", "SVP-DTV15"),
        ];
        let rules = embedded();
        for (manufacturer, model, device) in rows {
            let info = classify_support(Some(&props(manufacturer, "", model, device)), &rules);
            assert_eq!(
                info.tier,
                SupportTier::Unknown,
                "{manufacturer} {model} {device}"
            );
        }
    }

    #[test]
    fn fire_tv_is_not_supported_with_its_reason() {
        let p = props("Amazon", "Amazon", "AFTMM", "mantis");
        let info = classify_support(Some(&p), &embedded());
        assert_eq!(info.tier, SupportTier::NotSupported);
        assert!(info.note.unwrap().contains("Fire OS"));
    }

    #[test]
    fn amazon_non_fire_tv_model_is_not_claimed() {
        let p = props("Amazon", "Amazon", "KFTRWI", "trona");
        assert_eq!(
            classify_support(Some(&p), &embedded()).tier,
            SupportTier::Unknown
        );
    }

    #[test]
    fn pixel_phone_fixture_is_unknown() {
        let p = props("Google", "google", "Pixel 10 Pro", "blazer");
        assert_eq!(
            classify_support(Some(&p), &embedded()),
            SupportInfo::default()
        );
    }

    #[test]
    fn unreadable_device_claims_nothing() {
        assert_eq!(classify_support(None, &embedded()), SupportInfo::default());
        // Read but blank: nothing was reported, so even a manufacturer-only
        // rule can't match.
        let blank = props("", "", "", "");
        assert_eq!(
            classify_support(Some(&blank), &embedded()).tier,
            SupportTier::Unknown
        );
        let literal_unknown = props("unknown", "unknown", "unknown", "unknown");
        assert_eq!(
            classify_support(Some(&literal_unknown), &embedded()).tier,
            SupportTier::Unknown
        );
    }

    #[test]
    fn matching_is_case_insensitive_and_first_rule_wins() {
        let doc = r#"{"schema":1,"rules":[
            {"match":{"brand":"acme","device":"boxy"},"tier":"supported","note":"a"},
            {"match":{"brand":"ACME"},"tier":"beta","note":"b"}
        ]}"#;
        let rules = parse_support_rules(doc).unwrap();
        let boxy = props("x", "Acme", "M1", "BOXY");
        assert_eq!(
            classify_support(Some(&boxy), &rules).tier,
            SupportTier::Supported
        );
        let other = props("x", "acme", "M1", "other");
        assert_eq!(
            classify_support(Some(&other), &rules).tier,
            SupportTier::Beta
        );
    }

    #[test]
    fn model_prefix_never_panics_on_multibyte_models() {
        let doc =
            r#"{"schema":1,"rules":[{"match":{"model_prefix":"ab"},"tier":"beta","note":"n"}]}"#;
        let rules = parse_support_rules(doc).unwrap();
        let p = props("", "", "é", "");
        assert_eq!(
            classify_support(Some(&p), &rules).tier,
            SupportTier::Unknown
        );
    }

    #[test]
    fn invalid_documents_are_rejected_whole() {
        for doc in [
            "not json",
            r#"{"schema":2,"rules":[]}"#,
            r#"{"schema":0,"rules":[]}"#,
            r#"{"schema":1,"rules":[{"match":{},"tier":"beta","note":"n"}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":"  "},"tier":"beta","note":"n"}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":"a"},"tier":"great","note":"n"}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":"a"},"tier":"beta","note":""}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":"a","sdk_min":30},"tier":"beta","note":"n"}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":"a"},"tier":"beta","note":"n","since":"x"}]}"#,
            r#"{"schema":1,"rules":[{"match":{"brand":" a"},"tier":"beta","note":"n"}]}"#,
            r#"{"schema":1,"updated":"2026-1-5","rules":[]}"#,
            r#"{"schema":1,"updated":"9999-99-99","rules":[]}"#,
            r#"{"schema":1,"updated":"tomorrow","rules":[]}"#,
            r#"{"schema":1,"updated":"2026-11-05Tlater","rules":[]}"#,
        ] {
            assert!(parse_support_rules(doc).is_err(), "accepted: {doc}");
        }
        let long_note = format!(
            r#"{{"schema":1,"rules":[{{"match":{{"brand":"a"}},"tier":"beta","note":"{}"}}]}}"#,
            "x".repeat(MAX_NOTE_CHARS + 1)
        );
        assert!(parse_support_rules(&long_note).is_err());
        let long_match = format!(
            r#"{{"schema":1,"rules":[{{"match":{{"brand":"{}"}},"tier":"beta","note":"n"}}]}}"#,
            "x".repeat(MAX_MATCH_CHARS + 1)
        );
        assert!(parse_support_rules(&long_match).is_err());
        for updated in ["2026-10-31", "2026-11-05T12:34:56.789Z", ""] {
            let doc = format!(r#"{{"schema":1,"updated":"{updated}","rules":[]}}"#);
            assert!(parse_support_rules(&doc).is_ok(), "rejected: {doc}");
        }
    }

    #[test]
    fn tier_wire_names_match_the_contract() {
        for (tier, name) in [
            (SupportTier::Unknown, "unknown"),
            (SupportTier::NotSupported, "not_supported"),
            (SupportTier::Beta, "beta"),
            (SupportTier::Supported, "supported"),
            (SupportTier::FullySupported, "fully_supported"),
        ] {
            assert_eq!(tier.as_str(), name);
            assert_eq!(serde_json::to_string(&tier).unwrap(), format!("\"{name}\""));
        }
    }
}
