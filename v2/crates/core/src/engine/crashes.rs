//! Pure Crash & Freeze (ANR) digest and uptime parser.
//!
//! Zero I/O: parses `/proc/uptime` and `dumpsys dropbox` outputs across
//! `data_app_crash`, `data_app_anr`, `system_app_crash`, and `system_app_anr`
//! into a sorted summary of repeat crashers/freezers and safety-gated actions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::launcher::is_valid_package_name;
use super::safety::is_never_disable;

/// Uptime threshold (in days) at which a plain-English reboot note is surfaced.
pub const LONG_UPTIME_DAYS: u64 = 14;

/// Which dropbox bucket an event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropboxTag {
    DataAppCrash,
    DataAppAnr,
    SystemAppCrash,
    SystemAppAnr,
}

impl DropboxTag {
    fn from_str(s: &str) -> Option<Self> {
        match s.trim() {
            "data_app_crash" => Some(Self::DataAppCrash),
            "data_app_anr" => Some(Self::DataAppAnr),
            "system_app_crash" => Some(Self::SystemAppCrash),
            "system_app_anr" => Some(Self::SystemAppAnr),
            _ => None,
        }
    }

    fn is_anr(self) -> bool {
        matches!(self, Self::DataAppAnr | Self::SystemAppAnr)
    }

    fn is_system(self) -> bool {
        matches!(self, Self::SystemAppCrash | Self::SystemAppAnr)
    }
}

/// One parsed event from `dumpsys dropbox --print`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropboxEvent {
    pub timestamp: String,
    pub tag: DropboxTag,
    pub package: String,
}

/// Aggregated crash/freeze summary for one package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppCrashSummary {
    pub package: String,
    pub system: bool,
    pub protected: bool,
    pub can_clear_data: bool,
    pub crashes: u32,
    pub anrs: u32,
    pub total: u32,
    pub last_seen: Option<String>,
}

/// Device-wide crash/ANR digest + uptime readout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashDigest {
    pub uptime_seconds: Option<u64>,
    pub uptime_days: Option<u64>,
    pub uptime_long: bool,
    pub oldest_dropbox_date: Option<String>,
    pub dropbox_available: bool,
    pub total_crashes: u32,
    pub total_anrs: u32,
    pub apps: Vec<AppCrashSummary>,
}

/// Parse uptime in whole seconds from `/proc/uptime` (first numeric column).
pub fn parse_uptime_seconds(raw: &str) -> Option<u64> {
    let first = raw.split_whitespace().next()?;
    let secs: f64 = first.parse().ok()?;
    (secs.is_finite() && secs >= 0.0).then_some(secs as u64)
}

/// Find the earliest `YYYY-MM-DD` date reported in `dumpsys dropbox` output.
pub fn parse_oldest_dropbox_date(raw: &str) -> Option<String> {
    static DATE_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})\s+\d{2}:\d{2}:\d{2}\b").unwrap());

    raw.lines()
        .filter_map(|line| DATE_LINE.captures(line.trim_start()))
        .map(|caps| caps[1].to_string())
        .min()
}

fn package_from_process_token(token: &str) -> Option<String> {
    let base = token.split(':').next().unwrap_or(token).trim();
    is_valid_package_name(base).then(|| base.to_string())
}

/// Parse crash/ANR entries from `dumpsys dropbox --print` (raw or `grep`-filtered).
pub fn parse_dropbox_events(raw: &str, default_tag: Option<DropboxTag>) -> Vec<DropboxEvent> {
    static HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2}:\d{2})(?:\s+([A-Za-z0-9_]+))?\b").unwrap()
    });

    struct Pending {
        timestamp: String,
        tag: Option<DropboxTag>,
        explicit_pkg: Option<String>,
        process_pkg: Option<String>,
    }

    let flush = |pending: Option<Pending>, out: &mut Vec<DropboxEvent>| {
        let Some(entry) = pending else {
            return;
        };
        let Some(tag) = entry.tag else {
            return;
        };
        let Some(package) = entry.explicit_pkg.or(entry.process_pkg) else {
            return;
        };
        out.push(DropboxEvent {
            timestamp: entry.timestamp,
            tag,
            package,
        });
    };

    let mut events = Vec::new();
    let mut current: Option<Pending> = None;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if let Some(caps) = HEADER_RE.captures(line) {
            flush(current.take(), &mut events);
            let parsed_tag = caps.get(2).and_then(|m| DropboxTag::from_str(m.as_str()));
            // Only keep headers whose explicit tag is one of the four crash/ANR
            // buckets, or fall back to `default_tag` when no tag token was captured.
            let tag = match (parsed_tag, caps.get(2)) {
                (Some(t), _) => Some(t),
                (None, None) => default_tag,
                (None, Some(tok)) if tok.as_str() == "text" => default_tag,
                (None, Some(_)) => None,
            };
            current = Some(Pending {
                timestamp: caps[1].to_string(),
                tag,
                explicit_pkg: None,
                process_pkg: None,
            });
            continue;
        }

        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(rest) = line.strip_prefix("Package:") {
            if entry.explicit_pkg.is_none() {
                if let Some(pkg) = rest.split_whitespace().next() {
                    if is_valid_package_name(pkg) {
                        entry.explicit_pkg = Some(pkg.to_string());
                    }
                }
            }
        } else if let Some(rest) = line.strip_prefix("Process:") {
            if entry.process_pkg.is_none() {
                if let Some(proc_tok) = rest.split_whitespace().next() {
                    entry.process_pkg = package_from_process_token(proc_tok);
                }
            }
        }
    }

    flush(current, &mut events);
    events
}

#[derive(Default)]
struct Accumulator {
    crashes: u32,
    anrs: u32,
    seen_system_tag: bool,
    last_seen: Option<String>,
}

/// Build the full Crash & Freeze digest from `/proc/uptime`, dropbox outputs,
/// and the verified third-party package set.
#[allow(clippy::too_many_arguments)]
pub fn build_crash_digest(
    uptime_raw: &str,
    dropbox_summary_raw: &str,
    data_crash_raw: &str,
    data_anr_raw: &str,
    system_crash_raw: &str,
    system_anr_raw: &str,
    third_party_packages: Option<&HashSet<String>>,
    dropbox_available: bool,
) -> CrashDigest {
    let uptime_seconds = parse_uptime_seconds(uptime_raw);
    let uptime_days = uptime_seconds.map(|secs| secs / 86_400);
    let uptime_long = uptime_days.is_some_and(|days| days >= LONG_UPTIME_DAYS);

    let mut events = Vec::new();
    events.extend(parse_dropbox_events(
        data_crash_raw,
        Some(DropboxTag::DataAppCrash),
    ));
    events.extend(parse_dropbox_events(
        data_anr_raw,
        Some(DropboxTag::DataAppAnr),
    ));
    events.extend(parse_dropbox_events(
        system_crash_raw,
        Some(DropboxTag::SystemAppCrash),
    ));
    events.extend(parse_dropbox_events(
        system_anr_raw,
        Some(DropboxTag::SystemAppAnr),
    ));

    let earliest_event_date = events
        .iter()
        .filter_map(|e| e.timestamp.split_whitespace().next().map(str::to_string))
        .min();
    let oldest_dropbox_date = [
        parse_oldest_dropbox_date(dropbox_summary_raw),
        earliest_event_date,
    ]
    .into_iter()
    .flatten()
    .min();

    let mut total_crashes = 0u32;
    let mut total_anrs = 0u32;
    let mut by_pkg: HashMap<String, Accumulator> = HashMap::new();

    for ev in events {
        let acc = by_pkg.entry(ev.package).or_default();
        if ev.tag.is_anr() {
            acc.anrs = acc.anrs.saturating_add(1);
            total_anrs = total_anrs.saturating_add(1);
        } else {
            acc.crashes = acc.crashes.saturating_add(1);
            total_crashes = total_crashes.saturating_add(1);
        }
        if ev.tag.is_system() {
            acc.seen_system_tag = true;
        }
        match &acc.last_seen {
            Some(prev) if ev.timestamp <= *prev => {}
            _ => acc.last_seen = Some(ev.timestamp),
        }
    }

    let mut apps: Vec<AppCrashSummary> = by_pkg
        .into_iter()
        .map(|(package, acc)| {
            let system = acc.seen_system_tag
                || third_party_packages.is_some_and(|third| !third.contains(&package));
            let protected = is_never_disable(&package);
            // Fail closed: Clear Data is offered only when we positively proved
            // the package is third-party (non-system) AND not Protected.
            let can_clear_data = !system
                && !protected
                && third_party_packages.is_some_and(|third| third.contains(&package));
            let total = acc.crashes.saturating_add(acc.anrs);
            AppCrashSummary {
                package,
                system,
                protected,
                can_clear_data,
                crashes: acc.crashes,
                anrs: acc.anrs,
                total,
                last_seen: acc.last_seen,
            }
        })
        .collect();

    apps.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| b.last_seen.cmp(&a.last_seen))
            .then_with(|| a.package.cmp(&b.package))
    });

    CrashDigest {
        uptime_seconds,
        uptime_days,
        uptime_long,
        oldest_dropbox_date,
        dropbox_available,
        total_crashes,
        total_anrs,
        apps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn third_party(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_raw_and_filtered_dropbox_entries_across_tags() {
        let data_crash = "\
========================================\n\
2026-12-08 20:10:00 data_app_crash (text, 1234 bytes)\n\
Process: com.example.player:playback\n\
PID: 4001\n\
Package: com.example.player v210 (2.1.0)\n\
java.lang.IllegalStateException: decoder failed\n\
    at com.example.player.Video.start(Video.java:42)\n\
2026-12-10 09:15:30 data_app_crash (text, 900 bytes)\n\
Process: com.example.player\n\
2026-12-09 11:00:00 data_app_crash (text, 800 bytes)\n\
Package: com.other.app v10 (1.0)\n";

        let data_anr = "\
2026-12-10 12:00:00 data_app_anr (text, 4096 bytes)\n\
Process: com.example.player\n\
Package: com.example.player v210 (2.1.0)\n";

        let sys_crash = "\
2026-12-07 08:00:00 system_app_crash (text, 512 bytes)\n\
Process: com.android.systemui:screenshot\n\
Package: com.android.systemui v30 (11)\n";

        let sys_anr = "\
2026-12-11 07:30:00 system_app_anr (text, 2048 bytes)\n\
Process: com.google.android.katniss:search\n";

        let tp = third_party(&["com.example.player", "com.other.app"]);
        let digest = build_crash_digest(
            "1382400.45 4123456.78\n",
            "2026-12-05 01:02:03 event_log (text, 100 bytes)\n",
            data_crash,
            data_anr,
            sys_crash,
            sys_anr,
            Some(&tp),
            true,
        );

        assert_eq!(digest.uptime_seconds, Some(1_382_400));
        assert_eq!(digest.uptime_days, Some(16));
        assert!(digest.uptime_long);
        assert_eq!(digest.oldest_dropbox_date.as_deref(), Some("2026-12-05"));
        assert!(digest.dropbox_available);
        assert_eq!(digest.total_crashes, 4);
        assert_eq!(digest.total_anrs, 2);
        assert_eq!(digest.apps.len(), 4);

        // Highest total first: com.example.player (2 crashes + 1 ANR)
        let first = &digest.apps[0];
        assert_eq!(first.package, "com.example.player");
        assert_eq!(first.crashes, 2);
        assert_eq!(first.anrs, 1);
        assert_eq!(first.total, 3);
        assert!(!first.system);
        assert!(!first.protected);
        assert!(first.can_clear_data);
        assert_eq!(first.last_seen.as_deref(), Some("2026-12-10 12:00:00"));

        // Protected system app never gets Clear Data
        let sysui = digest
            .apps
            .iter()
            .find(|a| a.package == "com.android.systemui")
            .unwrap();
        assert!(sysui.system);
        assert!(sysui.protected);
        assert!(!sysui.can_clear_data);

        // Non-protected system app also never gets Clear Data
        let katniss = digest
            .apps
            .iter()
            .find(|a| a.package == "com.google.android.katniss")
            .unwrap();
        assert!(katniss.system);
        assert!(!katniss.can_clear_data);
    }

    #[test]
    fn fail_closed_clear_data_when_third_party_unknown_or_updated_system_app() {
        let data_crash = "\
2026-12-10 09:00:00 data_app_crash (text, 500 bytes)\n\
Package: com.google.android.youtube.tv v400 (4.0)\n";
        let tp = third_party(&["com.example.userapp"]);

        // Preinstalled app updated via Play Store appears in data_app_crash,
        // yet is not in `pm list packages -3`, so Clear Data stays off.
        let digest = build_crash_digest("", "", data_crash, "", "", "", Some(&tp), true);
        assert_eq!(digest.apps.len(), 1);
        assert!(digest.apps[0].system);
        assert!(!digest.apps[0].can_clear_data);

        // Missing third-party inventory also disables Clear Data.
        let unread = build_crash_digest("", "", data_crash, "", "", "", None, true);
        assert!(!unread.apps[0].can_clear_data);
    }

    #[test]
    fn uptime_long_flag_triggers_at_fourteen_days() {
        let under = build_crash_digest("1209599.0 0.0\n", "", "", "", "", "", None, true);
        assert_eq!(under.uptime_days, Some(13));
        assert!(!under.uptime_long);

        let exact = build_crash_digest("1209600.0 0.0\n", "", "", "", "", "", None, true);
        assert_eq!(exact.uptime_days, Some(14));
        assert!(exact.uptime_long);
    }

    #[test]
    fn unavailable_dropbox_retains_uptime_and_reports_unavailable() {
        let digest = build_crash_digest("1728000.0 0.0\n", "", "", "", "", "", None, false);
        assert!(!digest.dropbox_available);
        assert_eq!(digest.uptime_days, Some(20));
        assert!(digest.uptime_long);
        assert!(digest.apps.is_empty());
    }
}
