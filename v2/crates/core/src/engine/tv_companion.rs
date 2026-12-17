//! Pure logic for the optional sideloaded on-TV companion APK (#490).
//!
//! Zero I/O: no ADB calls, no filesystem, no network. Models:
//! - Companion distribution flavor (`Play`, `TvSideload`, `Sideload`)
//! - Local self-ADB target rules (`127.0.0.1:5555` / Android 11+ Wireless Debugging
//!   allowed on stock Android TV / Google TV / NVIDIA SHIELD; explicitly refused on
//!   Fire OS where Amazon's `adbd` drops loopback connections with `EOF`)
//! - Companion APK package & SHA-256 verification rules and install/launch readiness.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use super::detection::FireOsEvidence;
use super::launcher::is_valid_package_name;

/// Android package id of ATV Optimizer mobile / on-TV companion.
pub const COMPANION_PACKAGE_ID: &str = "com.atvoptimizer.mobile";

/// Launch activity component for `am start -n`.
pub const COMPANION_MAIN_ACTIVITY: &str = "com.atvoptimizer.mobile/.MainActivity";

/// Loopback host used when the TV companion connects to its own local `adbd`.
pub const SELF_ADB_HOST: &str = "127.0.0.1";

/// Legacy Network Debugging TCP port on NVIDIA SHIELD / stock Android TV.
pub const SELF_ADB_DEFAULT_PORT: u16 = 5555;

/// Upper bound on a picked companion APK before hashing / staging (512 MiB).
pub const MAX_COMPANION_APK_BYTES: u64 = 512 * 1024 * 1024;

/// Build distribution flavor fixed at compile time by `ATVOPT_DISTRIBUTION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompanionDistribution {
    /// Google Play phone/tablet listing. No Leanback manifest, no offline license keys.
    Play,
    /// Non-Play sideloaded TV companion APK declaring `android.software.leanback`
    /// (`required="false"`), `LEANBACK_LAUNCHER`, and the 320x180 TV banner.
    TvSideload,
    /// Standard non-Play sideload/dev build.
    Sideload,
}

impl CompanionDistribution {
    pub fn from_flag(flag: Option<&str>) -> Self {
        match flag.map(str::trim) {
            Some(v) if v.eq_ignore_ascii_case("play") => Self::Play,
            Some(v)
                if v.eq_ignore_ascii_case("tv-sideload")
                    || v.eq_ignore_ascii_case("tv_sideload") =>
            {
                Self::TvSideload
            }
            _ => Self::Sideload,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::TvSideload => "tv-sideload",
            Self::Sideload => "sideload",
        }
    }

    /// Google Play builds unlock Pro through Play billing only; sideload builds
    /// accept offline Ed25519 license keys.
    pub fn allows_license_keys(self) -> bool {
        self != Self::Play
    }

    /// Only the dedicated non-Play `tv-sideload` flavor merges the Leanback TV
    /// manifest overlay and 320x180 banner.
    pub fn supports_leanback_manifest(self) -> bool {
        self == Self::TvSideload
    }
}

/// How local self-ADB reaches `adbd` on the same TV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SelfAdbMode {
    /// Legacy Network Debugging (`127.0.0.1:5555`).
    LoopbackLegacy,
    /// Android 11+ Wireless Debugging self-connect (`127.0.0.1:<port>`).
    WirelessDebugging { port: u16 },
}

/// Machine-readable reason why local self-ADB was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelfAdbRefusalCode {
    /// Amazon Fire OS 7.6.6.9+ / 8.1.0.3+ modified `adbd` to drop loopback TCP
    /// connections immediately with `EOF`.
    FireOsLoopbackBlocked,
    /// Port 0 is never a valid TCP port.
    InvalidPort,
}

/// Inputs for evaluating whether local self-ADB (`127.0.0.1`) is permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfAdbPolicyInput {
    pub distribution: CompanionDistribution,
    pub is_television: bool,
    pub fire_os: FireOsEvidence,
    pub android_sdk: Option<u32>,
    pub port: u16,
}

/// Decision returned by [`evaluate_self_adb`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SelfAdbVerdict {
    Allowed {
        host: String,
        port: u16,
        mode: SelfAdbMode,
        note: String,
    },
    Refused {
        code: SelfAdbRefusalCode,
        reason: String,
        guidance: String,
    },
}

impl SelfAdbVerdict {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Pure: decide whether local self-ADB (`127.0.0.1:<port>`) is allowed for this device.
///
/// Per `docs/TV-COMPANION-RESEARCH.md` §1.3 & §2.2:
/// - Allowed on stock Android TV / Google TV / NVIDIA SHIELD (`127.0.0.1:5555` or
///   Android 11+ Wireless Debugging port).
/// - Explicitly disallowed on Fire OS (`FireOsEvidence::FireOs`) without any
///   `VpnService` loopback bypass or exploit workaround.
pub fn evaluate_self_adb(input: &SelfAdbPolicyInput) -> SelfAdbVerdict {
    if input.fire_os == FireOsEvidence::FireOs {
        return SelfAdbVerdict::Refused {
            code: SelfAdbRefusalCode::FireOsLoopbackBlocked,
            reason: "Local loopback ADB (127.0.0.1) is blocked by Amazon Fire OS."
                .to_string(),
            guidance: "Fire OS 7.6.6.9+ and Fire OS 8.1.0.3+ drop device-local adbd connections with EOF. ATV Optimizer does not use VPN loopback workarounds or exploits; connect to this Fire TV over your local network from the phone or desktop app instead."
                .to_string(),
        };
    }

    if input.port == 0 {
        return SelfAdbVerdict::Refused {
            code: SelfAdbRefusalCode::InvalidPort,
            reason: "Enter a valid TCP port (1–65535) for local ADB.".to_string(),
            guidance:
                "Use 5555 for Network Debugging or the connect port shown under Wireless debugging."
                    .to_string(),
        };
    }

    let mode = if input.port == SELF_ADB_DEFAULT_PORT {
        SelfAdbMode::LoopbackLegacy
    } else {
        SelfAdbMode::WirelessDebugging { port: input.port }
    };

    let note = match (input.fire_os, mode, input.android_sdk) {
        (FireOsEvidence::Unknown, _, _) => {
            "Connects to local adbd on 127.0.0.1. Works on stock Android TV, Google TV, and NVIDIA SHIELD; Amazon Fire TV blocks local loopback ADB and must be controlled from another device on your LAN."
                .to_string()
        }
        (_, SelfAdbMode::LoopbackLegacy, Some(sdk)) if sdk >= 30 => {
            "Connects to local Network Debugging on 127.0.0.1:5555, or enter the Android 11+ Wireless debugging port if Network Debugging is unavailable."
                .to_string()
        }
        (_, SelfAdbMode::LoopbackLegacy, _) => {
            "Connects to local Network Debugging on 127.0.0.1:5555 (no root, no background daemon)."
                .to_string()
        }
        (_, SelfAdbMode::WirelessDebugging { port }, _) => {
            format!(
                "Connects to local Wireless Debugging on 127.0.0.1:{port} (re-enable Wireless debugging after a TV reboot)."
            )
        }
    };

    SelfAdbVerdict::Allowed {
        host: SELF_ADB_HOST.to_string(),
        port: input.port,
        mode,
        note,
    }
}

/// Pure: true when `host` resolves lexically to a loopback target (`localhost`,
/// `127.0.0.0/8`, `::1`, `[::1]`).
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return false;
    }
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    let without_zone = unbracketed.split('%').next().unwrap_or(unbracketed);
    if without_zone.eq_ignore_ascii_case("localhost") {
        return true;
    }
    without_zone
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Why a picked companion APK failed verification before pushing/installing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompanionVerifyError {
    #[error(
        "The expected SHA-256 checksum must be 64 hexadecimal characters. Nothing was installed."
    )]
    InvalidSha256Format,
    #[error("SHA-256 mismatch: expected {expected}, got {actual}. The file may be corrupted or modified. Nothing was installed.")]
    Sha256Mismatch { expected: String, actual: String },
    #[error("Wrong APK package: expected {expected}, but this APK declares {actual}. Pick the ATV Optimizer companion APK. Nothing was installed.")]
    PackageMismatch { expected: String, actual: String },
    #[error(
        "Couldn't read the package id from this APK's AndroidManifest.xml. Nothing was installed."
    )]
    ManifestUnreadable,
    #[error("The picked APK ({size_bytes} bytes) exceeds the 512 MiB companion limit. Nothing was installed.")]
    ApkTooLarge { size_bytes: u64, max_bytes: u64 },
}

/// Normalize a user-provided SHA-256 hex string (strips spaces and colons,
/// lowercases) and confirm it is exactly 64 hex digits.
pub fn normalize_sha256_hex(raw: &str) -> Result<String, CompanionVerifyError> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if cleaned.len() != 64 || !cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CompanionVerifyError::InvalidSha256Format);
    }
    Ok(cleaned)
}

/// Format a 32-byte SHA-256 digest as lowercase hex.
pub fn format_sha256_hex(digest: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Verify an APK's computed SHA-256 digest against an optional expected hex checksum.
/// Returns the lowercase 64-char actual SHA-256 on success.
pub fn verify_companion_sha256(
    actual_digest: &[u8; 32],
    expected_hex: Option<&str>,
) -> Result<String, CompanionVerifyError> {
    let actual = format_sha256_hex(actual_digest);
    if let Some(expected_raw) = expected_hex.map(str::trim).filter(|s| !s.is_empty()) {
        let expected = normalize_sha256_hex(expected_raw)?;
        if actual != expected {
            return Err(CompanionVerifyError::Sha256Mismatch { expected, actual });
        }
    }
    Ok(actual)
}

/// Verify that an APK manifest declares [`COMPANION_PACKAGE_ID`].
pub fn validate_companion_package(package_id: &str) -> Result<(), CompanionVerifyError> {
    let trimmed = package_id.trim();
    if !is_valid_package_name(trimmed) {
        return Err(CompanionVerifyError::ManifestUnreadable);
    }
    if trimmed != COMPANION_PACKAGE_ID {
        return Err(CompanionVerifyError::PackageMismatch {
            expected: COMPANION_PACKAGE_ID.to_string(),
            actual: trimmed.to_string(),
        });
    }
    Ok(())
}

/// Install and launch readiness of the TV companion APK on a connected TV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionReadiness {
    pub package_id: String,
    pub installed: bool,
    pub enabled: bool,
    pub version_name: Option<String>,
    pub version_code: Option<u64>,
    pub fire_os: FireOsEvidence,
    pub self_adb_supported: bool,
    pub can_launch: bool,
    pub summary: String,
}

fn package_listed(output: &str, package: &str) -> bool {
    output.lines().any(|line| {
        line.trim()
            .strip_prefix("package:")
            .is_some_and(|listed| listed.trim() == package)
    })
}

fn parse_dumpsys_version(dumpsys: &str) -> (Option<String>, Option<u64>) {
    let mut version_name: Option<String> = None;
    let mut version_code: Option<u64> = None;
    for line in dumpsys.lines() {
        let trimmed = line.trim();
        if version_name.is_none() {
            if let Some(rest) = trimmed.strip_prefix("versionName=") {
                let value = rest.trim();
                if !value.is_empty() {
                    version_name = Some(value.to_string());
                }
            }
        }
        if version_code.is_none() {
            if let Some(rest) = trimmed.strip_prefix("versionCode=") {
                let token = rest.split_whitespace().next().unwrap_or("");
                if let Ok(code) = token.parse::<u64>() {
                    version_code = Some(code);
                }
            }
        }
        if version_name.is_some() && version_code.is_some() {
            break;
        }
    }
    (version_name, version_code)
}

/// Pure: parse `pm list packages` + `dumpsys package` output into companion
/// install/launch readiness for a connected TV.
pub fn parse_companion_readiness(
    installed_output: &str,
    disabled_output: &str,
    dumpsys_output: &str,
    fire_os: FireOsEvidence,
) -> CompanionReadiness {
    let installed = package_listed(installed_output, COMPANION_PACKAGE_ID);
    let disabled = installed && package_listed(disabled_output, COMPANION_PACKAGE_ID);
    let enabled = installed && !disabled;
    let (version_name, version_code) = if installed {
        parse_dumpsys_version(dumpsys_output)
    } else {
        (None, None)
    };
    let self_adb_supported = fire_os != FireOsEvidence::FireOs;
    let can_launch = enabled;

    let summary = if !installed {
        if fire_os == FireOsEvidence::FireOs {
            "Not installed on this Fire TV. You can still push the TV companion APK for on-TV viewing, while Fire OS package changes stay over LAN ADB from your phone or computer."
                .to_string()
        } else {
            "Not installed on this TV yet. Push the tv-sideload companion APK to run ATV Optimizer directly on the TV."
                .to_string()
        }
    } else if disabled {
        "Installed on this TV, but currently disabled. Re-enable it before launching.".to_string()
    } else {
        let ver = version_name
            .as_deref()
            .map(|v| format!(" (v{v})"))
            .unwrap_or_default();
        if fire_os == FireOsEvidence::FireOs {
            format!(
                "Companion installed{ver}. Note: Fire OS blocks local 127.0.0.1 ADB, so keep using your phone or computer over LAN ADB for Fire TV changes."
            )
        } else {
            format!("Companion installed{ver} and ready to open on this TV.")
        }
    };

    CompanionReadiness {
        package_id: COMPANION_PACKAGE_ID.to_string(),
        installed,
        enabled,
        version_name,
        version_code,
        fire_os,
        self_adb_supported,
        can_launch,
        summary,
    }
}

/// Shell command used to launch the installed companion APK directly on a TV.
pub fn companion_launch_shell_command() -> String {
    format!("am start -n {COMPANION_MAIN_ACTIVITY}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribution_flavors_parse_and_gate_capabilities() {
        assert_eq!(
            CompanionDistribution::from_flag(Some("play")),
            CompanionDistribution::Play
        );
        assert_eq!(
            CompanionDistribution::from_flag(Some(" PLAY ")),
            CompanionDistribution::Play
        );
        assert_eq!(
            CompanionDistribution::from_flag(Some("tv-sideload")),
            CompanionDistribution::TvSideload
        );
        assert_eq!(
            CompanionDistribution::from_flag(Some("tv_sideload")),
            CompanionDistribution::TvSideload
        );
        assert_eq!(
            CompanionDistribution::from_flag(None),
            CompanionDistribution::Sideload
        );

        assert!(!CompanionDistribution::Play.allows_license_keys());
        assert!(!CompanionDistribution::Play.supports_leanback_manifest());

        assert!(CompanionDistribution::TvSideload.allows_license_keys());
        assert!(CompanionDistribution::TvSideload.supports_leanback_manifest());

        assert!(CompanionDistribution::Sideload.allows_license_keys());
        assert!(!CompanionDistribution::Sideload.supports_leanback_manifest());
    }

    #[test]
    fn self_adb_is_explicitly_refused_on_fire_os() {
        let verdict = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution: CompanionDistribution::TvSideload,
            is_television: true,
            fire_os: FireOsEvidence::FireOs,
            android_sdk: Some(30),
            port: 5555,
        });
        match verdict {
            SelfAdbVerdict::Refused {
                code,
                reason,
                guidance,
            } => {
                assert_eq!(code, SelfAdbRefusalCode::FireOsLoopbackBlocked);
                assert!(reason.contains("Fire OS"));
                assert!(guidance.contains("EOF"));
                assert!(guidance.contains("LAN") || guidance.contains("local network"));
            }
            other => panic!("expected Fire OS refusal, got {other:?}"),
        }
    }

    #[test]
    fn self_adb_allows_stock_android_tv_legacy_and_wireless_debugging() {
        let legacy = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution: CompanionDistribution::TvSideload,
            is_television: true,
            fire_os: FireOsEvidence::NotFireOs,
            android_sdk: Some(30),
            port: 5555,
        });
        assert_eq!(
            legacy,
            SelfAdbVerdict::Allowed {
                host: "127.0.0.1".into(),
                port: 5555,
                mode: SelfAdbMode::LoopbackLegacy,
                note: "Connects to local Network Debugging on 127.0.0.1:5555, or enter the Android 11+ Wireless debugging port if Network Debugging is unavailable.".into(),
            }
        );

        let wireless = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution: CompanionDistribution::TvSideload,
            is_television: true,
            fire_os: FireOsEvidence::NotFireOs,
            android_sdk: Some(34),
            port: 37419,
        });
        match wireless {
            SelfAdbVerdict::Allowed {
                host, port, mode, ..
            } => {
                assert_eq!(host, "127.0.0.1");
                assert_eq!(port, 37419);
                assert_eq!(mode, SelfAdbMode::WirelessDebugging { port: 37419 });
            }
            other => panic!("expected allowed, got {other:?}"),
        }
    }

    #[test]
    fn self_adb_refuses_port_zero_and_warns_honestly_when_fire_os_unknown() {
        let zero = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution: CompanionDistribution::TvSideload,
            is_television: true,
            fire_os: FireOsEvidence::NotFireOs,
            android_sdk: None,
            port: 0,
        });
        assert!(matches!(
            zero,
            SelfAdbVerdict::Refused {
                code: SelfAdbRefusalCode::InvalidPort,
                ..
            }
        ));

        let unknown = evaluate_self_adb(&SelfAdbPolicyInput {
            distribution: CompanionDistribution::Sideload,
            is_television: false,
            fire_os: FireOsEvidence::Unknown,
            android_sdk: None,
            port: 5555,
        });
        match unknown {
            SelfAdbVerdict::Allowed { note, .. } => {
                assert!(note.contains("Fire TV blocks local loopback ADB"));
            }
            other => panic!("expected allowed with warning note, got {other:?}"),
        }
    }

    #[test]
    fn loopback_host_detection_covers_v4_v6_and_localhost() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host(" 127.0.1.1 "));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("192.168.1.42"));
        assert!(!is_loopback_host("[fe80::1%3]"));
        assert!(!is_loopback_host(""));
    }

    #[test]
    fn sha256_and_package_verification_reject_mismatches() {
        let digest = [0xab_u8; 32];
        let hex = "ab".repeat(32);
        assert_eq!(verify_companion_sha256(&digest, None).unwrap(), hex);
        assert_eq!(
            verify_companion_sha256(&digest, Some(&hex.to_uppercase())).unwrap(),
            hex
        );
        let colon_sep = std::iter::repeat("AB")
            .take(32)
            .collect::<Vec<_>>()
            .join(":");
        assert_eq!(
            verify_companion_sha256(&digest, Some(&colon_sep)).unwrap(),
            hex
        );

        let wrong = "cd".repeat(32);
        assert!(matches!(
            verify_companion_sha256(&digest, Some(&wrong)),
            Err(CompanionVerifyError::Sha256Mismatch { .. })
        ));
        assert!(matches!(
            verify_companion_sha256(&digest, Some("not-hex")),
            Err(CompanionVerifyError::InvalidSha256Format)
        ));

        assert!(validate_companion_package(COMPANION_PACKAGE_ID).is_ok());
        assert!(matches!(
            validate_companion_package("com.example.other"),
            Err(CompanionVerifyError::PackageMismatch { .. })
        ));
        assert!(matches!(
            validate_companion_package("bad package; rm -rf"),
            Err(CompanionVerifyError::ManifestUnreadable)
        ));
    }

    #[test]
    fn companion_readiness_parses_installed_disabled_and_fire_os_states() {
        let dumpsys = "
  Package [com.atvoptimizer.mobile] (12345):
    versionCode=1028 minSdk=24 targetSdk=36
    versionName=0.1.9-tv
";
        let ready = parse_companion_readiness(
            "package:com.atvoptimizer.mobile\n",
            "",
            dumpsys,
            FireOsEvidence::NotFireOs,
        );
        assert!(ready.installed);
        assert!(ready.enabled);
        assert!(ready.can_launch);
        assert!(ready.self_adb_supported);
        assert_eq!(ready.version_name.as_deref(), Some("0.1.9-tv"));
        assert_eq!(ready.version_code, Some(1028));

        let disabled = parse_companion_readiness(
            "package:com.atvoptimizer.mobile\n",
            "package:com.atvoptimizer.mobile\n",
            dumpsys,
            FireOsEvidence::NotFireOs,
        );
        assert!(disabled.installed);
        assert!(!disabled.enabled);
        assert!(!disabled.can_launch);

        let fire = parse_companion_readiness(
            "package:com.atvoptimizer.mobile\n",
            "",
            dumpsys,
            FireOsEvidence::FireOs,
        );
        assert!(fire.installed);
        assert!(fire.can_launch);
        assert!(!fire.self_adb_supported);
        assert!(fire.summary.contains("Fire OS"));

        let missing = parse_companion_readiness("", "", "", FireOsEvidence::NotFireOs);
        assert!(!missing.installed);
        assert!(!missing.can_launch);
        assert_eq!(missing.version_name, None);
    }
}
