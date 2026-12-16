//! Pure Amazon Fire OS helpers — zero I/O, no ADB calls.
//!
//! Covers four Fire OS-specific surfaces that do not exist on standard
//! Android TV / Google TV:
//! - Parsing Fire OS version strings from `ro.build.version.name` without
//!   guessing Fire OS versions from Android API levels.
//! - Allowlisted Fire OS Settings intent actions (Amazon routes many standard
//!   `android.settings.*` actions to `CTSDummyIntentHandler`).
//! - Building validated `APPLICATION_DETAILS_SETTINGS` intents for opening an
//!   app's native info page on the TV.
//! - Parsing Fire OS 8's read-only `SystemAppUninstall` content provider and
//!   classifying whether each listed app still carries a downloaded copy under
//!   `/data/` or has already been reduced to its system stub.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::launcher::is_valid_package_name;

/// Fire OS 8 read-only provider listing preinstalled Amazon apps whose native
/// Settings page offers an Uninstall button (reducing the app to a stub).
pub const SYSTEM_APP_UNINSTALL_URI: &str =
    "content://com.amazon.provider.SystemAppUninstall/uninstallSupportedApps";

/// Bound the number of packages inspected from `SystemAppUninstall` in one
/// pass so an unexpected provider response cannot stall a device read.
pub const MAX_UNINSTALLABLE_APPS: usize = 64;

/// Parsed Fire OS version reported by `ro.build.version.name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireOsVersion {
    /// Major Fire OS release (e.g. `6`, `7`, `8`).
    pub major: u32,
    /// Numeric version token (e.g. `"8.1.8.5"`).
    pub version: String,
    /// Display string (e.g. `"Fire OS 8.1.8.5"`).
    pub display: String,
}

/// Pure: extract a Fire OS version from `ro.build.version.name` (for example
/// `"Fire OS 8.1.8.5 (RS8185.3891N)"`).
///
/// Returns `None` unless the device explicitly reported a `Fire OS <digits>`
/// string — never infers Fire OS from Android SDK or release numbers.
pub fn parse_fire_os_version(raw: &str) -> Option<FireOsVersion> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(idx) = lower.find("fire os") {
        &trimmed[idx + "fire os".len()..]
    } else {
        let idx = lower.find("fireos")?;
        &trimmed[idx + "fireos".len()..]
    };
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-');
    let token = rest
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';'))
        .next()
        .unwrap_or("");
    if token.is_empty() {
        return None;
    }
    let mut parts = token.split('.');
    let major_str = parts.next()?;
    if major_str.is_empty() || !major_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let major: u32 = major_str.parse().ok()?;
    if major == 0 {
        return None;
    }
    for seg in parts {
        if seg.is_empty() || !seg.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    Some(FireOsVersion {
        major,
        version: token.to_string(),
        display: format!("Fire OS {token}"),
    })
}

/// Allowlisted Fire TV Settings screens opened via `am start -a <action>`.
///
/// Amazon maps several standard Android Settings intents to dummy no-op
/// handlers; dispatching only from this closed enum prevents arbitrary intent
/// injection while reaching the real Fire OS Settings activities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FireOsSetting {
    MyFireTv,
    DeveloperOptions,
    Applications,
    DisplayAndSounds,
    ControllersAndBluetooth,
    Network,
    Privacy,
    Accessibility,
    DataMonitoring,
}

impl FireOsSetting {
    pub fn intent_action(self) -> &'static str {
        match self {
            Self::MyFireTv => "com.amazon.device.settings.action.DEVICE",
            Self::DeveloperOptions => {
                "com.amazon.device.settings.action.APPLICATION_DEVELOPMENT_SETTINGS"
            }
            Self::Applications => "com.amazon.device.settings.action.APPLICATIONS",
            Self::DisplayAndSounds => "com.amazon.device.settings.action.DISPLAY_AND_SOUNDS",
            Self::ControllersAndBluetooth => "com.amazon.device.settings.action.CONTROLLERS",
            Self::Network => "android.settings.WIFI_SETTINGS",
            Self::Privacy => "com.amazon.device.settings.action.PRIVACY_SETTINGS",
            Self::Accessibility => "com.amazon.device.settings.action.ACCESSIBILITY",
            Self::DataMonitoring => "com.amazon.device.settings.action.DATA_MONITOR",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MyFireTv => "My Fire TV",
            Self::DeveloperOptions => "Developer Options",
            Self::Applications => "Applications",
            Self::DisplayAndSounds => "Display & Sounds",
            Self::ControllersAndBluetooth => "Controllers & Bluetooth",
            Self::Network => "Network",
            Self::Privacy => "Privacy Settings",
            Self::Accessibility => "Accessibility",
            Self::DataMonitoring => "Data Monitoring",
        }
    }

    /// Exact shell command for launching this Fire OS settings screen.
    pub fn am_start_command(self) -> String {
        format!("am start -a {}", self.intent_action())
    }
}

/// Build the `am start` command that opens Android / Fire OS's native App Info
/// screen for `package`. Rejects anything other than a valid package name.
pub fn open_app_details_command(package: &str) -> Result<String, &'static str> {
    if !is_valid_package_name(package) {
        return Err("Invalid package name.");
    }
    Ok(format!(
        "am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:{package}"
    ))
}

/// Pure: check whether an `am start` command succeeded on the TV.
pub fn parse_am_start_outcome(
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
) -> Result<(), String> {
    let combined = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else if stdout.trim().is_empty() {
        stderr.trim().to_string()
    } else {
        format!("{}\n{}", stdout.trim(), stderr.trim())
    };
    let lower = combined.to_ascii_lowercase();
    let has_error = combined.lines().any(|line| {
        let l = line.trim();
        l.starts_with("Error:")
            || l.starts_with("Error type ")
            || l.contains("Activity not found")
            || l.contains("Unable to resolve intent")
            || l.contains("SecurityException")
            || l.contains("Permission Denial")
    }) || lower.contains("does not exist");
    let nonzero_exit = matches!(exit_code, Some(code) if code != 0);
    if nonzero_exit || has_error {
        let msg = if combined.is_empty() {
            format!("am start exited with code {}", exit_code.unwrap_or(-1))
        } else {
            combined
        };
        return Err(msg);
    }
    Ok(())
}

/// Outcome of querying Fire OS's `SystemAppUninstall` content provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UninstallableProviderRead {
    /// Provider responded cleanly; contains deduplicated validated package IDs
    /// (bounded to [`MAX_UNINSTALLABLE_APPS`]).
    Supported(Vec<String>),
    /// Provider is absent on this OS version (e.g. Fire OS 6/7 or Android TV).
    Unsupported,
    /// Query failed for an unexpected reason (transport or permission error).
    Unreadable(String),
}

/// Pure: parse `content query --uri content://com.amazon.provider.SystemAppUninstall/uninstallSupportedApps`.
pub fn parse_uninstallable_provider_output(
    stdout: &str,
    stderr: &str,
    exit_code: Option<i32>,
) -> UninstallableProviderRead {
    let combined = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else if stdout.trim().is_empty() {
        stderr.trim().to_string()
    } else {
        format!("{}\n{}", stdout.trim(), stderr.trim())
    };
    let lower = combined.to_ascii_lowercase();

    if lower.contains("could not find provider")
        || lower.contains("unknown url")
        || lower.contains("unknown uri")
        || lower.contains("error while accessing provider")
    {
        return UninstallableProviderRead::Unsupported;
    }

    if lower.contains("no result found") {
        return UninstallableProviderRead::Supported(Vec::new());
    }

    let has_access_error =
        lower.contains("securityexception") || lower.contains("permission denial");
    if matches!(exit_code, Some(code) if code != 0) || has_access_error {
        return UninstallableProviderRead::Unreadable(if combined.is_empty() {
            format!("content query exited with code {}", exit_code.unwrap_or(-1))
        } else {
            combined
        });
    }

    if combined.is_empty() {
        return UninstallableProviderRead::Unsupported;
    }

    let mut seen = HashSet::new();
    let mut pkgs = Vec::new();
    const KEY: &str = "uninstallSupportedAppsKey=";
    for line in stdout.lines() {
        let Some(pos) = line.find(KEY) else {
            continue;
        };
        let tail = &line[pos + KEY.len()..];
        let candidate = tail
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .next()
            .unwrap_or("")
            .trim();
        if is_valid_package_name(candidate) && seen.insert(candidate.to_string()) {
            pkgs.push(candidate.to_string());
            if pkgs.len() >= MAX_UNINSTALLABLE_APPS {
                break;
            }
        }
    }

    if pkgs.is_empty() {
        // Provider returned rows without the expected key or unrecognized text:
        // claim nothing instead of pretending it returned an empty list.
        if stdout.contains("Row:") {
            return UninstallableProviderRead::Unreadable(
                "SystemAppUninstall returned rows without recognizable package keys.".to_string(),
            );
        }
        return UninstallableProviderRead::Unsupported;
    }

    UninstallableProviderRead::Supported(pkgs)
}

/// Whether an Amazon-listed uninstallable system app still has its full
/// downloaded copy on `/data/` or has already been reduced to a stub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FireOsAppCopyState {
    /// Downloaded app lives under `/data/`; opening App Info on the TV lets
    /// the user uninstall it down to a placeholder stub.
    Full,
    /// Only the small preinstalled placeholder on `/system` (or `/product` /
    /// `/vendor` / `/oem`) remains.
    Stub,
    /// Not installed for user 0.
    Missing,
    /// `pm path` returned an unexpected location.
    Unknown,
}

/// Pure: classify a package's `pm path <pkg>` output and, when it lives under
/// `/data/`, return the parent directory safe for `du -sk`.
pub fn classify_apk_path(pm_path_output: &str) -> (FireOsAppCopyState, Option<String>) {
    let first = pm_path_output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("package:"));
    let Some(line) = first else {
        return (FireOsAppCopyState::Missing, None);
    };
    let path = line.trim_start_matches("package:").trim();
    if path.is_empty() {
        return (FireOsAppCopyState::Missing, None);
    }
    if path.starts_with("/data/") {
        let dir = path
            .rsplit_once('/')
            .map(|(parent, _)| parent)
            .filter(|parent| is_safe_data_dir(parent))
            .map(str::to_string);
        return (FireOsAppCopyState::Full, dir);
    }
    if path.starts_with("/system/")
        || path.starts_with("/product/")
        || path.starts_with("/vendor/")
        || path.starts_with("/oem/")
        || path.starts_with("/system_ext/")
        || path.starts_with("/apex/")
    {
        return (FireOsAppCopyState::Stub, None);
    }
    (FireOsAppCopyState::Unknown, None)
}

fn is_safe_data_dir(path: &str) -> bool {
    path.starts_with("/data/")
        && path.len() > "/data/".len()
        && !path.chars().any(|c| c.is_control() || c.is_whitespace())
        && !path.split('/').any(|seg| seg == "..")
}

/// Pure: parse KiB from `du -sk <dir>` output (e.g. `"179200\t/data/app/..."`).
pub fn parse_du_kb(output: &str) -> Option<u64> {
    let first = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let token = first.split_whitespace().next()?;
    token.parse::<u64>().ok()
}

/// One row from Fire OS 8's `SystemAppUninstall` list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireOsUninstallableApp {
    pub package: String,
    pub name: Option<String>,
    pub state: FireOsAppCopyState,
    /// Size in KiB of the `/data/` installation directory when `state == Full`.
    pub size_kb: Option<u64>,
}

/// Result of `list_fire_os_uninstallable_apps`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireOsUninstallableReport {
    /// True when the TV exposed Amazon's `SystemAppUninstall` provider.
    pub supported: bool,
    pub apps: Vec<FireOsUninstallableApp>,
    /// Honest explanation when unsupported or when a read was partial.
    pub note: Option<String>,
}

/// Sort `Full` copies first (largest size first), then `Stub`, `Unknown`,
/// `Missing`, breaking ties by package name.
pub fn sort_uninstallable_apps(apps: &mut [FireOsUninstallableApp]) {
    let rank = |s: FireOsAppCopyState| match s {
        FireOsAppCopyState::Full => 0,
        FireOsAppCopyState::Stub => 1,
        FireOsAppCopyState::Unknown => 2,
        FireOsAppCopyState::Missing => 3,
    };
    apps.sort_by(|a, b| {
        rank(a.state)
            .cmp(&rank(b.state))
            .then_with(|| b.size_kb.unwrap_or(0).cmp(&a.size_kb.unwrap_or(0)))
            .then_with(|| a.package.cmp(&b.package))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn parses_fire_os_version_strings() {
        assert_eq!(
            parse_fire_os_version("Fire OS 8.1.8.5 (RS8185.3891N)"),
            Some(FireOsVersion {
                major: 8,
                version: "8.1.8.5".into(),
                display: "Fire OS 8.1.8.5".into(),
            })
        );
        assert_eq!(
            parse_fire_os_version("Fire OS 7.6.6.4 (PS7664/3772)"),
            Some(FireOsVersion {
                major: 7,
                version: "7.6.6.4".into(),
                display: "Fire OS 7.6.6.4".into(),
            })
        );
        assert_eq!(
            parse_fire_os_version("Fire OS 6.7.1.1"),
            Some(FireOsVersion {
                major: 6,
                version: "6.7.1.1".into(),
                display: "Fire OS 6.7.1.1".into(),
            })
        );
        assert_eq!(
            parse_fire_os_version("fireos 8.1"),
            Some(FireOsVersion {
                major: 8,
                version: "8.1".into(),
                display: "Fire OS 8.1".into(),
            })
        );
    }

    #[test]
    fn non_fire_os_version_strings_return_none() {
        for raw in [
            "",
            "11",
            "REL",
            "Android 11",
            "Fire OS",
            "Fire OS 0",
            "Fire OS 8.x",
        ] {
            assert_eq!(parse_fire_os_version(raw), None, "raw={raw:?}");
        }
    }

    #[test]
    fn open_app_details_validates_package_name() {
        assert_eq!(
            open_app_details_command("com.amazon.cloud9"),
            Ok("am start -a android.settings.APPLICATION_DETAILS_SETTINGS -d package:com.amazon.cloud9".into())
        );
        for bad in ["", "cloud9", "com.amazon.cloud9; id", "../etc/passwd"] {
            assert!(open_app_details_command(bad).is_err(), "bad={bad:?}");
        }
    }

    #[test]
    fn fire_os_settings_only_emit_allowlisted_intents() {
        assert_eq!(
            FireOsSetting::Privacy.am_start_command(),
            "am start -a com.amazon.device.settings.action.PRIVACY_SETTINGS"
        );
        assert_eq!(
            FireOsSetting::DeveloperOptions.am_start_command(),
            "am start -a com.amazon.device.settings.action.APPLICATION_DEVELOPMENT_SETTINGS"
        );
        assert_eq!(
            FireOsSetting::Network.am_start_command(),
            "am start -a android.settings.WIFI_SETTINGS"
        );
    }

    #[test]
    fn am_start_outcome_detects_errors_even_on_zero_exit() {
        assert!(parse_am_start_outcome(
            "Starting: Intent { act=com.amazon.device.settings.action.PRIVACY_SETTINGS }",
            "",
            Some(0)
        )
        .is_ok());
        assert!(parse_am_start_outcome(
            "Starting: Intent { act=com.amazon.device.settings.action.PRIVACY_SETTINGS }",
            "",
            None
        )
        .is_ok());
        assert!(parse_am_start_outcome(
            "Starting: Intent { act=foo }\nError: Activity not started, unable to resolve Intent { act=foo }",
            "",
            Some(0)
        )
        .is_err());
        assert!(parse_am_start_outcome("", "SecurityException: denied", Some(1)).is_err());
    }

    #[test]
    fn parses_system_app_uninstall_provider_output() {
        let raw = "\
Row: 0 uninstallSupportedAppsKey=com.amazon.cloud9, extra=1
Row: 1 uninstallSupportedAppsKey=com.amazon.bueller.music
Row: 2 uninstallSupportedAppsKey=com.amazon.cloud9
Row: 3 uninstallSupportedAppsKey=bad;rm -rf
";
        assert_eq!(
            parse_uninstallable_provider_output(raw, "", Some(0)),
            UninstallableProviderRead::Supported(vec![
                "com.amazon.cloud9".into(),
                "com.amazon.bueller.music".into(),
            ])
        );
        assert_eq!(
            parse_uninstallable_provider_output("No result found.\n", "", Some(0)),
            UninstallableProviderRead::Supported(vec![])
        );
        assert_eq!(
            parse_uninstallable_provider_output(
                "",
                "Error while accessing provider:com.amazon.provider.SystemAppUninstall\nCould not find provider",
                Some(1)
            ),
            UninstallableProviderRead::Unsupported
        );
        assert_eq!(
            parse_uninstallable_provider_output("", "", Some(0)),
            UninstallableProviderRead::Unsupported
        );
        assert!(matches!(
            parse_uninstallable_provider_output("", "device offline", Some(1)),
            UninstallableProviderRead::Unreadable(_)
        ));
        assert!(matches!(
            parse_uninstallable_provider_output(
                "",
                "SecurityException: Permission Denial",
                Some(0)
            ),
            UninstallableProviderRead::Unreadable(_)
        ));
    }

    #[test]
    fn classifies_apk_paths_and_parses_du_kb() {
        assert_eq!(
            classify_apk_path("package:/data/app/~~abc==/com.amazon.cloud9-xyz==/base.apk\npackage:/data/app/~~abc==/com.amazon.cloud9-xyz==/split.apk"),
            (
                FireOsAppCopyState::Full,
                Some("/data/app/~~abc==/com.amazon.cloud9-xyz==".into())
            )
        );
        assert_eq!(
            classify_apk_path("package:/system/priv-app/SilkStub/SilkStub.apk"),
            (FireOsAppCopyState::Stub, None)
        );
        assert_eq!(
            classify_apk_path("package:/product/app/MusicStub/MusicStub.apk"),
            (FireOsAppCopyState::Stub, None)
        );
        assert_eq!(classify_apk_path(""), (FireOsAppCopyState::Missing, None));
        assert_eq!(
            parse_du_kb("179200\t/data/app/~~abc==/com.amazon.cloud9-xyz==\n"),
            Some(179200)
        );
        assert_eq!(parse_du_kb("du: permission denied"), None);
    }

    #[test]
    fn sorts_full_largest_first_then_stubs() {
        let mut apps = vec![
            FireOsUninstallableApp {
                package: "com.amazon.minitv.android.app".into(),
                name: None,
                state: FireOsAppCopyState::Stub,
                size_kb: None,
            },
            FireOsUninstallableApp {
                package: "com.amazon.bueller.music".into(),
                name: None,
                state: FireOsAppCopyState::Full,
                size_kb: Some(42_000),
            },
            FireOsUninstallableApp {
                package: "com.amazon.cloud9".into(),
                name: None,
                state: FireOsAppCopyState::Full,
                size_kb: Some(179_200),
            },
        ];
        sort_uninstallable_apps(&mut apps);
        let order: Vec<&str> = apps.iter().map(|a| a.package.as_str()).collect();
        assert_eq!(
            order,
            vec![
                "com.amazon.cloud9",
                "com.amazon.bueller.music",
                "com.amazon.minitv.android.app",
            ]
        );
    }
}
