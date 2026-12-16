//! Pure background-restriction (`appops`) and boot/procstats discovery logic.
//!
//! No I/O, no ADB, and no filesystem calls belong here — the command layer
//! executes `cmd appops`, `am kill`, `cmd package query-receivers`, and
//! `dumpsys procstats` and hands the outputs to these pure functions.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::engine::{is_valid_package_name, removal_refusal_reason, ActiveRoles};

/// Ops targeted by Keep asleep (Android 9+ / API 28+).
pub const KEEP_ASLEEP_OPS: &[&str] = &["RUN_ANY_IN_BACKGROUND"];

/// Ops targeted by Strict background block and Reset.
pub const STRICT_BACKGROUND_OPS: &[&str] = &[
    "RUN_ANY_IN_BACKGROUND",
    "RUN_IN_BACKGROUND",
    "WAKE_LOCK",
    "START_FOREGROUND",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundRestrictionMode {
    KeepAsleep,
    Strict,
    Reset,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppOpMode {
    Allow,
    Ignore,
    Deny,
    Default,
    Foreground,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundRestrictionLevel {
    Default,
    KeepAsleep,
    Strict,
    Custom,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackgroundOpStatus {
    pub op: String,
    pub mode: AppOpMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackgroundRestrictionState {
    pub package: String,
    pub supported: bool,
    pub level: BackgroundRestrictionLevel,
    pub ops: Vec<BackgroundOpStatus>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackgroundRestrictionResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub partial: bool,
    pub message: String,
    pub state: Option<BackgroundRestrictionState>,
    pub unsupported_ops: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecentBackgroundApp {
    pub package: String,
    pub process_count: u32,
    pub background_percent: Option<f64>,
    pub cached_percent: Option<f64>,
    pub summary: String,
}

/// Package validation for `cmd appops` and background restriction guards.
///
/// Allows `"android"` and `"system"` (in addition to dotted Android package
/// names) so protected checks refuse cleanly and Reset can restore them,
/// while rejecting any shell metacharacters.
pub fn is_valid_appop_package(package: &str) -> bool {
    package == "android" || package == "system" || is_valid_package_name(package)
}

const SYSTEM_PROCESS_RESTRICTION_REASON: &str =
    "Android system process. Restricting its background activity can destabilize the TV.";

/// Why `package` must not be restricted (`KeepAsleep` / `Strict`), or `None`.
///
/// Uses `removal_refusal_reason` (never-disable list incl. `"android"`,
/// mainline overlays, active keyboard, active WebView) and explicitly blocks
/// `"system"`. `Reset` bypasses this guard so defaults can always be restored.
pub fn restriction_refusal_reason(package: &str, roles: &ActiveRoles) -> Option<&'static str> {
    if let Some(reason) = removal_refusal_reason(package, roles) {
        return Some(reason);
    }
    if package == "system" {
        return Some(SYSTEM_PROCESS_RESTRICTION_REASON);
    }
    None
}

/// Target ops and desired `cmd appops set` mode string for a restriction mode.
pub fn target_ops_for_mode(
    mode: BackgroundRestrictionMode,
) -> (&'static [&'static str], &'static str) {
    match mode {
        BackgroundRestrictionMode::KeepAsleep => (KEEP_ASLEEP_OPS, "ignore"),
        BackgroundRestrictionMode::Strict => (STRICT_BACKGROUND_OPS, "ignore"),
        BackgroundRestrictionMode::Reset => (STRICT_BACKGROUND_OPS, "default"),
    }
}

/// True when `cmd appops` output reports that the requested op or `appops`
/// shell subcommand is unsupported on this Android version/build.
pub fn is_appop_unsupported_output(stdout: &str, stderr: &str) -> bool {
    let lower = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    [
        "unknown operation",
        "bad operation",
        "invalid operation",
        "unsupported operation",
        "unknown op:",
        "unknown op ",
        "unknown command",
        "no shell command implementation",
        "can't find service: appops",
        "cmd: can't find service",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn has_appop_fatal_error(stdout: &str, stderr: &str) -> bool {
    let lower = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    [
        "unknown package",
        "securityexception",
        "permission denial",
        "exception occurred",
        "error:",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn parse_mode_token(raw: &str) -> Option<AppOpMode> {
    let before_semi = raw.split(';').next()?.trim();
    let without_key = before_semi
        .strip_prefix("mode=")
        .unwrap_or(before_semi)
        .trim();
    let token = without_key.split_whitespace().next()?;
    match token {
        "allow" => Some(AppOpMode::Allow),
        "ignore" => Some(AppOpMode::Ignore),
        "deny" | "errored" => Some(AppOpMode::Deny),
        "default" => Some(AppOpMode::Default),
        "foreground" => Some(AppOpMode::Foreground),
        _ => None,
    }
}

/// Parse `cmd appops get <pkg> <op>` output cleanly across Android 8–16 builds.
pub fn parse_appop_mode(op: &str, stdout: &str, stderr: &str, exit_code: Option<i32>) -> AppOpMode {
    if is_appop_unsupported_output(stdout, stderr) {
        return AppOpMode::Unsupported;
    }
    if has_appop_fatal_error(stdout, stderr) {
        return AppOpMode::Unknown;
    }
    if exit_code.is_some_and(|c| c != 0) {
        return AppOpMode::Unknown;
    }

    let op_prefix = format!("{}:", op.to_ascii_lowercase());
    let mut op_mode: Option<AppOpMode> = None;
    let mut uid_mode: Option<AppOpMode> = None;
    let mut saw_no_operations = false;

    for raw_line in stdout.lines() {
        let line = raw_line.trim().to_ascii_lowercase();
        if line.is_empty() {
            continue;
        }
        if line == "no operations." || line == "no operations" {
            saw_no_operations = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix(&op_prefix) {
            if let Some(parsed) = parse_mode_token(rest) {
                op_mode = Some(parsed);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("uid mode:") {
            let rest = rest.trim();
            let mode_str = if let Some(after_op) = rest.strip_prefix(&op_prefix) {
                after_op
            } else if !rest.contains(':') {
                rest
            } else {
                continue;
            };
            if let Some(parsed) = parse_mode_token(mode_str) {
                uid_mode = Some(parsed);
            }
        }
    }

    if let Some(mode) = uid_mode {
        if mode != AppOpMode::Default {
            return mode;
        }
    }
    if let Some(mode) = op_mode {
        if mode != AppOpMode::Default {
            return mode;
        }
    }
    if uid_mode == Some(AppOpMode::Default)
        || op_mode == Some(AppOpMode::Default)
        || saw_no_operations
    {
        return AppOpMode::Default;
    }

    AppOpMode::Unknown
}

fn is_restricted(mode: AppOpMode) -> bool {
    matches!(mode, AppOpMode::Ignore | AppOpMode::Deny)
}

fn is_unrestricted(mode: AppOpMode) -> bool {
    matches!(
        mode,
        AppOpMode::Default | AppOpMode::Allow | AppOpMode::Foreground
    )
}

/// Summarize per-op appops status into a single restriction level.
pub fn classify_restriction_state(
    package: &str,
    ops: Vec<BackgroundOpStatus>,
) -> BackgroundRestrictionState {
    let run_any = ops
        .iter()
        .find(|o| o.op == "RUN_ANY_IN_BACKGROUND")
        .map(|o| o.mode)
        .unwrap_or(AppOpMode::Unknown);

    let unsupported_names: Vec<&str> = ops
        .iter()
        .filter(|o| o.mode == AppOpMode::Unsupported)
        .map(|o| o.op.as_str())
        .collect();

    let any_restricted = ops.iter().any(|o| is_restricted(o.mode));
    let any_known = ops
        .iter()
        .any(|o| !matches!(o.mode, AppOpMode::Unsupported | AppOpMode::Unknown));

    if unsupported_names.len() == ops.len()
        || (run_any == AppOpMode::Unsupported && !any_restricted)
    {
        return BackgroundRestrictionState {
            package: package.to_string(),
            supported: false,
            level: BackgroundRestrictionLevel::Unsupported,
            ops,
            note: Some(
                "Requires Android 9 or newer (RUN_ANY_IN_BACKGROUND is not supported on this TV)."
                    .to_string(),
            ),
        };
    }

    if !any_known {
        return BackgroundRestrictionState {
            package: package.to_string(),
            supported: false,
            level: BackgroundRestrictionLevel::Unknown,
            ops,
            note: Some("Couldn't read background appops state from this TV.".to_string()),
        };
    }

    let supported_targets: Vec<&BackgroundOpStatus> = ops
        .iter()
        .filter(|o| !matches!(o.mode, AppOpMode::Unsupported | AppOpMode::Unknown))
        .collect();

    let other_supported: Vec<&BackgroundOpStatus> = supported_targets
        .iter()
        .copied()
        .filter(|o| o.op != "RUN_ANY_IN_BACKGROUND")
        .collect();

    let level = if is_restricted(run_any)
        && !other_supported.is_empty()
        && other_supported.iter().all(|o| is_restricted(o.mode))
    {
        BackgroundRestrictionLevel::Strict
    } else if is_restricted(run_any) && !other_supported.iter().any(|o| is_restricted(o.mode)) {
        BackgroundRestrictionLevel::KeepAsleep
    } else if any_restricted {
        BackgroundRestrictionLevel::Custom
    } else if supported_targets.iter().all(|o| is_unrestricted(o.mode))
        && !ops.iter().any(|o| o.mode == AppOpMode::Unknown)
    {
        BackgroundRestrictionLevel::Default
    } else {
        BackgroundRestrictionLevel::Unknown
    };

    let note = if !unsupported_names.is_empty() {
        Some(format!(
            "Unsupported ops on this Android build: {}.",
            unsupported_names.join(", ")
        ))
    } else {
        None
    };

    BackgroundRestrictionState {
        package: package.to_string(),
        supported: true,
        level,
        ops,
        note,
    }
}

fn mode_label(mode: AppOpMode) -> &'static str {
    match mode {
        AppOpMode::Allow => "allow",
        AppOpMode::Ignore => "ignore",
        AppOpMode::Deny => "deny",
        AppOpMode::Default => "default",
        AppOpMode::Foreground => "foreground",
        AppOpMode::Unsupported => "unsupported",
        AppOpMode::Unknown => "unknown",
    }
}

/// Verify readback after `cmd appops set` so silent exit-0 refusals never read as success.
pub fn verify_restriction_readback(
    mode: BackgroundRestrictionMode,
    state: &BackgroundRestrictionState,
    write_unsupported: &[String],
    write_errors: &[(String, String)],
) -> (bool, bool, Vec<String>, String) {
    let (target_ops, _) = target_ops_for_mode(mode);

    let unsupported_ops: Vec<String> = STRICT_BACKGROUND_OPS
        .iter()
        .filter(|&&op| target_ops.contains(&op))
        .filter(|&&op| {
            write_unsupported.iter().any(|u| u == op)
                || state
                    .ops
                    .iter()
                    .find(|s| s.op == op)
                    .is_some_and(|s| s.mode == AppOpMode::Unsupported)
        })
        .map(|&op| op.to_string())
        .collect();

    let mode_of = |op: &str| {
        state
            .ops
            .iter()
            .find(|s| s.op == op)
            .map(|s| s.mode)
            .unwrap_or(AppOpMode::Unknown)
    };

    let error_for = |op: &str| -> Option<&str> {
        write_errors
            .iter()
            .find(|(err_op, _)| err_op == op)
            .map(|(_, msg)| msg.as_str())
    };

    let supported_targets: Vec<&str> = target_ops
        .iter()
        .copied()
        .filter(|op| !unsupported_ops.iter().any(|u| u == *op))
        .collect();

    match mode {
        BackgroundRestrictionMode::KeepAsleep => {
            if unsupported_ops.iter().any(|u| u == "RUN_ANY_IN_BACKGROUND") {
                return (
                    false,
                    false,
                    unsupported_ops,
                    "This TV doesn't support RUN_ANY_IN_BACKGROUND (requires Android 9+)."
                        .to_string(),
                );
            }
            let readback = mode_of("RUN_ANY_IN_BACKGROUND");
            if readback == AppOpMode::Ignore {
                let still_restricted: Vec<&str> = STRICT_BACKGROUND_OPS
                    .iter()
                    .copied()
                    .filter(|op| *op != "RUN_ANY_IN_BACKGROUND" && is_restricted(mode_of(op)))
                    .collect();
                if still_restricted.is_empty() {
                    (
                        true,
                        false,
                        unsupported_ops,
                        format!("Kept {} asleep in background (verified).", state.package),
                    )
                } else {
                    (
                        false,
                        true,
                        unsupported_ops,
                        format!(
                            "Partially kept {} asleep: RUN_ANY_IN_BACKGROUND is ignore, but could not clear {}.",
                            state.package,
                            still_restricted.join(", ")
                        ),
                    )
                }
            } else if let Some(err) = error_for("RUN_ANY_IN_BACKGROUND") {
                (
                    false,
                    false,
                    unsupported_ops,
                    format!(
                        "Couldn't keep {} asleep ({err}); readback is {}.",
                        state.package,
                        mode_label(readback)
                    ),
                )
            } else {
                (
                    false,
                    false,
                    unsupported_ops,
                    format!(
                        "TV reported exit 0 for RUN_ANY_IN_BACKGROUND, but readback stayed {}.",
                        mode_label(readback)
                    ),
                )
            }
        }
        BackgroundRestrictionMode::Strict => {
            if unsupported_ops.iter().any(|u| u == "RUN_ANY_IN_BACKGROUND") {
                return (
                    false,
                    false,
                    unsupported_ops,
                    "This TV doesn't support background restriction ops (requires Android 9+)."
                        .to_string(),
                );
            }
            let mut verified = Vec::new();
            let mut failed = Vec::new();
            for op in &supported_targets {
                let m = mode_of(op);
                if m == AppOpMode::Ignore {
                    verified.push(*op);
                } else {
                    failed.push(format!("{op} ({})", mode_label(m)));
                }
            }
            if verified.is_empty() {
                let err_detail = write_errors
                    .first()
                    .map(|(op, msg)| format!(" {op}: {msg}."))
                    .unwrap_or_default();
                (
                    false,
                    false,
                    unsupported_ops,
                    format!(
                        "Couldn't restrict background activity for {} (readback did not apply: {}).{err_detail}",
                        state.package,
                        failed.join(", ")
                    ),
                )
            } else if !failed.is_empty() {
                (
                    false,
                    true,
                    unsupported_ops,
                    format!(
                        "Partially applied strict background block for {}: restricted {}, failed readback for {}.",
                        state.package,
                        verified.join(", "),
                        failed.join(", ")
                    ),
                )
            } else if unsupported_ops.is_empty() {
                (
                    true,
                    false,
                    unsupported_ops,
                    format!("Applied strict background block for {}.", state.package),
                )
            } else {
                (
                    true,
                    false,
                    unsupported_ops.clone(),
                    format!(
                        "Applied strict background block for {} (skipped unsupported ops: {}).",
                        state.package,
                        unsupported_ops.join(", ")
                    ),
                )
            }
        }
        BackgroundRestrictionMode::Reset => {
            if supported_targets.is_empty() {
                return (
                    false,
                    false,
                    unsupported_ops,
                    "This TV doesn't support background appops.".to_string(),
                );
            }
            let mut verified = Vec::new();
            let mut failed = Vec::new();
            for op in &supported_targets {
                let m = mode_of(op);
                if is_unrestricted(m) {
                    verified.push(*op);
                } else {
                    failed.push(format!("{op} ({})", mode_label(m)));
                }
            }
            if failed.is_empty() {
                (
                    true,
                    false,
                    unsupported_ops,
                    format!(
                        "Restored default background behavior for {}.",
                        state.package
                    ),
                )
            } else if !verified.is_empty() {
                (
                    false,
                    true,
                    unsupported_ops,
                    format!(
                        "Partially restored {} to defaults; still restricted/unverified: {}.",
                        state.package,
                        failed.join(", ")
                    ),
                )
            } else {
                let err_detail = write_errors
                    .first()
                    .map(|(op, msg)| format!(" {op}: {msg}."))
                    .unwrap_or_default();
                (
                    false,
                    false,
                    unsupported_ops,
                    format!(
                        "Couldn't restore defaults for {} ({}).{err_detail}",
                        state.package,
                        failed.join(", ")
                    ),
                )
            }
        }
    }
}

/// Detect shell/command errors from `cmd package query-receivers --components -a android.intent.action.BOOT_COMPLETED`.
///
/// `"No receivers found"` with exit 0 is a valid empty result, not an error.
pub fn check_boot_receivers_error(
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
) -> Result<(), String> {
    let combined = format!("{stdout}\n{stderr}");
    let lower = combined.to_ascii_lowercase();
    if lower.contains("no receivers found") && !exit_code.is_some_and(|c| c != 0) {
        return Ok(());
    }
    for needle in [
        "unknown command",
        "securityexception",
        "permission denial",
        "exception occurred",
        "can't find service",
    ] {
        if lower.contains(needle) {
            return Err(format!(
                "cmd package query-receivers failed: {}",
                combined.trim()
            ));
        }
    }
    if exit_code.is_some_and(|c| c != 0) || lower.trim_start().starts_with("error:") {
        let detail = combined.trim();
        let detail = if detail.is_empty() {
            "non-zero exit"
        } else {
            detail
        };
        return Err(format!("cmd package query-receivers failed: {detail}"));
    }
    Ok(())
}

/// Parse sorted, deduplicated package names declaring `BOOT_COMPLETED` receivers.
pub fn parse_boot_receivers(stdout: &str) -> Vec<String> {
    let mut pkgs = BTreeSet::new();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("no receivers")
            || lower.starts_with("error")
            || lower.starts_with("usage:")
            || lower.starts_with("activity resolver")
        {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('/') else {
            continue;
        };
        if rhs.trim().is_empty() {
            continue;
        }
        let pkg = lhs.split_whitespace().last().unwrap_or("").trim();
        if is_valid_package_name(pkg) {
            pkgs.insert(pkg.to_string());
        }
    }
    pkgs.into_iter().collect()
}

/// Validate `dumpsys procstats --hours 3` returned usable output instead of failing silently.
pub fn check_procstats_error(
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
) -> Result<(), String> {
    let combined = format!("{stdout}\n{stderr}");
    let lower = combined.to_ascii_lowercase();
    for needle in [
        "can't find service",
        "unknown command",
        "securityexception",
        "permission denial",
        "exception occurred",
    ] {
        if lower.contains(needle) {
            return Err(format!("dumpsys procstats failed: {}", combined.trim()));
        }
    }
    if exit_code.is_some_and(|c| c != 0) || lower.trim_start().starts_with("error:") {
        let detail = combined.trim();
        let detail = if detail.is_empty() {
            "non-zero exit"
        } else {
            detail
        };
        return Err(format!("dumpsys procstats failed: {detail}"));
    }
    if stdout.trim().is_empty() {
        return Err("dumpsys procstats returned empty output.".to_string());
    }
    Ok(())
}

#[derive(Default)]
struct ProcAgg {
    processes: BTreeSet<String>,
    has_top: bool,
    has_active_bg: bool,
    has_cached: bool,
    active_bg_pct: f64,
    cached_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcStateKind {
    Foreground,
    ActiveBackground,
    Cached,
    TotalOrMeta,
}

fn classify_proc_state_label(label: &str) -> ProcStateKind {
    let norm: String = label
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '_')
        .collect();
    match norm.as_str() {
        "total" => ProcStateKind::TotalOrMeta,
        "top" | "persistent" | "persist" | "home" | "btop" | "boundtop" | "bndtop" => {
            ProcStateKind::Foreground
        }
        "bg" | "impbg" | "impfg" | "service" | "servrst" | "servrest" | "receiver" | "recvr"
        | "fgs" | "bfgs" | "boundfgs" | "bndfgs" | "backup" | "heavywt" | "heavy" => {
            ProcStateKind::ActiveBackground
        }
        "cached" | "cch" | "cchact" | "cchcact" | "cchempty" | "cchempt" | "lastact" | "last" => {
            ProcStateKind::Cached
        }
        _ => ProcStateKind::TotalOrMeta,
    }
}

fn parse_percent_token(rest: &str) -> Option<f64> {
    let tok = rest.split_whitespace().next()?;
    let pct = tok.strip_suffix('%')?;
    if let Some(num) = pct.strip_prefix('<') {
        let v = num.parse::<f64>().ok()?;
        return Some((v * 0.5).max(0.01));
    }
    pct.parse::<f64>().ok()
}

fn format_pct(v: f64) -> String {
    if v < 0.1 {
        "<0.1%".to_string()
    } else {
        format!("{v:.1}%")
    }
}

/// Parse `dumpsys procstats --hours 3` into recently active background packages.
pub fn parse_procstats_recent(stdout: &str) -> Vec<RecentBackgroundApp> {
    let mut by_pkg: BTreeMap<String, ProcAgg> = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    let mut in_footer = false;

    for raw_line in stdout.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();

        // If CURRENT STATS appeared before AGGREGATED OVER LAST..., discard the
        // point-in-time block and resume parsing for the requested window.
        if lower.starts_with("aggregated over last") {
            by_pkg.clear();
            current = None;
            in_footer = false;
            continue;
        }

        // Summary sections at the bottom of a section repeat process names
        // without state breakdowns; mark footer until AGGREGATED OVER LAST...
        // starts the requested window.
        if lower.starts_with("run time stats:")
            || lower.starts_with("memory usage:")
            || lower.starts_with("available pages")
            || lower.starts_with("pss/uss/rss")
            || lower.starts_with("summary:")
        {
            current = None;
            in_footer = true;
            continue;
        }

        // Header metadata detaches from any prior `* pkg` without blocking later
        // process lines or the AGGREGATED OVER LAST... section.
        if lower.starts_with("start time:")
            || lower.starts_with("total time:")
            || lower.starts_with("total elapsed time:")
        {
            current = None;
            continue;
        }

        if in_footer {
            continue;
        }

        if let Some(after_star) = trimmed.strip_prefix("* ") {
            current = None;
            if let Some((proc_raw, _rest)) = after_star.split_once(" / ") {
                let proc_name = proc_raw.trim();
                let pkg = proc_name.split(':').next().unwrap_or(proc_name).trim();
                if is_valid_package_name(pkg) {
                    let entry = by_pkg.entry(pkg.to_string()).or_default();
                    entry.processes.insert(proc_name.to_string());
                    current = Some((pkg.to_string(), proc_name.to_string()));
                }
            }
            continue;
        }

        let Some((ref pkg, _)) = current else {
            continue;
        };

        if let Some((label, rest)) = trimmed.split_once(':') {
            let Some(pct) = parse_percent_token(rest) else {
                continue;
            };
            let entry = by_pkg.entry(pkg.clone()).or_default();
            match classify_proc_state_label(label) {
                ProcStateKind::Foreground => {
                    if pct > 0.0 {
                        entry.has_top = true;
                    }
                }
                ProcStateKind::ActiveBackground => {
                    entry.has_active_bg = true;
                    entry.active_bg_pct = (entry.active_bg_pct + pct).min(100.0);
                }
                ProcStateKind::Cached => {
                    entry.has_cached = true;
                    entry.cached_pct = (entry.cached_pct + pct).min(100.0);
                }
                ProcStateKind::TotalOrMeta => {}
            }
        }
    }

    let mut out: Vec<RecentBackgroundApp> = by_pkg
        .into_iter()
        .filter_map(|(package, agg)| {
            // Skip apps that only ran in foreground (`Top`) and stayed `Cached`
            // afterward; surface apps with active background states or cached
            // residence with zero foreground activity.
            if !agg.has_active_bg && !(agg.has_cached && !agg.has_top) {
                return None;
            }
            let background_percent = agg.has_active_bg.then_some(agg.active_bg_pct);
            let cached_percent = agg.has_cached.then_some(agg.cached_pct);
            let summary = match (background_percent, cached_percent) {
                (Some(bg), Some(cch)) => {
                    format!("Bg {} · Cached {}", format_pct(bg), format_pct(cch))
                }
                (Some(bg), None) => format!("Bg {}", format_pct(bg)),
                (None, Some(cch)) => format!("Cached {} (no foreground use)", format_pct(cch)),
                (None, None) => return None,
            };
            Some(RecentBackgroundApp {
                package,
                process_count: agg.processes.len() as u32,
                background_percent,
                cached_percent,
                summary,
            })
        })
        .collect();

    out.sort_by(|a, b| {
        let ab = a.background_percent.unwrap_or(-1.0);
        let bb = b.background_percent.unwrap_or(-1.0);
        bb.total_cmp(&ab)
            .then_with(|| {
                let ac = a.cached_percent.unwrap_or(-1.0);
                let bc = b.cached_percent.unwrap_or(-1.0);
                bc.total_cmp(&ac)
            })
            .then_with(|| a.package.cmp(&b.package))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_appop_package_accepts_system_entities_and_blocks_injection() {
        assert!(is_valid_appop_package("android"));
        assert!(is_valid_appop_package("system"));
        assert!(is_valid_appop_package("com.netflix.ninja"));
        assert!(!is_valid_appop_package(""));
        assert!(!is_valid_appop_package("com.foo; reboot"));
        assert!(!is_valid_appop_package("shell"));
    }

    #[test]
    fn restriction_refusal_blocks_protected_system_and_active_roles() {
        let none = ActiveRoles::default();
        assert!(restriction_refusal_reason("android", &none).is_some());
        assert!(restriction_refusal_reason("system", &none).is_some());
        assert!(restriction_refusal_reason("com.android.systemui", &none).is_some());
        assert!(restriction_refusal_reason("com.netflix.ninja", &none).is_none());

        let roles = ActiveRoles {
            keyboard: Some("com.example.ime".into()),
            webview: Some("com.example.wv".into()),
        };
        assert!(restriction_refusal_reason("com.example.ime", &roles).is_some());
        assert!(restriction_refusal_reason("com.example.wv", &roles).is_some());
        assert!(restriction_refusal_reason("com.netflix.ninja", &roles).is_none());
    }

    #[test]
    fn parse_appop_mode_handles_android_variants() {
        assert_eq!(
            parse_appop_mode("RUN_ANY_IN_BACKGROUND", "No operations.\n", "", Some(0)),
            AppOpMode::Default
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "RUN_ANY_IN_BACKGROUND: ignore\n",
                "",
                Some(0)
            ),
            AppOpMode::Ignore
        );
        assert_eq!(
            parse_appop_mode(
                "WAKE_LOCK",
                "WAKE_LOCK: allow; time=+2d3h4m5s ago\n",
                "",
                Some(0)
            ),
            AppOpMode::Allow
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: ignore\nRUN_ANY_IN_BACKGROUND: default\n",
                "",
                Some(0)
            ),
            AppOpMode::Ignore
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: RUN_ANY_IN_BACKGROUND: ignore\nRUN_ANY_IN_BACKGROUND: allow\n",
                "",
                Some(0)
            ),
            AppOpMode::Ignore
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: RUN_ANY_IN_BACKGROUND: ignore\nNo operations.\n",
                "",
                Some(0)
            ),
            AppOpMode::Ignore
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: RUN_ANY_IN_BACKGROUND: default\nRUN_ANY_IN_BACKGROUND: ignore\n",
                "",
                Some(0)
            ),
            AppOpMode::Ignore
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: RUN_ANY_IN_BACKGROUND: allow\nRUN_ANY_IN_BACKGROUND: ignore\n",
                "",
                Some(0)
            ),
            AppOpMode::Allow
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "Uid mode: WAKE_LOCK: ignore\nNo operations.\n",
                "",
                Some(0)
            ),
            AppOpMode::Default
        );
        assert_eq!(
            parse_appop_mode(
                "START_FOREGROUND",
                "START_FOREGROUND: mode=foreground\n",
                "",
                Some(0)
            ),
            AppOpMode::Foreground
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "",
                "Error: Unknown operation string: RUN_ANY_IN_BACKGROUND\n",
                Some(255)
            ),
            AppOpMode::Unsupported
        );
        assert_eq!(
            parse_appop_mode(
                "RUN_ANY_IN_BACKGROUND",
                "",
                "Exception: Unknown package: com.missing.app\n",
                Some(255)
            ),
            AppOpMode::Unknown
        );
        assert_eq!(
            parse_appop_mode("WAKE_LOCK", "", "", Some(1)),
            AppOpMode::Unknown
        );
    }

    #[test]
    fn classify_restriction_state_covers_all_levels() {
        let mk = |modes: [AppOpMode; 4]| {
            STRICT_BACKGROUND_OPS
                .iter()
                .zip(modes)
                .map(|(op, mode)| BackgroundOpStatus {
                    op: (*op).to_string(),
                    mode,
                })
                .collect::<Vec<_>>()
        };

        let s = classify_restriction_state("com.a", mk([AppOpMode::Default; 4]));
        assert!(s.supported);
        assert_eq!(s.level, BackgroundRestrictionLevel::Default);

        let s = classify_restriction_state(
            "com.a",
            mk([
                AppOpMode::Ignore,
                AppOpMode::Allow,
                AppOpMode::Default,
                AppOpMode::Default,
            ]),
        );
        assert!(s.supported);
        assert_eq!(s.level, BackgroundRestrictionLevel::KeepAsleep);

        let s = classify_restriction_state("com.a", mk([AppOpMode::Ignore; 4]));
        assert_eq!(s.level, BackgroundRestrictionLevel::Strict);

        // Strict even when a secondary op is Unsupported on older ROMs.
        let s = classify_restriction_state(
            "com.a",
            mk([
                AppOpMode::Ignore,
                AppOpMode::Ignore,
                AppOpMode::Ignore,
                AppOpMode::Unsupported,
            ]),
        );
        assert!(s.supported);
        assert_eq!(s.level, BackgroundRestrictionLevel::Strict);
        assert!(s.note.is_some());

        let s = classify_restriction_state(
            "com.a",
            mk([
                AppOpMode::Ignore,
                AppOpMode::Default,
                AppOpMode::Ignore,
                AppOpMode::Default,
            ]),
        );
        assert_eq!(s.level, BackgroundRestrictionLevel::Custom);

        // Android 8: RUN_ANY_IN_BACKGROUND unsupported even if RUN_IN_BACKGROUND is allow.
        let s = classify_restriction_state(
            "com.a",
            mk([
                AppOpMode::Unsupported,
                AppOpMode::Allow,
                AppOpMode::Allow,
                AppOpMode::Unsupported,
            ]),
        );
        assert!(!s.supported);
        assert_eq!(s.level, BackgroundRestrictionLevel::Unsupported);
    }

    #[test]
    fn verify_restriction_readback_catches_silent_failure_and_partial_unsupported() {
        let state_allow = classify_restriction_state(
            "com.a",
            vec![
                BackgroundOpStatus {
                    op: "RUN_ANY_IN_BACKGROUND".into(),
                    mode: AppOpMode::Allow,
                },
                BackgroundOpStatus {
                    op: "RUN_IN_BACKGROUND".into(),
                    mode: AppOpMode::Allow,
                },
                BackgroundOpStatus {
                    op: "WAKE_LOCK".into(),
                    mode: AppOpMode::Allow,
                },
                BackgroundOpStatus {
                    op: "START_FOREGROUND".into(),
                    mode: AppOpMode::Allow,
                },
            ],
        );
        let (ok, partial, _, msg) = verify_restriction_readback(
            BackgroundRestrictionMode::KeepAsleep,
            &state_allow,
            &[],
            &[],
        );
        assert!(!ok && !partial);
        assert!(msg.contains("readback stayed allow"));

        let state_partial_strict = classify_restriction_state(
            "com.a",
            vec![
                BackgroundOpStatus {
                    op: "RUN_ANY_IN_BACKGROUND".into(),
                    mode: AppOpMode::Ignore,
                },
                BackgroundOpStatus {
                    op: "RUN_IN_BACKGROUND".into(),
                    mode: AppOpMode::Ignore,
                },
                BackgroundOpStatus {
                    op: "WAKE_LOCK".into(),
                    mode: AppOpMode::Ignore,
                },
                BackgroundOpStatus {
                    op: "START_FOREGROUND".into(),
                    mode: AppOpMode::Unsupported,
                },
            ],
        );
        let (ok, partial, unsupported, msg) = verify_restriction_readback(
            BackgroundRestrictionMode::Strict,
            &state_partial_strict,
            &["START_FOREGROUND".into()],
            &[],
        );
        assert!(ok && !partial);
        assert_eq!(unsupported, vec!["START_FOREGROUND"]);
        assert!(msg.contains("START_FOREGROUND"));
    }

    #[test]
    fn parse_boot_receivers_deduplicates_and_rejects_errors() {
        assert!(check_boot_receivers_error("No receivers found\n", "", Some(0)).is_ok());
        assert_eq!(
            parse_boot_receivers("No receivers found\n"),
            Vec::<String>::new()
        );
        assert!(
            check_boot_receivers_error("", "Unknown command: query-receivers", Some(1)).is_err()
        );

        let out = "\
com.plexapp.android/com.plexapp.plex.BootReceiver
com.netflix.ninja/.BootService
com.plexapp.android/.OtherReceiver
not-a-package/.Bad
";
        assert_eq!(
            parse_boot_receivers(out),
            vec!["com.netflix.ninja", "com.plexapp.android"]
        );
    }

    #[test]
    fn parse_procstats_recent_parses_aggregated_background_and_skips_foreground_only() {
        let sample = "\
CURRENT STATS:
  * com.stale.shoulddrop / u0a10 / v1:
      TOTAL: 100%
      Bg: 50%

AGGREGATED OVER LAST 3 HOURS:
  * com.google.android.youtube.tv / u0a42 / v1234:
      TOTAL: 100% (14MB-22MB-30MB/12MB-18MB-24MB over 10)
      Top: 88% (18MB-22MB-28MB/15MB-18MB-22MB over 4)
      Cached: 12%
  * com.netflix.ninja / u0a48 / v999:
      TOTAL: 100%
      Service: 12.5%
      Imp Bg: 3.5%
      Cch Empty: 40%
  * com.plexapp.android:push / u0a55 / v200:
      TOTAL: 22%
      Bg: 18%
  * com.plexapp.android / u0a55 / v200:
      TOTAL: 10%
      Cached: 10%
  * com.sneaky.cached / u0a61 / v1:
      TOTAL: 5.0%
      Cch Empty: 5.0%
  * com.tiny.bg / u0a62 / v1:
      TOTAL: <0.1%
      Receiver: <0.1%
  * android / 1000 / v30:
      TOTAL: 100%
      Persistent: 100%

Run time Stats:
  * com.footer.ignored / u0a99 / v1:
      Bg: 99%
";
        let apps = parse_procstats_recent(sample);
        let pkgs: Vec<&str> = apps.iter().map(|a| a.package.as_str()).collect();
        assert_eq!(
            pkgs,
            vec![
                "com.plexapp.android",
                "com.netflix.ninja",
                "com.tiny.bg",
                "com.sneaky.cached",
            ]
        );
        // YouTube was Top + Cached (no Bg), so excluded; stale CURRENT STATS dropped;
        // footer after `Run time Stats:` ignored.
        assert_eq!(apps[0].process_count, 2);
        assert_eq!(apps[0].background_percent, Some(18.0));
        assert_eq!(apps[0].cached_percent, Some(10.0));
        assert_eq!(apps[1].background_percent, Some(16.0));
        assert!(apps[2].summary.contains("<0.1%"));
        assert!(apps[3].summary.contains("no foreground use"));
    }

    #[test]
    fn parse_procstats_recent_continues_into_aggregated_after_current_stats_footer() {
        let sample = "\
CURRENT STATS:
  Start time: 2026-12-11 08:00:00
  Total elapsed time: +15m0s
  * com.stale.current / u0a10 / v1:
      TOTAL: 100%
      Bg: 50%
Memory usage:
  Kernel : 500MB
Run time Stats:
  SOff/Norm: +15m0s (100%)

AGGREGATED OVER LAST 3 HOURS:
  Start time: 2026-12-11 05:15:00
  Total time: +3h0m0s
  * com.plexapp.android / u0a55 / v200:
      TOTAL: 25%
      Bg: 12.0%
      Cached: 13.0%

Run time Stats:
  * com.post.footer / u0a99 / v1:
      Bg: 99%
";
        let apps = parse_procstats_recent(sample);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].package, "com.plexapp.android");
        assert_eq!(apps[0].background_percent, Some(12.0));
        assert_eq!(apps[0].cached_percent, Some(13.0));
    }

    #[test]
    fn verify_restriction_readback_flags_partial_when_keep_asleep_leaves_secondary_ops() {
        let mixed_state = classify_restriction_state(
            "com.a",
            vec![
                BackgroundOpStatus {
                    op: "RUN_ANY_IN_BACKGROUND".into(),
                    mode: AppOpMode::Ignore,
                },
                BackgroundOpStatus {
                    op: "RUN_IN_BACKGROUND".into(),
                    mode: AppOpMode::Ignore,
                },
                BackgroundOpStatus {
                    op: "WAKE_LOCK".into(),
                    mode: AppOpMode::Default,
                },
                BackgroundOpStatus {
                    op: "START_FOREGROUND".into(),
                    mode: AppOpMode::Ignore,
                },
            ],
        );
        let (ok, partial, _, msg) = verify_restriction_readback(
            BackgroundRestrictionMode::KeepAsleep,
            &mixed_state,
            &[],
            &[],
        );
        assert!(!ok && partial);
        assert!(msg.contains("Partially kept com.a asleep"));
        assert!(msg.contains("RUN_IN_BACKGROUND"));
        assert!(msg.contains("START_FOREGROUND"));
    }
}
