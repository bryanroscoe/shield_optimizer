//! Shared ADB commands for the optional on-TV companion APK (#490).
//!
//! Covers:
//! - `companion_status`: inspect whether `com.atvoptimizer.mobile` is installed,
//!   enabled, its version, and whether local loopback ADB is supported on the TV
//!   (explicitly false on Fire OS).
//! - `launch_companion_on_tv`: launch `com.atvoptimizer.mobile/.MainActivity` via
//!   `am start -n`.
//! - `verify_companion_apk_file`: bounded file SHA-256 verification and
//!   `AndroidManifest.xml` package verification (`com.atvoptimizer.mobile`)
//!   before pushing/installing to a TV.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::State;

use super::{list_disabled_package, AppState, LIST_PACKAGES};
use crate::engine::apk_abis::MAX_CENTRAL_DIRECTORY_BYTES;
use crate::engine::apk_verify::{
    extract_zip_entry_payload, find_eocd_offset, find_zip_entry, parse_manifest_package_id,
    MAX_MANIFEST_BYTES,
};
use crate::engine::detection::{fire_os_evidence, AMAZON_LAUNCHER_PACKAGE};
use crate::engine::fire_os::parse_am_start_outcome;
use crate::engine::tv_companion::{
    companion_launch_shell_command, parse_companion_readiness, validate_companion_package,
    verify_companion_sha256, CompanionReadiness, CompanionVerifyError, COMPANION_PACKAGE_ID,
    MAX_COMPANION_APK_BYTES,
};
use crate::engine::DeviceProperties;

const EOCD_TAIL_BYTES: u64 = 65_557;

/// Result of verifying a local companion APK before push/install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerifiedCompanionApk {
    pub package_id: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Result of launching the installed companion APK on a connected TV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompanionLaunchResult {
    pub ok: bool,
    pub message: String,
}

/// Result of verifying, pushing, installing, and optionally launching the
/// companion APK on a connected TV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompanionInstallResult {
    pub ok: bool,
    pub installed: bool,
    pub launched: bool,
    pub package_id: String,
    pub sha256: Option<String>,
    pub message: String,
    pub hint: Option<String>,
    pub launch_message: Option<String>,
}

/// Read an APK file in bounded passes, compute its full-file SHA-256, verify it
/// against `expected_sha256` (when provided), and confirm its binary
/// `AndroidManifest.xml` declares [`COMPANION_PACKAGE_ID`].
pub fn verify_companion_apk_file(
    apk_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<VerifiedCompanionApk, String> {
    let mut file = std::fs::File::open(apk_path)
        .map_err(|e| format!("Couldn't open the companion APK: {e}. Nothing was installed."))?;
    let size_bytes = file
        .metadata()
        .map_err(|e| format!("Couldn't read companion APK metadata: {e}. Nothing was installed."))?
        .len();
    if size_bytes > MAX_COMPANION_APK_BYTES {
        return Err(CompanionVerifyError::ApkTooLarge {
            size_bytes,
            max_bytes: MAX_COMPANION_APK_BYTES,
        }
        .to_string());
    }
    if size_bytes < 22 {
        return Err("The picked file is not a valid APK. Nothing was installed.".into());
    }

    // Stream SHA-256 over the exact bytes that will be installed.
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Couldn't read companion APK: {e}. Nothing was installed."))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_COMPANION_APK_BYTES {
            return Err(CompanionVerifyError::ApkTooLarge {
                size_bytes: total,
                max_bytes: MAX_COMPANION_APK_BYTES,
            }
            .to_string());
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    let sha256 = verify_companion_sha256(&digest, expected_sha256).map_err(|e| e.to_string())?;

    // Extract and check AndroidManifest.xml package id using the audited pure ZIP/AXML parser.
    let tail_len = total.min(EOCD_TAIL_BYTES);
    let tail_start = total - tail_len;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| format!("Couldn't inspect companion APK: {e}. Nothing was installed."))?;
    let mut tail = vec![0u8; tail_len as usize];
    file.read_exact(&mut tail)
        .map_err(|e| format!("Couldn't inspect companion APK: {e}. Nothing was installed."))?;

    let (cd_offset, cd_size, _) = find_eocd_offset(&tail, total).ok_or_else(|| {
        "The picked file is not a valid APK archive. Nothing was installed.".to_string()
    })?;
    if cd_size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err("Companion APK central directory is too large. Nothing was installed.".into());
    }
    file.seek(SeekFrom::Start(cd_offset)).map_err(|e| {
        format!("Couldn't read companion APK directory: {e}. Nothing was installed.")
    })?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(|e| {
        format!("Couldn't read companion APK directory: {e}. Nothing was installed.")
    })?;

    let entry = find_zip_entry(&cd, "AndroidManifest.xml")
        .ok_or_else(|| CompanionVerifyError::ManifestUnreadable.to_string())?;
    let max_entry_read = (30u64)
        .saturating_add(entry.name_len as u64)
        .saturating_add(65_535)
        .saturating_add(entry.compressed_size);
    if entry.uncompressed_size > MAX_MANIFEST_BYTES as u64 || entry.local_header_offset >= total {
        return Err(CompanionVerifyError::ManifestUnreadable.to_string());
    }
    let slice_len = max_entry_read
        .min(total - entry.local_header_offset)
        .min((MAX_MANIFEST_BYTES as u64) * 2);
    file.seek(SeekFrom::Start(entry.local_header_offset))
        .map_err(|e| {
            format!("Couldn't read companion APK manifest: {e}. Nothing was installed.")
        })?;
    let mut local = vec![0u8; slice_len as usize];
    file.read_exact(&mut local).map_err(|e| {
        format!("Couldn't read companion APK manifest: {e}. Nothing was installed.")
    })?;

    let manifest_bytes = extract_zip_entry_payload(&local, &entry, "AndroidManifest.xml")
        .map_err(|_| CompanionVerifyError::ManifestUnreadable.to_string())?;
    let pkg = parse_manifest_package_id(&manifest_bytes)
        .ok_or_else(|| CompanionVerifyError::ManifestUnreadable.to_string())?;
    validate_companion_package(&pkg).map_err(|e| e.to_string())?;

    Ok(VerifiedCompanionApk {
        package_id: pkg,
        sha256,
        size_bytes: total,
    })
}

/// `companion_status` — report whether the TV companion APK is installed, enabled,
/// its version, and whether local loopback ADB is supported on this TV.
#[tauri::command]
pub async fn companion_status(
    state: State<'_, AppState>,
    serial: String,
) -> Result<CompanionReadiness, String> {
    companion_status_impl(state.inner(), &serial).await
}

pub async fn companion_status_impl(
    state: &AppState,
    serial: &str,
) -> Result<CompanionReadiness, String> {
    let adb = state.adb_snapshot().await;

    let installed_cmd = format!("{LIST_PACKAGES} {COMPANION_PACKAGE_ID}");
    let disabled_cmd = list_disabled_package(COMPANION_PACKAGE_ID);
    let dumpsys_cmd = format!("dumpsys package {COMPANION_PACKAGE_ID}");
    let amazon_cmd = format!("{LIST_PACKAGES} {AMAZON_LAUNCHER_PACKAGE}");

    let (installed_out, disabled_out, dumpsys_out, model_out, amazon_out) = tokio::join!(
        adb.shell(serial, &installed_cmd),
        adb.shell(serial, &disabled_cmd),
        adb.shell(serial, &dumpsys_cmd),
        adb.shell(serial, "getprop ro.product.model"),
        adb.shell(serial, &amazon_cmd),
    );

    // A failed package query must not look like an empty list, particularly
    // for the disabled check that controls whether Open on TV is offered.
    let listing = |out: crate::adb::AdbOutput| {
        (super::verification::succeeded(&out)
            && out
                .stdout
                .lines()
                .all(|l| l.trim().is_empty() || l.trim().starts_with("package:")))
        .then_some(out.stdout)
    };
    let installed_text = installed_out
        .ok()
        .and_then(listing)
        .ok_or("Couldn't check whether the TV companion is installed.")?;
    let disabled_text =
        if crate::engine::tv_companion::package_listed(&installed_text, COMPANION_PACKAGE_ID) {
            disabled_out
                .ok()
                .and_then(listing)
                .ok_or("Couldn't check whether the TV companion is enabled.")?
        } else {
            String::new()
        };
    let dumpsys_text = dumpsys_out
        .ok()
        .filter(super::verification::succeeded)
        .map(|o| o.stdout)
        .unwrap_or_default();

    let props = DeviceProperties {
        model: model_out
            .ok()
            .filter(super::verification::succeeded)
            .map(|o| o.stdout.trim().to_string())
            .unwrap_or_default(),
        ..Default::default()
    };
    let installed_pkgs = amazon_out.ok().and_then(listing).map(|text| {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix("package:"))
            .map(|p| p.trim().to_string())
            .collect::<Vec<_>>()
    });
    let fire_os = fire_os_evidence(Some(&props), installed_pkgs.as_deref());

    Ok(parse_companion_readiness(
        &installed_text,
        &disabled_text,
        &dumpsys_text,
        fire_os,
    ))
}

/// `launch_companion_on_tv` — launch the installed ATV Optimizer companion app
/// directly on the connected TV via `am start -n`.
#[tauri::command]
pub async fn launch_companion_on_tv(
    state: State<'_, AppState>,
    serial: String,
) -> Result<CompanionLaunchResult, String> {
    launch_companion_on_tv_impl(state.inner(), &serial).await
}

pub async fn launch_companion_on_tv_impl(
    state: &AppState,
    serial: &str,
) -> Result<CompanionLaunchResult, String> {
    let adb = state.adb_snapshot().await;
    let cmd = companion_launch_shell_command();
    let out = adb
        .shell(serial, &cmd)
        .await
        .map_err(|e| format!("Couldn't launch the TV companion: {e}"))?;
    match parse_am_start_outcome(&out.stdout, &out.stderr, out.exit_code) {
        Ok(()) => Ok(CompanionLaunchResult {
            ok: true,
            message: "Opened ATV Optimizer on this TV.".to_string(),
        }),
        Err(reason) => Ok(CompanionLaunchResult {
            ok: false,
            message: format!("Couldn't open ATV Optimizer on this TV: {reason}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::{state_with, MockAdb};
    use crate::engine::detection::FireOsEvidence;

    #[tokio::test]
    async fn companion_status_reports_installed_shield_and_fire_tv() {
        let mock = MockAdb::default()
            .on_shell(
                "pm list packages --user 0 com.atvoptimizer.mobile",
                "package:com.atvoptimizer.mobile\n",
            )
            .on_shell("pm list packages -d --user 0 com.atvoptimizer.mobile", "")
            .on_shell(
                "dumpsys package com.atvoptimizer.mobile",
                "  versionCode=1028 minSdk=24\n  versionName=0.1.9-tv\n",
            )
            .on_shell("getprop ro.product.model", "SHIELD Android TV\n")
            .on_shell("pm list packages --user 0 com.amazon.tv.launcher", "");
        let state = state_with(mock);
        let status = companion_status_impl(&state, "192.168.1.42:5555")
            .await
            .unwrap();
        assert!(status.installed);
        assert!(status.enabled);
        assert!(status.can_launch);
        assert!(status.self_adb_supported);
        assert_eq!(status.fire_os, FireOsEvidence::NotFireOs);
        assert_eq!(status.version_name.as_deref(), Some("0.1.9-tv"));

        let fire_mock = MockAdb::default()
            .on_shell("pm list packages --user 0 com.atvoptimizer.mobile", "")
            .on_shell("getprop ro.product.model", "AFTKRT\n")
            .on_shell(
                "pm list packages --user 0 com.amazon.tv.launcher",
                "package:com.amazon.tv.launcher\n",
            );
        let fire_state = state_with(fire_mock);
        let fire_status = companion_status_impl(&fire_state, "192.168.1.91:5555")
            .await
            .unwrap();
        assert!(!fire_status.installed);
        assert!(!fire_status.self_adb_supported);
        assert_eq!(fire_status.fire_os, FireOsEvidence::FireOs);
    }

    #[tokio::test]
    async fn companion_status_keeps_failed_reads_unknown() {
        let installed = "pm list packages --user 0 com.atvoptimizer.mobile";
        let disabled = "pm list packages -d --user 0 com.atvoptimizer.mobile";
        for mock in [
            MockAdb::default().on_shell_exit(installed, "", 1),
            MockAdb::default().on_shell(installed, "Error: package manager unavailable"),
            MockAdb::default()
                .on_shell(installed, "package:com.atvoptimizer.mobile")
                .on_shell_err(disabled, "disconnected"),
        ] {
            assert!(companion_status_impl(&state_with(mock), "TV")
                .await
                .is_err());
        }
        let mock = MockAdb::default()
            .on_shell(installed, "")
            .on_shell("getprop ro.product.model", "Living room")
            .on_shell_exit("pm list packages --user 0 com.amazon.tv.launcher", "", 1);
        let status = companion_status_impl(&state_with(mock), "TV")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::Unknown);
        assert!(!status.self_adb_supported);
    }

    #[tokio::test]
    async fn launch_companion_on_tv_runs_am_start() {
        let mock = MockAdb::default().on_shell(
            "am start -n com.atvoptimizer.mobile/.MainActivity",
            "Starting: Intent { cmp=com.atvoptimizer.mobile/.MainActivity }\n",
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let result = launch_companion_on_tv_impl(&state, "192.168.1.42:5555")
            .await
            .unwrap();
        assert!(result.ok);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "am start -n com.atvoptimizer.mobile/.MainActivity"));
    }

    #[test]
    fn verify_companion_apk_file_checks_sha256_and_manifest() {
        // Build a minimal valid ZIP containing an AXML AndroidManifest.xml with package id.
        let axml = build_test_axml(COMPANION_PACKAGE_ID);
        let zip_bytes = build_stored_zip("AndroidManifest.xml", &axml);
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), &zip_bytes).unwrap();

        let verified = verify_companion_apk_file(tmp.path(), None).unwrap();
        assert_eq!(verified.package_id, COMPANION_PACKAGE_ID);
        assert_eq!(verified.sha256.len(), 64);

        // Matching expected SHA-256 passes.
        assert!(verify_companion_apk_file(tmp.path(), Some(&verified.sha256)).is_ok());
        // Mismatched expected SHA-256 is refused.
        let bad_hash = "0".repeat(64);
        assert!(verify_companion_apk_file(tmp.path(), Some(&bad_hash))
            .unwrap_err()
            .contains("SHA-256 mismatch"));

        // Wrong package id is refused.
        let other_axml = build_test_axml("com.example.notcompanion");
        let other_zip = build_stored_zip("AndroidManifest.xml", &other_axml);
        let tmp_other = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp_other.path(), &other_zip).unwrap();
        assert!(verify_companion_apk_file(tmp_other.path(), None)
            .unwrap_err()
            .contains("Wrong APK package"));
    }

    fn build_test_axml(package: &str) -> Vec<u8> {
        let strings = ["manifest", "package", package];
        let mut str_data = Vec::new();
        let mut offsets = Vec::new();
        for s in strings {
            offsets.push(str_data.len() as u32);
            let bytes = s.as_bytes();
            str_data.push(bytes.len() as u8);
            str_data.push(bytes.len() as u8);
            str_data.extend_from_slice(bytes);
            str_data.push(0);
        }
        while str_data.len() % 4 != 0 {
            str_data.push(0);
        }
        let sp_header_size = 28u32;
        let strings_start = sp_header_size + (strings.len() as u32) * 4;
        let sp_size = strings_start + str_data.len() as u32;

        let mut sp = Vec::new();
        sp.extend_from_slice(&0x0001u16.to_le_bytes()); // RES_STRING_POOL_TYPE
        sp.extend_from_slice(&(sp_header_size as u16).to_le_bytes());
        sp.extend_from_slice(&sp_size.to_le_bytes());
        sp.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        sp.extend_from_slice(&0u32.to_le_bytes()); // styleCount
        sp.extend_from_slice(&(1u32 << 8).to_le_bytes()); // UTF8_FLAG
        sp.extend_from_slice(&strings_start.to_le_bytes());
        sp.extend_from_slice(&0u32.to_le_bytes()); // stylesStart
        for off in offsets {
            sp.extend_from_slice(&off.to_le_bytes());
        }
        sp.extend_from_slice(&str_data);

        // Start element chunk for `<manifest package="...">`
        let mut el = Vec::new();
        let el_size = 16 + 20 + 20; // header(16) + ext(20) + 1 attr(20)
        el.extend_from_slice(&0x0102u16.to_le_bytes()); // RES_XML_START_ELEMENT_TYPE
        el.extend_from_slice(&16u16.to_le_bytes());
        el.extend_from_slice(&(el_size as u32).to_le_bytes());
        el.extend_from_slice(&1u32.to_le_bytes()); // lineNumber
        el.extend_from_slice(&u32::MAX.to_le_bytes()); // comment
        el.extend_from_slice(&u32::MAX.to_le_bytes()); // ns
        el.extend_from_slice(&0u32.to_le_bytes()); // name = "manifest"
        el.extend_from_slice(&20u16.to_le_bytes()); // attributeStart
        el.extend_from_slice(&20u16.to_le_bytes()); // attributeSize
        el.extend_from_slice(&1u16.to_le_bytes()); // attributeCount
        el.extend_from_slice(&0u16.to_le_bytes()); // idIndex
        el.extend_from_slice(&0u16.to_le_bytes()); // classIndex
        el.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
                                                   // Attr 0: package = <package>
        el.extend_from_slice(&u32::MAX.to_le_bytes()); // attr ns
        el.extend_from_slice(&1u32.to_le_bytes()); // attr name = "package"
        el.extend_from_slice(&2u32.to_le_bytes()); // rawValue = package
        el.extend_from_slice(&8u16.to_le_bytes()); // typedValue size
        el.push(0); // res0
        el.push(3); // TYPE_STRING
        el.extend_from_slice(&2u32.to_le_bytes()); // data = package

        let total_size = 8 + sp.len() + el.len();
        let mut xml = Vec::with_capacity(total_size);
        xml.extend_from_slice(&0x0003u16.to_le_bytes()); // RES_XML_TYPE
        xml.extend_from_slice(&8u16.to_le_bytes());
        xml.extend_from_slice(&(total_size as u32).to_le_bytes());
        xml.extend_from_slice(&sp);
        xml.extend_from_slice(&el);
        xml
    }

    fn build_stored_zip(name: &str, data: &[u8]) -> Vec<u8> {
        let name_bytes = name.as_bytes();
        let mut out = Vec::new();
        // Local file header
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        let cd_offset = out.len() as u32;
        // Central directory header
        out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(&0u16.to_le_bytes()); // comment
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        out.extend_from_slice(&0u32.to_le_bytes()); // external attr
        out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name_bytes);
        let cd_size = out.len() as u32 - cd_offset;

        // EOCD
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }
}
