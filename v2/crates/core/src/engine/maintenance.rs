//! Pure parsers and planners for non-destructive RAM trimming, disabled
//! system-app update storage reclaim, and `/data` space measurement.
//!
//! Zero I/O: all functions consume raw ADB command output and return pure
//! values or safety-filtered target lists.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::launcher::is_valid_package_name;
use super::safety::is_never_disable;

/// Minimum Android SDK level (Android 10 / Q = API 29) where
/// `pm uninstall-system-updates <pkg>` is scoped to a single package. On
/// Android 9 and earlier the command ignores the package name and strips updates
/// from every updated system app.
pub const MIN_SCOPED_UNINSTALL_SYSTEM_UPDATES_SDK: u32 = 29;

/// Cap the number of `am send-trim-memory` calls per run so one batch stays
/// well within command/timeout budgets.
pub const MAX_TRIM_PROCESSES: usize = 50;

/// Parse `MemAvailable:` in KiB from `/proc/meminfo`.
pub fn parse_mem_available_kb(proc_meminfo: &str) -> Option<u64> {
    for line in proc_meminfo.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("MemAvailable:") {
            return parts.next()?.parse::<u64>().ok();
        }
    }
    None
}

/// Convert KiB to MiB rounded to one decimal place.
pub fn kb_to_mb_1dp(kb: u64) -> f64 {
    (kb as f64 / 1024.0 * 10.0).round() / 10.0
}

/// Compute `(before_mb, after_mb, delta_mb)` from KiB readings, rounded to 1dp.
pub fn mb_delta(
    before_kb: Option<u64>,
    after_kb: Option<u64>,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let before_mb = before_kb.map(kb_to_mb_1dp);
    let after_mb = after_kb.map(kb_to_mb_1dp);
    let delta_mb = before_kb.zip(after_kb).map(|(before, after)| {
        let diff_kb = after as i128 - before as i128;
        ((diff_kb as f64 / 1024.0) * 10.0).round() / 10.0
    });
    (before_mb, after_mb, delta_mb)
}

/// Extract foreground activity package names from `dumpsys activity activities`.
pub fn parse_foreground_packages(activities_output: &str) -> HashSet<String> {
    static RESUMED_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\bu\d+\s+([A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+)/").unwrap()
    });

    let mut out = HashSet::new();
    for line in activities_output.lines() {
        if !(line.contains("ResumedActivity")
            || line.contains("mResumedActivity")
            || line.contains("topResumedActivity"))
        {
            continue;
        }
        for caps in RESUMED_RE.captures_iter(line) {
            let pkg = &caps[1];
            if is_valid_package_name(pkg) {
                out.insert(pkg.to_string());
            }
        }
    }
    out
}

fn is_valid_process_name(proc_name: &str) -> bool {
    static PROC_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_.]*(?::[A-Za-z0-9_.-]+)?$").unwrap());
    if !PROC_RE.is_match(proc_name) {
        return false;
    }
    let base = proc_name.split(':').next().unwrap_or(proc_name);
    is_valid_package_name(base)
}

fn oom_bucket_excluded(bucket: &str) -> bool {
    matches!(
        bucket.trim(),
        "Native"
            | "System"
            | "Persistent"
            | "Persistent Service"
            | "Foreground"
            | "Visible"
            | "Visible Low"
            | "Perceptible"
            | "Perceptible Low"
            | "Perceptible Medium"
            | "Home"
    )
}

/// Select non-foreground, non-system app processes eligible for
/// `am send-trim-memory <proc> COMPLETE`.
pub fn select_trimmable_processes(
    meminfo: &str,
    third_party_packages: &HashSet<String>,
    foreground_packages: &HashSet<String>,
) -> Vec<String> {
    static PROC_ROW_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*[\d,]+K:\s+(\S+)\s+\(([^)]*)\)\s*$").unwrap());
    static BUCKET_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*[\d,]+K:\s+([^()]+?)\s*$").unwrap());
    static OOM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\boom\s+(-?\d+)\b").unwrap());

    let mut candidates: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_candidate = |proc_name: &str, oom_score: Option<i32>| -> bool {
        if let Some(score) = oom_score {
            if score < 300 {
                return false;
            }
        }
        if !is_valid_process_name(proc_name) {
            return false;
        }
        let base_pkg = proc_name.split(':').next().unwrap_or(proc_name);
        if !third_party_packages.contains(base_pkg)
            || foreground_packages.contains(base_pkg)
            || is_never_disable(base_pkg)
        {
            return false;
        }
        if seen.insert(proc_name.to_string()) {
            candidates.push(proc_name.to_string());
        }
        candidates.len() >= MAX_TRIM_PROCESSES
    };

    if meminfo.contains("Total PSS by OOM adjustment:") {
        let mut in_oom = false;
        let mut skip_bucket = true;
        for line in meminfo.lines() {
            if line.contains("Total PSS by OOM adjustment:") {
                in_oom = true;
                skip_bucket = true;
                continue;
            }
            if !in_oom {
                continue;
            }
            if line.trim().is_empty() || line.contains("Total PSS by category:") {
                break;
            }
            if let Some(caps) = PROC_ROW_RE.captures(line) {
                if skip_bucket {
                    continue;
                }
                let proc_name = caps[1].trim();
                let meta = &caps[2];
                let oom_score = OOM_RE.captures(meta).and_then(|c| c[1].parse::<i32>().ok());
                if push_candidate(proc_name, oom_score) {
                    break;
                }
                continue;
            }
            if let Some(caps) = BUCKET_RE.captures(line) {
                skip_bucket = oom_bucket_excluded(&caps[1]);
            }
        }
        return candidates;
    }

    // Fallback when only `Total PSS by process:` is present: require an
    // explicit non-foreground OOM score >= 300.
    let mut in_proc = false;
    for line in meminfo.lines() {
        if line.contains("Total PSS by process:") {
            in_proc = true;
            continue;
        }
        if !in_proc {
            continue;
        }
        if line.trim().is_empty() {
            break;
        }
        let Some(caps) = PROC_ROW_RE.captures(line) else {
            continue;
        };
        let proc_name = caps[1].trim();
        let meta = &caps[2];
        let Some(oom_score) = OOM_RE.captures(meta).and_then(|c| c[1].parse::<i32>().ok()) else {
            continue;
        };
        if push_candidate(proc_name, Some(oom_score)) {
            break;
        }
    }

    candidates
}

/// Parse `pm list packages -f -s --user 0` lines (`package:<path>=<pkg>`).
///
/// Uses `rsplit_once('=')` because Android 11+ `/data/app/~~hash==/` paths
/// contain literal `=` padding characters.
pub fn parse_system_packages_with_paths(output: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in output.lines() {
        let Some(rest) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let Some((path, pkg)) = rest.rsplit_once('=') else {
            continue;
        };
        let path = path.trim();
        let pkg = pkg.trim();
        if !path.starts_with('/')
            || !path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._~=+-".contains(c))
        {
            continue;
        }
        if !is_valid_package_name(pkg) {
            continue;
        }
        out.push((pkg.to_string(), path.to_string()));
    }
    out
}

/// Identify disabled system packages whose active APK sits under `/data/app/`
/// and are not Protected (`NeverDisable`).
pub fn find_reclaimable_system_updates(
    system_with_paths: &[(String, String)],
    disabled_packages: &HashSet<String>,
) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut out: Vec<(String, String)> = system_with_paths
        .iter()
        .filter(|(pkg, path)| {
            path.starts_with("/data/app/")
                && disabled_packages.contains(pkg)
                && !is_never_disable(pkg)
                && seen.insert(pkg.clone())
        })
        .cloned()
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Verify that the connected device supports package-scoped
/// `pm uninstall-system-updates <pkg>` rather than Android 9's global
/// (all-system-apps) implementation. Fails closed if SDK < 29, unreadable, or
/// if `pm help` does not show a package argument on `uninstall-system-updates`.
pub fn check_scoped_system_update_uninstall_support(
    sdk_raw: &str,
    pm_help_output: &str,
) -> Result<(), String> {
    let sdk: u32 = sdk_raw.trim().parse().map_err(|_| {
        "Refusing update reclaim: couldn't verify Android SDK version (Android 10 / SDK 29+ is required for package-scoped pm uninstall-system-updates).".to_string()
    })?;
    if sdk < MIN_SCOPED_UNINSTALL_SYSTEM_UPDATES_SDK {
        return Err(format!(
            "Refusing update reclaim on Android SDK {sdk}: Android 9 and earlier ignore the package name in pm uninstall-system-updates and remove updates from every system app on the TV (Android 10+ required)."
        ));
    }
    let has_pkg_arg = pm_help_output.lines().any(|line| {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("uninstall-system-updates") else {
            return false;
        };
        if !rest.starts_with(char::is_whitespace) {
            return false;
        }
        let lower = rest.to_ascii_lowercase();
        lower.contains("package") || lower.contains("pkg")
    });
    if !has_pkg_arg {
        return Err(
            "Refusing update reclaim: this TV's `pm help` did not confirm package-scoped `uninstall-system-updates [<PACKAGE_NAME>]` support, so running it could strip updates from unrelated system apps."
                .to_string(),
        );
    }
    Ok(())
}

/// Inspect `pm path <pkg>` output to verify whether any APK path remains under
/// `/data/app/`. Returns `None` if no valid `package:/...` path was reported.
pub fn has_data_app_path(pm_path_output: &str) -> Option<bool> {
    let mut paths = Vec::new();
    for line in pm_path_output.lines() {
        let Some(path) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let path = path.trim();
        if !path.starts_with('/')
            || !path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._~=+-".contains(c))
        {
            return None;
        }
        paths.push(path);
    }
    if paths.is_empty() {
        return None;
    }
    Some(paths.iter().any(|p| p.starts_with("/data/app/")))
}

fn parse_size_kb_token(token: &str) -> Option<u64> {
    let t = token.trim();
    if let Ok(kb) = t.parse::<u64>() {
        return Some(kb);
    }
    let last = t.chars().last()?;
    let num: f64 = t[..t.len() - last.len_utf8()].parse().ok()?;
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let scale = match last.to_ascii_uppercase() {
        'K' => 1.0,
        'M' => 1024.0,
        'G' => 1024.0 * 1024.0,
        'T' => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * scale).round() as u64)
}

/// Parse available KiB on `/data` from `df -k /data`.
pub fn parse_df_data_available_kb(df_output: &str) -> Option<u64> {
    for line in df_output.lines() {
        if !line.contains("/data") {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        let Some(pct_idx) = cols.iter().position(|c| c.ends_with('%')) else {
            continue;
        };
        if pct_idx < 3 {
            continue;
        }
        if let Some(kb) = parse_size_kb_token(cols[pct_idx - 1]) {
            return Some(kb);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIELD_MEMINFO: &str =
        include_str!("../../tests/fixtures/devices/shield-tv-pro/dumpsys-meminfo.txt");

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn selects_only_non_foreground_third_party_processes_from_real_shield_dump() {
        let third_party = set(&[
            "com.plexapp.android",
            "com.spocky.projengmenu",
            "com.android.systemui",
        ]);
        // Pretend the launcher is in the foreground; even if it weren't,
        // `Visible Low` / `oom 150` keeps it excluded.
        let foreground = set(&["com.android.vending"]);
        let picked = select_trimmable_processes(SHIELD_MEMINFO, &third_party, &foreground);
        assert_eq!(picked, vec!["com.plexapp.android".to_string()]);
    }

    #[test]
    fn excludes_foreground_and_low_oom_processes() {
        let meminfo = "\
Total PSS by OOM adjustment:\n\
    200,000K: Foreground\n\
        200,000K: com.example.fg (pid 101 state 12 oom 0 / activities)\n\
    300,000K: Cached\n\
        150,000K: com.example.fg:service (pid 102 state 19 oom 900)\n\
        120,000K: com.example.bg (pid 103 state 19 oom 950)\n\
         50,000K: com.example.bg:worker (pid 104 state 19 oom 960)\n\
         40,000K: com.google.android.gms (pid 105 state 19 oom 970)\n";
        let third_party = set(&["com.example.fg", "com.example.bg", "com.google.android.gms"]);
        let foreground = set(&["com.example.fg"]);
        let picked = select_trimmable_processes(meminfo, &third_party, &foreground);
        assert_eq!(picked, vec!["com.example.bg", "com.example.bg:worker"]);
    }

    #[test]
    fn parses_multi_word_oom_buckets_accurately() {
        let meminfo = "\
Total PSS by OOM adjustment:\n\
    180,000K: Visible Low\n\
        180,000K: com.example.vislow (pid 201 state 5 oom 300)\n\
    120,000K: Perceptible Low\n\
        120,000K: com.example.perclow (pid 202 state 7 oom 350)\n\
     95,000K: A Services\n\
         95,000K: com.example.aservice (pid 203 state 10 oom 500)\n\
     60,000K: B Services\n\
         60,000K: com.example.bservice (pid 204 state 16 oom 800)\n";
        let third_party = set(&[
            "com.example.vislow",
            "com.example.perclow",
            "com.example.aservice",
            "com.example.bservice",
        ]);
        let foreground = HashSet::new();
        let picked = select_trimmable_processes(meminfo, &third_party, &foreground);
        assert_eq!(picked, vec!["com.example.aservice", "com.example.bservice"]);
    }

    #[test]
    fn parses_android_11_paths_with_equals_and_excludes_protected() {
        let pm_output = "\
package:/data/app/~~aBcD1234==/com.google.android.youtube.tv-xyZ==/base.apk=com.google.android.youtube.tv\n\
package:/data/app/~~eFgH5678==/com.google.android.gms-uvW==/base.apk=com.google.android.gms\n\
package:/system/priv-app/Prebuilt/Prebuilt.apk=com.example.prebuilt\n";
        let parsed = parse_system_packages_with_paths(pm_output);
        assert_eq!(parsed.len(), 3);
        assert_eq!(
            parsed[0],
            (
                "com.google.android.youtube.tv".to_string(),
                "/data/app/~~aBcD1234==/com.google.android.youtube.tv-xyZ==/base.apk".to_string()
            )
        );

        let disabled = set(&[
            "com.google.android.youtube.tv",
            "com.google.android.gms",
            "com.example.prebuilt",
        ]);
        let reclaimable = find_reclaimable_system_updates(&parsed, &disabled);
        assert_eq!(
            reclaimable,
            vec![(
                "com.google.android.youtube.tv".to_string(),
                "/data/app/~~aBcD1234==/com.google.android.youtube.tv-xyZ==/base.apk".to_string()
            )]
        );
    }

    #[test]
    fn verifies_data_app_path_disappearance() {
        assert_eq!(
            has_data_app_path("package:/data/app/~~abc==/com.foo-1/base.apk\n"),
            Some(true)
        );
        assert_eq!(
            has_data_app_path("package:/system/app/YouTubeTV/YouTubeTV.apk\n"),
            Some(false)
        );
        assert_eq!(
            has_data_app_path("package:/product/priv-app/Foo/Foo.apk\npackage:/product/priv-app/Foo/split_config.en.apk\n"),
            Some(false)
        );
        assert_eq!(has_data_app_path(""), None);
    }

    #[test]
    fn parses_df_k_including_wrapped_filesystem_and_computes_delta() {
        let df_wrapped = "\
Filesystem     1K-blocks    Used Available Use% Mounted on\n\
/dev/block/mapper/userdata_long_name\n\
               12582912 9437184   3145728  75% /data\n";
        assert_eq!(parse_df_data_available_kb(df_wrapped), Some(3_145_728));
        assert_eq!(
            mb_delta(Some(3_145_728), Some(3_276_800)),
            (Some(3072.0), Some(3200.0), Some(128.0))
        );
    }

    #[test]
    fn verifies_scoped_system_update_uninstall_support() {
        assert!(check_scoped_system_update_uninstall_support(
            "30\n",
            "  uninstall-system-updates [<PACKAGE_NAME>]\n",
        )
        .is_ok());
        assert!(check_scoped_system_update_uninstall_support(
            "29",
            "uninstall-system-updates [PACKAGE]",
        )
        .is_ok());

        // Android 9 ignores package args and strips every system app update.
        let err_pie = check_scoped_system_update_uninstall_support(
            "28\n",
            "  uninstall-system-updates\n    Remove updates to all system applications.\n",
        )
        .unwrap_err();
        assert!(err_pie.contains("SDK 28"), "{err_pie}");

        // SDK >= 29 whose pm help still lacks a package argument fails closed too.
        assert!(
            check_scoped_system_update_uninstall_support("30", "  uninstall-system-updates\n",)
                .is_err()
        );
        assert!(check_scoped_system_update_uninstall_support("30", "").is_err());

        // Unreadable SDK fails closed even when pm help looks scoped.
        assert!(check_scoped_system_update_uninstall_support(
            "",
            "  uninstall-system-updates [<PACKAGE_NAME>]\n",
        )
        .is_err());
    }
}
